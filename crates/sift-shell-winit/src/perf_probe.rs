//! Opt-in performance telemetry probes driven by `sift-perf-harness`
//!
//! Runs on the same `iced::daemon` and application-owned `SharedTokioExecutor`
//! as [`RegularWindow::run`](sift_shell::Shell::run) so measurements exercise
//! the real shared-runtime host rather than a second Tokio runtime

use std::{
    fmt::Write as _,
    io::{self, Write as _},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use iced::{
    Element, Event, Length, Rectangle, Size, Subscription, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as IcedRenderer, Shell, Widget, layout, mouse, overlay,
        renderer,
        widget::{Operation, Tree, tree},
    },
    window,
};
use sift_core::{AppSnapshot, CoreHandle};
use tokio::sync::watch;

use crate::{
    Message, RegularWindow, SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource,
    executor::{SharedTokioExecutor, install_runtime},
    shutdown_stream, snapshot_stream,
};

/// Opt-in telemetry probe modes driven by `sift-perf-harness`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfProbe {
    /// Runs the standard static window and passively logs draw and view counts
    Idle,
    /// Subscribes to `window::frames()` for `sample_frames` intervals, logs them, and exits
    Frames { sample_frames: usize },
}

impl RegularWindow {
    /// Runs the winit host on the shared Tokio runtime with opt-in performance telemetry
    ///
    /// # Errors
    ///
    /// Returns any runtime error emitted by the iced daemon loop
    pub fn run_with_perf_probe(self, probe: PerfProbe) -> iced::Result {
        let Self {
            core,
            runtime,
            shutdown,
            open_window,
        } = self;

        let _scope = install_runtime(runtime);

        iced::daemon(
            move || {
                let mut core = core.clone();
                let snapshot = *core.snapshot.borrow_and_update();
                let state =
                    ProbeDaemonState::new(core, snapshot, shutdown.clone(), open_window, probe);
                let task = if open_window {
                    let (_id, open) = window::open(window::Settings::default());
                    open.discard()
                } else {
                    Task::none()
                };
                (state, task)
            },
            ProbeDaemonState::update,
            ProbeDaemonState::view,
        )
        .title("Sift")
        .theme(Theme::Dark)
        .subscription(ProbeDaemonState::subscription)
        .executor::<SharedTokioExecutor>()
        .run()
    }
}

fn emit_perf_line(line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

fn emit_draw_marker(seq: u64, elapsed_us: u128) {
    emit_perf_line(&format!("SIFT_PERF draw seq={seq} elapsed_us={elapsed_us}"));
}

/// Passive widget wrapper that counts every `Widget::draw` pass without requesting frames
///
/// Iced caches built `UserInterface` trees and redraws them on `RedrawRequested`
/// without necessarily calling the application's `view()` function again.
/// Wrapping the root element ensures widget-driven redraws are counted accurately.
struct DrawCounter<'a, Msg, Th, R> {
    content: Element<'a, Msg, Th, R>,
    start: Instant,
    draws: Arc<AtomicU64>,
    on_draw: fn(u64, u128),
}

impl<'a, Msg, Th, R> DrawCounter<'a, Msg, Th, R> {
    const fn new(
        content: Element<'a, Msg, Th, R>,
        start: Instant,
        draws: Arc<AtomicU64>,
        on_draw: fn(u64, u128),
    ) -> Self {
        Self {
            content,
            start,
            draws,
            on_draw,
        }
    }
}

impl<Msg, Th, R> Widget<Msg, Th, R> for DrawCounter<'_, Msg, Th, R>
where
    R: IcedRenderer,
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &R,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &R,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &Th,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let seq = self.draws.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        let elapsed_us = self.start.elapsed().as_micros();
        (self.on_draw)(seq, elapsed_us);
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Th, R>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

enum ProbeKindState {
    Idle {
        view_calls: AtomicU64,
        draw_calls: Arc<AtomicU64>,
    },
    Frames {
        last_frame: Option<Instant>,
        deltas_us: Vec<u64>,
        target_samples: usize,
        finished: bool,
    },
}

