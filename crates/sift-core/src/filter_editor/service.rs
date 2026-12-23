//! The service that owns the filter files

use std::{io::ErrorKind, mem, path::PathBuf, sync::Arc, time::SystemTime};

use sift_filter::Document;
use sift_game::Game;
use sift_item::Item;
use sift_store::{Checkpoint, Error, FilterChange, FilterFile};
use tokio::{sync::watch, task::spawn_blocking};

use crate::{
    filter_editor::{
        FilterAction, FilterRequest, FilterSession, FilterState, FilterView, Focus, Inbox, Notice,
        OpenFilter, OpenFilters, SavedFilter, TierChange, TierRequest, Unreadable,
    },
    price_check::{CheckId, PriceCheckState},
};

/// Loads, edits and saves the loot filters
pub struct FilterEditor {
    games: Vec<Desk>,
    state: watch::Sender<FilterState>,
    /// Read for the item the editor is about, and written when a save
    /// changes that item's verdict
    price_check: watch::Sender<PriceCheckState>,
    open: watch::Sender<OpenFilters>,
}

/// One game's filter file and what is open of it
struct Desk {
    path: PathBuf,
    /// Where checkpoints go
    data: PathBuf,
    filter: SavedFilter,
    opened: Result<Opened, Unreadable>,
    /// Kept for a file that loads only later
    item: Option<Item>,
    notice: Option<Notice>,
    /// The newest tier request and whether it was done
    answer: Option<(u64, bool)>,
}

struct Opened {
    file: FilterFile,
    session: FilterSession,
    checkpoints: Vec<Checkpoint>,
}

enum Event {
    Check(PriceCheckState),
    Requests(Vec<FilterRequest>),
}

impl FilterEditor {
    /// An editor without filters that publishes to `state` and follows the
    /// checks of `price_check`
    #[must_use]
    pub fn new(
        state: watch::Sender<FilterState>,
        price_check: watch::Sender<PriceCheckState>,
    ) -> Self {
        Self {
            games: Vec::new(),
            state,
            price_check,
            open: watch::Sender::default(),
        }
    }

    /// The filters with their edits, for the economy audit
    #[must_use]
    pub fn open_filters(&self) -> watch::Receiver<OpenFilters> {
        self.open.subscribe()
    }

    /// Edit the filter file at `path`
    ///
    /// `filter` is shared with the price checker's
    /// [`GameData`](crate::price_check::GameData). Checkpoints go under
    /// `data`, the application's data directory. Nothing is read before
    /// [`FilterEditor::serve`].
    #[must_use]
    pub fn with_filter(mut self, filter: SavedFilter, path: PathBuf, data: PathBuf) -> Self {
        self.games
            .retain(|desk| desk.filter.game() != filter.game());
        self.games.push(Desk {
            path,
            data,
            filter,
            opened: Err(Unreadable::Missing),
            item: None,
            notice: None,
            answer: None,
        });
        self
    }

    /// Load the filters, then run requests until every sender is dropped
    pub async fn serve(self, mut requests: Inbox) {
        let mut checks = self.price_check.subscribe();
        let start = checks.borrow_and_update().clone();
        let mut seen = check_id(&start);
        let opened = blocking(self, |editor| {
            editor.open();
            editor.handle(Event::Check(start));
        });
        let Some(mut editor) = opened.await else {
            return;
        };
        loop {
            let event = tokio::select! {
                requests = requests.recv_all() => match requests {
                    Some(requests) => Event::Requests(requests),
                    None => return,
                },
                changed = checks.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let check = checks.borrow_and_update().clone();
                    // New prices of the same item are none of the editor's
                    // business
                    let id = check_id(&check);
                    if id == seen {
                        continue;
                    }
                    seen = id;
                    Event::Check(check)
                }
            };
            let Some(handled) = blocking(editor, |editor| editor.handle(event)).await else {
                return;
            };
            editor = handled;
        }
    }

    fn open(&mut self) {
        for desk in &mut self.games {
            desk.opened = desk.open();
            desk.share();
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Check(PriceCheckState::Active(check)) => {
                let item = &check.card.item;
                if let Some(desk) = self.desk(item.game()) {
                    desk.check(item.clone());
                }
            }
            Event::Check(PriceCheckState::Idle) => {}
            Event::Requests(requests) => {
                for FilterRequest { game, action } in requests {
                    if let Some(desk) = self.desk(game) {
                        desk.run(action);
                    }
                }
            }
        }
        self.publish();
    }

    fn desk(&mut self, game: Game) -> Option<&mut Desk> {
        self.games
            .iter_mut()
            .find(|desk| desk.filter.game() == game)
    }

    fn publish(&self) {
        // The verdict of a check that raced a save may be from before it
        self.price_check.send_if_modified(|state| {
            let PriceCheckState::Active(check) = state else {
                return false;
            };
            let item = &check.card.item;
            let desk = self
                .games
                .iter()
                .find(|desk| desk.filter.game() == item.game());
            let Some(verdict) = desk.map(|desk| desk.filter.verdict(item)) else {
                return false;
            };
            let changed = check.card.verdict != verdict;
            if changed {
                Arc::make_mut(check).card.verdict = verdict;
            }
            changed
        });
        self.open.send_if_modified(|open| {
            let mut changed = false;
            for desk in &self.games {
                changed |= desk.show_edits(open.get_mut(desk.filter.game()));
            }
            changed
        });
        let views = self
            .games
            .iter()
            .map(|desk| (desk.filter.game(), desk.view()));
        let views: Vec<_> = views.collect();
        self.state.send_if_modified(|state| {
            views.into_iter().fold(false, |changed, (game, view)| {
                state.set(game, view) || changed
            })
        });
    }
}

