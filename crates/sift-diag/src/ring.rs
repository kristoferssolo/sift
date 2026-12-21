//! Bounded in-memory record of recent events for the diagnostics view

use std::{
    borrow::Cow,
    collections::VecDeque,
    fmt::{self, Write},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context};

/// Events kept by default; with [`MAX_MESSAGE_BYTES`] this bounds the buffer near 256 KiB
pub const DEFAULT_CAPACITY: usize = 512;

/// Longest stored message, fields included; longer text is cut at a char boundary
pub const MAX_MESSAGE_BYTES: usize = 512;

/// Field the `log` bridge uses for the original target
const LOG_TARGET_FIELD: &str = "log.target";

/// One captured event
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    /// Monotonic sequence number, starting at 1
    pub seq: u64,
    pub at: SystemTime,
    pub level: Level,
    pub target: Cow<'static, str>,
    /// The message followed by ` key=value` pairs, at most [`MAX_MESSAGE_BYTES`]
    pub message: String,
}

/// Shared, bounded ring of recent [`Record`]s
///
/// Writers take a short lock per event. Readers check [`Self::latest_seq`] (one atomic
/// load) and copy only the records they have not seen with [`Self::since`]
#[derive(Clone, Debug)]
pub struct RingBuffer {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    capacity: usize,
    latest: AtomicU64,
    records: Mutex<VecDeque<Record>>,
}

impl RingBuffer {
    /// A buffer holding at most `capacity` records (at least one)
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            inner: Arc::new(Inner {
                capacity,
                latest: AtomicU64::new(0),
                records: Mutex::new(VecDeque::with_capacity(capacity)),
            }),
        }
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }

    /// Sequence number of the newest record, or 0 before the first one
    #[must_use]
    pub fn latest_seq(&self) -> u64 {
        self.inner.latest.load(Ordering::Acquire)
    }

    /// Up to `max` of the newest records with a sequence number above `after`, oldest first
    #[must_use]
    pub fn since(&self, after: u64, max: usize) -> Vec<Record> {
        let records = self.lock();
        let first_new = records.partition_point(|record| record.seq <= after);
        let skip = first_new.max(records.len().saturating_sub(max));
        records.iter().skip(skip).cloned().collect()
    }

    /// Up to `max` of the newest records, oldest first
    #[must_use]
    pub fn recent(&self, max: usize) -> Vec<Record> {
        self.since(0, max)
    }

    fn push(&self, level: Level, target: Cow<'static, str>, message: String) {
        let at = SystemTime::now();
        let mut records = self.lock();
        let seq = self.inner.latest.load(Ordering::Relaxed).saturating_add(1);
        if records.len() >= self.inner.capacity {
            records.pop_front();
        }
        records.push_back(Record {
            seq,
            at,
            level,
            target,
            message,
        });
        self.inner.latest.store(seq, Ordering::Release);
        drop(records);
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Record>> {
        // A panic while holding the lock cannot leave the deque inconsistent: every
        // mutation is a single push or pop
        self.inner
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for RingBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

/// Layer that copies every enabled event into a [`RingBuffer`]
#[derive(Clone, Debug)]
pub struct RingLayer {
    buffer: RingBuffer,
}

impl RingLayer {
    #[must_use]
    pub const fn new(buffer: RingBuffer) -> Self {
        Self { buffer }
    }
}

impl<S: Subscriber> Layer<S> for RingLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let target = visitor
            .log_target
            .map_or_else(|| Cow::Borrowed(metadata.target()), Cow::Owned);
        self.buffer
            .push(*metadata.level(), target, visitor.text.into_string());
    }
}

#[derive(Default)]
struct MessageVisitor {
    text: Bounded,
    log_target: Option<String>,
}

impl Visit for MessageVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            LOG_TARGET_FIELD => self.log_target = Some(value.to_owned()),
            name if name.starts_with("log.") => (),
            "message" => self.text.message(format_args!("{value}")),
            name => self.text.field(name, format_args!("{value:?}")),
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            name if name.starts_with("log.") => (),
            "message" => self.text.message(format_args!("{value:?}")),
            name => self.text.field(name, format_args!("{value:?}")),
        }
    }
}

/// String writer that silently stops at [`MAX_MESSAGE_BYTES`]
#[derive(Default)]
struct Bounded {
    buf: String,
}

impl Bounded {
    fn message(&mut self, value: fmt::Arguments<'_>) {
        // The message comes first even if a field was visited before it
        let fields = std::mem::take(&mut self.buf);
        let _ = self.write_fmt(value);
        if !fields.is_empty() {
            let _ = self.write_str(&fields);
        }
    }

    fn field(&mut self, name: &str, value: fmt::Arguments<'_>) {
        let _ = write!(self, " {name}={value}");
    }

    fn into_string(self) -> String {
        self.buf
    }
}

impl Write for Bounded {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = MAX_MESSAGE_BYTES.saturating_sub(self.buf.len());
        let end = s.floor_char_boundary(room.min(s.len()));
        self.buf.push_str(s.get(..end).unwrap_or_default());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tracing::subscriber::with_default;
    use tracing_subscriber::{Registry, layer::SubscriberExt};

    use super::*;

    fn capture(capacity: usize, emit: impl FnOnce()) -> RingBuffer {
        let ring = RingBuffer::new(capacity);
        let subscriber = Registry::default().with(RingLayer::new(ring.clone()));
        with_default(subscriber, emit);
        ring
    }

    #[test]
    fn keeps_only_the_newest_records() {
        let ring = capture(3, || {
            for index in 0..5 {
                tracing::info!(index, "event");
            }
        });
        let records = ring.recent(10);
        assert_eq!(ring.latest_seq(), 5);
        assert_eq!(
            records.iter().map(|record| record.seq).collect::<Vec<_>>(),
            [3, 4, 5]
        );
        assert_eq!(records[0].message, "event index=2");
    }

    #[test]
    fn since_returns_only_unseen_records_up_to_max() {
        let ring = capture(8, || {
            for _ in 0..6 {
                tracing::warn!("tick");
            }
        });
        let seqs = |records: Vec<Record>| records.iter().map(|r| r.seq).collect::<Vec<_>>();
        assert_eq!(seqs(ring.since(4, 10)), [5, 6]);
        assert_eq!(seqs(ring.since(1, 2)), [5, 6]);
        assert_eq!(ring.since(6, 10), Vec::new());
    }

    #[test]
    fn message_is_first_and_bounded() {
        let long = "x".repeat(MAX_MESSAGE_BYTES * 2);
        let ring = capture(4, || {
            tracing::error!(target: "sift::test", code = 7, "boom {}", 1);
            tracing::info!(text = %long, "ü");
        });
        let records = ring.recent(4);
        assert_eq!(records[0].message, "boom 1 code=7");
        assert_eq!(records[0].target, "sift::test");
        assert_eq!(records[0].level, Level::ERROR);
        assert!(records[1].message.len() <= MAX_MESSAGE_BYTES);
        assert!(records[1].message.starts_with("ü text=x"));
    }

    #[test]
    fn empty_buffer_reports_no_records() {
        let ring = RingBuffer::default();
        assert_eq!(ring.latest_seq(), 0);
        assert_eq!(ring.recent(10), Vec::new());
        assert_eq!(ring.capacity(), DEFAULT_CAPACITY);
    }
}