#[derive(Clone, Copy, Debug)]
enum ProbeMessage {
    Host(Message),
    Frame(Instant),
}

struct ProbeDaemonState {
    core: CoreHandle,
    snapshot: AppSnapshot,
    shutdown: watch::Receiver<bool>,
    exit_on_close: bool,
    start: Instant,
    kind: ProbeKindState,
}

impl ProbeDaemonState {
    fn new(
        core: CoreHandle,
        snapshot: AppSnapshot,
        shutdown: watch::Receiver<bool>,
        exit_on_close: bool,
        probe: PerfProbe,
    ) -> Self {
        let kind = match probe {
            PerfProbe::Idle => ProbeKindState::Idle {
                view_calls: AtomicU64::new(0),
                draw_calls: Arc::new(AtomicU64::new(0)),
            },
            PerfProbe::Frames { sample_frames } => ProbeKindState::Frames {
                last_frame: None,
                deltas_us: Vec::with_capacity(sample_frames),
                target_samples: sample_frames,
                finished: false,
            },
        };
        Self {
            core,
            snapshot,
            shutdown,
            exit_on_close,
            start: Instant::now(),
            kind,
        }
    }

    fn update(&mut self, message: ProbeMessage) -> Task<ProbeMessage> {
        match message {
            ProbeMessage::Host(Message::SnapshotChanged(snapshot)) => {
                self.snapshot = snapshot;
                Task::none()
            }
            ProbeMessage::Host(Message::WindowClosed) if self.exit_on_close => iced::exit(),
            ProbeMessage::Host(Message::WindowClosed | Message::Ui) => Task::none(),
            ProbeMessage::Host(Message::Shutdown) => iced::exit(),
            ProbeMessage::Frame(now) => self.record_frame(now),
        }
    }

    fn record_frame(&mut self, now: Instant) -> Task<ProbeMessage> {
        let ProbeKindState::Frames {
            last_frame,
            deltas_us,
            target_samples,
            finished,
        } = &mut self.kind
        else {
            return Task::none();
        };
        if *finished {
            return Task::none();
        }
        if let Some(previous) = *last_frame {
            let delta = now.saturating_duration_since(previous).as_micros();
            let delta_us = u64::try_from(delta).unwrap_or(u64::MAX);
            deltas_us.push(delta_us);
        } else {
            let elapsed_us = self.start.elapsed().as_micros();
            emit_perf_line(&format!("SIFT_PERF first_frame_us={elapsed_us}"));
        }
        *last_frame = Some(now);
        if deltas_us.len() >= *target_samples {
            *finished = true;
            let mut line = String::from("SIFT_PERF frames_us=");
            for (index, delta) in deltas_us.iter().enumerate() {
                if index > 0 {
                    line.push(',');
                }
                let _ = write!(line, "{delta}");
            }
            emit_perf_line(&line);
            return iced::exit();
        }
        Task::none()
    }