impl Desk {
    fn open(&self) -> Result<Opened, Unreadable> {
        let file = FilterFile::load(&self.path, &self.data).map_err(|error| {
            tracing::warn!(%error, "could not read the filter file");
            match error {
                Error::Io(error) if error.kind() == ErrorKind::NotFound => Unreadable::Missing,
                _ => Unreadable::Refused,
            }
        })?;
        let document = self.parse(file.bytes().to_vec())?;
        let mut session = FilterSession::new(self.filter.clone(), Arc::new(document));
        if let Ok(former) = &self.opened {
            session = session.following(&former.session);
        }
        if let Some(item) = &self.item {
            session.check(item.clone());
        }
        let checkpoints = checkpoints(&file);
        Ok(Opened {
            file,
            session,
            checkpoints,
        })
    }

    fn parse(&self, bytes: Vec<u8>) -> Result<Document, Unreadable> {
        Document::from_bytes(bytes, self.filter.game()).map_err(|error| {
            tracing::warn!(%error, "the filter file is no text");
            Unreadable::NotText
        })
    }

    /// Give verdicts the version on disk
    fn share(&self) {
        let opened = self.opened.as_ref().ok();
        self.filter
            .replace(opened.map(|opened| Arc::clone(opened.session.saved())));
    }

    fn check(&mut self, item: Item) {
        if let Ok(opened) = &mut self.opened {
            opened.session.check(item.clone());
        }
        self.item = Some(item);
        self.notice = None;
    }

    fn run(&mut self, action: FilterAction) {
        self.notice = match action {
            FilterAction::Reload => self.reload(),
            FilterAction::Overwrite => self.overwrite(),
            FilterAction::Restore(taken) => self.restore(taken),
            FilterAction::Dismiss => None,
            FilterAction::Tiers(request) => self.change_tiers(request),
            action => self
                .opened
                .as_mut()
                .ok()
                .and_then(|opened| opened.run(action)),
        };
        self.share();
    }

    /// Move tiers or take that back, if `request` is about this version
    fn change_tiers(&mut self, TierRequest { id, of, change }: TierRequest) -> Option<Notice> {
        let session = self.opened.as_mut().ok().map(|opened| &mut opened.session);
        let session = session.filter(|session| Arc::ptr_eq(session.shared(), &of));
        let done = session.is_some_and(|session| match change {
            TierChange::Move(moves) => session
                .move_tiers(moves)
                .inspect_err(|error| tracing::warn!(%error, "could not move the tiers"))
                .is_ok(),
            TierChange::Undo => {
                let undo = session.last_moves().is_some();
                if undo {
                    session.undo();
                }
                undo
            }
        });
        self.answer = Some((id, done));
        // The audit tells the user; what the filter tab said still holds
        self.notice.take()
    }

    /// Bring `known` up to date; whether it was not
    ///
    /// Some of what is open, such as the item, changes without any news for
    /// others.
    fn show_edits(&self, known: &mut Option<OpenFilter>) -> bool {
        let session = self.opened.as_ref().ok().map(|opened| &opened.session);
        let same = match (known.as_ref(), session) {
            (None, None) => true,
            (Some(known), Some(session)) => {
                Arc::ptr_eq(&known.document, session.shared()) && known.answer == self.answer
            }
            _ => false,
        };
        if !same {
            *known = session.map(|session| OpenFilter {
                document: Arc::clone(session.shared()),
                undo: session.last_moves().cloned(),
                answer: self.answer,
            });
        }
        !same
    }

    /// Load the file; the edits go only once it loaded
    fn reload(&mut self) -> Option<Notice> {
        match (self.open(), &self.opened) {
            (Err(error), Ok(_)) => Some(Notice::ReloadFailed(error)),
            (opened, _) => {
                self.opened = opened;
                None
            }
        }
    }

