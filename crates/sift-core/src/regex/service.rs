//! The service: one engine per tool, one search at a time for each

use std::collections::HashMap;

use sift_data::baseline;
use sift_game::Game;
use sift_regex::Engine;
use sift_store::{Error, State};
use tokio::{
    sync::watch,
    task::{Id, JoinError, JoinSet},
};

use crate::regex::{
    Answered, Inbox, Mods, QueryId, RegexState, Request, SharedEngine, ToolId, ToolState,
    presets::{self, Change, ChangeId, Outcome, Presets},
    queue::Query,
};

/// Builds search strings and keeps presets, and publishes both
pub struct RegexService {
    state: watch::Sender<RegexState>,
    store: State,
    slots: HashMap<ToolId, Slot>,
    jobs: JoinSet<Done>,
}

/// One tool's engine and work
#[derive(Default)]
struct Slot {
    engine: Option<SharedEngine>,
    /// The newest selection that has no job yet
    next: Option<Query>,
    /// The newest selection taken so far
    seen: Option<QueryId>,
    running: Option<Id>,
}

/// What one job leaves behind
struct Done {
    of: ToolId,
    /// `None` when the engine could not be built
    engine: Option<SharedEngine>,
    answer: Option<Answered>,
}

impl RegexService {
    /// A service that publishes to `state` and keeps presets in `store`
    #[must_use]
    pub fn new(state: watch::Sender<RegexState>, store: State) -> Self {
        Self {
            state,
            store,
            slots: HashMap::new(),
            jobs: JoinSet::new(),
        }
    }

    /// Answer what arrives in `inbox` until its senders are gone
    ///
    /// Nothing runs between requests.
    pub async fn serve(mut self, mut inbox: Inbox) {
        loop {
            tokio::select! {
                click = inbox.clicks.recv() => match click {
                    Some(click) => self.take(click).await,
                    None => return,
                },
                Ok(()) = inbox.queries.changed() => {
                    let queries = inbox.queries.borrow_and_update().clone();
                    for (of, query) in queries {
                        self.search(of, query);
                    }
                },
                Some(done) = self.jobs.join_next_with_id() => self.finish(done),
            }
        }
    }

    async fn take(&mut self, request: Request) {
        match request {
            Request::Open(of) => {
                if !self.has_presets(of.game) {
                    self.publish_presets(of.game, None).await;
                }
                if self.slots.entry(of).or_default().engine.is_none() {
                    self.start(of);
                }
            }
            Request::Search { of, id, request } => self.search(of, Query { id, request }),
            Request::Save {
                id,
                preset,
                overwrite,
            } => {
                let result = presets::save(&self.store, &preset, overwrite).await;
                self.changed(preset.game, id, result).await;
            }
            Request::Delete { id, game, name } => {
                let result = presets::delete(&self.store, game, &name).await;
                self.changed(game, id, result).await;
            }
        }
    }

    /// Search for `query` next, unless it was taken before
    fn search(&mut self, of: ToolId, query: Query) {
        let slot = self.slots.entry(of).or_default();
        if slot.seen < Some(query.id) {
            slot.seen = Some(query.id);
            slot.next = Some(query);
            self.start(of);
        }
    }

    /// Start the next job of a tool that has none running
    fn start(&mut self, of: ToolId) {
        let slot = self.slots.entry(of).or_default();
        if slot.running.is_some() {
            return;
        }
        let engine = slot.engine.clone();
        let query = slot.next.take();
        if engine.is_none() {
            publish_tool(&self.state, of, Mods::Loading, None);
        }
        let job = self.jobs.spawn_blocking(move || run(of, engine, query));
        slot.running = Some(job.id());
    }

    fn finish(&mut self, done: Result<(Id, Done), JoinError>) {
        let done = done.map(|(_, done)| done).or_else(|error| {
            tracing::error!(%error, "a regex job failed");
            let of = self
                .slots
                .iter()
                .find_map(|(of, slot)| (slot.running == Some(error.id())).then_some(*of));
            of.map(|of| Done {
                of,
                engine: None,
                answer: None,
            })
            .ok_or(error)
        });
        let Ok(Done { of, engine, answer }) = done else {
            return;
        };
        let slot = self.slots.entry(of).or_default();
        slot.running = None;
        slot.engine.clone_from(&engine);
        let Some(engine) = engine else {
            slot.next = None;
            publish_tool(&self.state, of, Mods::Failed, None);
            return;
        };
        // An answer that a waiting selection replaces is not worth showing
        let newer = slot.next.is_some();
        publish_tool(
            &self.state,
            of,
            Mods::Ready(engine),
            answer.filter(|_| !newer),
        );
        if newer {
            self.start(of);
        }
    }

    fn has_presets(&self, game: Game) -> bool {
        let state = self.state.borrow();
        state
            .presets(game)
            .is_some_and(|presets| presets.saved.is_some())
    }

    async fn changed(&self, game: Game, id: ChangeId, result: Result<Outcome, Error>) {
        let outcome = result.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not change the regex presets");
            Outcome::Failed
        });
        self.publish_presets(game, Some(Change { id, outcome }))
            .await;
    }

    /// Publish the stored presets of `game` after `last`; a list read
    /// earlier stays when the store cannot be read now
    async fn publish_presets(&self, game: Game, last: Option<Change>) {
        let saved = presets::load(&self.store, game)
            .await
            .inspect_err(|error| tracing::warn!(%error, "could not read the regex presets"))
            .ok();
        self.state.send_modify(|state| {
            let saved = saved.or_else(|| state.presets(game)?.saved.clone());
            // A view may not have seen how its change ended yet
            let last = last.or_else(|| state.presets(game)?.last);
            state.set_presets(game, Presets { saved, last });
        });
    }
}

/// Publish a tool's mods, and its answer if there is a new one
fn publish_tool(
    state: &watch::Sender<RegexState>,
    of: ToolId,
    mods: Mods,
    answer: Option<Answered>,
) {
    state.send_modify(|state| {
        let answer = answer.or_else(|| state.tool(of)?.answer.clone());
        state.set_tool(of, ToolState { mods, answer });
    });
}

/// Build the engine if there is none yet, then answer `query`
fn run(of: ToolId, engine: Option<SharedEngine>, query: Option<Query>) -> Done {
    let engine = engine.or_else(|| load(of));
    let answer = engine.as_ref().zip(query).map(|(engine, query)| Answered {
        id: query.id,
        result: engine.engine().search(&query.request),
    });
    Done { of, engine, answer }
}

fn load(ToolId { game, tool }: ToolId) -> Option<SharedEngine> {
    let tables = baseline(game)
        .inspect_err(|error| tracing::error!(%error, %game, "the game data is unreadable"))
        .ok()?;
    Engine::new(game, tool, &tables)
        .inspect_err(|error| tracing::error!(%error, %game, %tool, "no search engine"))
        .ok()
        .map(SharedEngine::from)
}