    fn view(&self, _window: window::Id) -> Element<'_, ProbeMessage> {
        let content = sift_ui::view(&self.snapshot).map(|()| ProbeMessage::Host(Message::Ui));
        match &self.kind {
            ProbeKindState::Idle {
                view_calls,
                draw_calls,
            } => {
                let seq = view_calls.fetch_add(1, Ordering::Relaxed).saturating_add(1);
                let elapsed_us = self.start.elapsed().as_micros();
                emit_perf_line(&format!("SIFT_PERF view seq={seq} elapsed_us={elapsed_us}"));
                Element::new(DrawCounter::new(
                    content,
                    self.start,
                    Arc::clone(draw_calls),
                    emit_draw_marker,
                ))
            }
            ProbeKindState::Frames { .. } => content,
        }
    }

    fn subscription(&self) -> Subscription<ProbeMessage> {
        let snapshots = Subscription::run_with(
            WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: self.core.snapshot.clone(),
            },
            snapshot_stream,
        )
        .map(ProbeMessage::Host);
        let shutdown = Subscription::run_with(
            WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: self.shutdown.clone(),
            },
            shutdown_stream,
        )
        .map(ProbeMessage::Host);
        let close = if self.exit_on_close {
            window::close_events().map(|_| ProbeMessage::Host(Message::WindowClosed))
        } else {
            Subscription::none()
        };
        let frames = match self.kind {
            ProbeKindState::Frames {
                finished: false, ..
            } => window::frames().map(ProbeMessage::Frame),
            ProbeKindState::Idle { .. } | ProbeKindState::Frames { finished: true, .. } => {
                Subscription::none()
            }
        };

        Subscription::batch([snapshots, shutdown, close, frames])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{
        Background, Transformation,
        advanced::{clipboard, image, renderer::Quad},
    };

    struct TestRenderer;

    impl IcedRenderer for TestRenderer {
        fn start_layer(&mut self, _bounds: Rectangle) {}
        fn end_layer(&mut self) {}
        fn start_transformation(&mut self, _transformation: Transformation) {}
        fn end_transformation(&mut self) {}
        fn fill_quad(&mut self, _quad: Quad, _background: impl Into<Background>) {}
        fn reset(&mut self, _new_bounds: Rectangle) {}
        fn allocate_image(
            &mut self,
            _handle: &image::Handle,
            _callback: impl FnOnce(Result<image::Allocation, image::Error>) + Send + 'static,
        ) {
        }
    }

    struct TestClipboard;

    impl Clipboard for TestClipboard {
        fn read(&self, _kind: clipboard::Kind) -> Option<String> {
            None
        }

        fn write(&mut self, _kind: clipboard::Kind, _contents: String) {}
    }

    /// Widget that requests repeated redraws without publishing any application message
    struct SelfRedrawingWidget;

    impl Widget<(), Theme, TestRenderer> for SelfRedrawingWidget {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fixed(16.0), Length::Fixed(16.0))
        }

        fn layout(
            &mut self,
            _tree: &mut Tree,
            _renderer: &TestRenderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(limits.resolve(16.0, 16.0, Size::ZERO))
        }

        fn update(
            &mut self,
            _tree: &mut Tree,
            event: &Event,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _renderer: &TestRenderer,
            _clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, ()>,
            _viewport: &Rectangle,
        ) {
            if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
                shell.request_redraw();
            }
        }

        fn draw(
            &self,
            _tree: &Tree,
            _renderer: &mut TestRenderer,
            _theme: &Theme,
            _style: &renderer::Style,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _viewport: &Rectangle,
        ) {
        }
    }

    fn noop_draw(_seq: u64, _elapsed_us: u128) {}

    #[test]
    fn draw_counter_observes_widget_redraws_without_application_messages() {
        let draws = Arc::new(AtomicU64::new(0));
        let mut view_calls = 0_u64;
        let mut renderer = TestRenderer;
        let mut clipboard = TestClipboard;
        let viewport = Rectangle::with_size(Size::new(64.0, 64.0));

        // Build the interface once (one view call)
        view_calls = view_calls.saturating_add(1);
        let mut root: Element<'_, (), Theme, TestRenderer> = Element::new(DrawCounter::new(
            Element::new(SelfRedrawingWidget),
            Instant::now(),
            Arc::clone(&draws),
            noop_draw,
        ));
        let mut tree = Tree::new(&root);
        let layout_node = root
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::NONE);

        // Simulate three widget-driven RedrawRequested cycles on the cached interface
        for _ in 0..3 {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            let event = Event::Window(window::Event::RedrawRequested(Instant::now()));
            root.as_widget_mut().update(
                &mut tree,
                &event,
                Layout::new(&layout_node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut clipboard,
                &mut shell,
                &viewport,
            );
            assert_eq!(
                shell.redraw_request(),
                window::RedrawRequest::NextFrame,
                "child widget requested another redraw"
            );
            assert!(
                messages.is_empty(),
                "widget redraw must not emit app messages"
            );
            root.as_widget().draw(
                &tree,
                &mut renderer,
                &Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&layout_node),
                mouse::Cursor::Unavailable,
                &viewport,
            );
        }

        assert_eq!(view_calls, 1);
        assert_eq!(draws.load(Ordering::Relaxed), 3);
    }
}