    /// Save over the version another program wrote
    ///
    /// Loading that version first lets the save keep it as a checkpoint.
    fn overwrite(&mut self) -> Option<Notice> {
        let opened = self.opened.as_mut().ok()?;
        match FilterFile::load(&self.path, &self.data) {
            Ok(file) => {
                let known = mem::replace(&mut opened.file, file);
                let failed = opened.save();
                if failed.is_some() {
                    // Or the next plain save would overwrite without asking
                    opened.file = known;
                }
                failed
            }
            Err(error) => Some(save_failure(&error, true)),
        }
    }

    fn restore(&mut self, taken: SystemTime) -> Option<Notice> {
        let opened = self.opened.as_mut().ok()?;
        let checkpoint = opened
            .checkpoints
            .iter()
            .find(|checkpoint| checkpoint.taken() == taken)?;
        // Checked before it replaces a filter that works
        let readable = checkpoint
            .read()
            .is_ok_and(|bytes| Document::from_bytes(bytes, self.filter.game()).is_ok());
        if !readable {
            return Some(Notice::RestoreFailed);
        }
        match opened.file.restore(checkpoint) {
            Ok(()) => self.reload(),
            Err(error @ Error::FilterConflict(_)) => Some(save_failure(&error, false)),
            Err(error) => {
                tracing::warn!(%error, "could not restore a filter checkpoint");
                Some(Notice::RestoreFailed)
            }
        }
    }

    fn view(&self) -> FilterView {
        let name = self.path.file_name().unwrap_or_default();
        let view = FilterView {
            file: name.to_string_lossy().into_owned(),
            modified: false,
            can_undo: false,
            can_redo: false,
            backups: Vec::new(),
            notice: self.notice.clone(),
            focus: Focus::NoItem,
        };
        match &self.opened {
            Ok(Opened {
                session,
                checkpoints,
                ..
            }) => FilterView {
                modified: session.is_modified(),
                can_undo: session.can_undo(),
                can_redo: session.can_redo(),
                backups: checkpoints.iter().map(Checkpoint::taken).collect(),
                focus: session.focus(),
                ..view
            },
            Err(error) => FilterView {
                focus: Focus::Unreadable(*error),
                ..view
            },
        }
    }
}

impl Opened {
    fn run(&mut self, action: FilterAction) -> Option<Notice> {
        match action {
            FilterAction::Edit { edit, drag } => {
                let error = self.session.apply(&edit, drag).err()?;
                return Some(Notice::Refused { edit, error });
            }
            FilterAction::Undo => self.session.undo(),
            FilterAction::Redo => self.session.redo(),
            FilterAction::ShowItemRule => self.session.show_item_rule(),
            FilterAction::Save => return self.save(),
            // Handled by the desk, as they replace what is open
            FilterAction::Overwrite
            | FilterAction::Reload
            | FilterAction::Restore(_)
            | FilterAction::Dismiss
            | FilterAction::Tiers(_) => {}
        }
        None
    }

    fn save(&mut self) -> Option<Notice> {
        let text = self.session.document().text();
        if let Err(error) = self.file.save(text.as_bytes().to_vec()) {
            return Some(save_failure(&error, true));
        }
        self.session.mark_saved();
        self.checkpoints = checkpoints(&self.file);
        None
    }
}

fn save_failure(error: &Error, saving: bool) -> Notice {
    tracing::warn!(%error, "could not write the filter file");
    match error {
        Error::FilterConflict(FilterChange::Modified) => Notice::Changed { saving },
        Error::FilterConflict(FilterChange::Missing) => Notice::Missing,
        Error::Io(error) if error.kind() == ErrorKind::NotFound => Notice::Missing,
        Error::FilterReadOnly => Notice::WriteProtected,
        _ => Notice::SaveFailed,
    }
}

/// A list that cannot be read only hides the backups
fn checkpoints(file: &FilterFile) -> Vec<Checkpoint> {
    file.checkpoints().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not list the filter checkpoints");
        Vec::new()
    })
}

fn check_id(state: &PriceCheckState) -> Option<CheckId> {
    match state {
        PriceCheckState::Active(check) => Some(check.id),
        PriceCheckState::Idle => None,
    }
}

/// Run `work` on a thread that may block; `None` when it panicked or the
/// runtime is shutting down
async fn blocking(
    mut editor: FilterEditor,
    work: impl FnOnce(&mut FilterEditor) + Send + 'static,
) -> Option<FilterEditor> {
    let task = spawn_blocking(move || {
        work(&mut editor);
        editor
    });
    task.await
        .inspect_err(|error| tracing::error!(%error, "the filter editor stopped"))
        .ok()
}
