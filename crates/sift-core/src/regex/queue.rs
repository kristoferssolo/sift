//! The way from [`run`](crate::run) to the service, which never loses the
//! newest selection
//!
//! A full queue drops requests, which is fine for clicks but not for a
//! selection: the view would wait for its string forever. So selections do
//! not queue. Each tool has a place for its newest one.

use std::collections::HashMap;

use tokio::sync::{mpsc, watch};

use crate::regex::{QueryId, Request, ToolId};

/// Clicks that can wait, such as Save preset
const CLICKS: usize = 16;

/// A selection to build a string for
#[derive(Clone, Debug)]
pub(super) struct Query {
    pub(super) id: QueryId,
    pub(super) request: sift_regex::Request,
}

/// Each tool's newest selection
pub(super) type Queries = HashMap<ToolId, Query>;

/// Takes requests for a [`RegexService`](crate::regex::RegexService)
#[derive(Clone, Debug)]
pub struct Requests {
    clicks: mpsc::Sender<Request>,
    queries: watch::Sender<Queries>,
}

/// Where the service reads what [`Requests`] took
#[derive(Debug)]
pub struct Inbox {
    pub(super) clicks: mpsc::Receiver<Request>,
    pub(super) queries: watch::Receiver<Queries>,
}

/// Both ends of a new way to a service
#[must_use]
pub fn requests() -> (Requests, Inbox) {
    let (clicks, waiting) = mpsc::channel(CLICKS);
    let (queries, newest) = watch::channel(Queries::new());
    (
        Requests { clicks, queries },
        Inbox {
            clicks: waiting,
            queries: newest,
        },
    )
}

impl Requests {
    /// Pass `request` on without waiting; returns whether the service gets it
    ///
    /// A selection always replaces an older one of its tool. Anything else
    /// is dropped while too much waits.
    pub(crate) fn push(&self, request: Request) -> bool {
        match request {
            Request::Search { of, id, request } => {
                self.queries.send_if_modified(|queries| {
                    // A burst can arrive out of order
                    let newer = queries.get(&of).is_none_or(|query| query.id < id);
                    if newer {
                        queries.insert(of, Query { id, request });
                    }
                    newer
                });
                !self.queries.is_closed()
            }
            click => self.clicks.try_send(click).is_ok(),
        }
    }
}
