//! One game's filter file: loading, editing and saving it

use std::{io::ErrorKind, mem, path::PathBuf, sync::Arc, time::SystemTime};

use sift_filter::{Document, Visibility};
use sift_game::Game;
use sift_item::Item;
use sift_store::{Checkpoint, Error, FilterChange, FilterFile};

use crate::filter_editor::{
    FilterAction, FilterSession, FilterView, Focus, Notice, OpenFilter, SavedFilter, TierChange,
    TierRequest, Unreadable, Wanted,
};

/// One game's filter file and what is open of it
pub(super) struct Desk {
    /// The file that is open, or could not be opened; `None` without a
    /// filter
    path: Option<PathBuf>,
    /// The file the settings name, which waits while `path` has edits
    wanted: Option<PathBuf>,
    /// Where checkpoints go
    data: PathBuf,
    filter: SavedFilter,
    /// How many documents were loaded, so that requests made for one of
    /// them never change the next
    loads: u32,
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

impl Desk {
    /// The desk for `filter`'s game, whose checkpoints go under `data`
    pub(super) const fn new(filter: SavedFilter, data: PathBuf) -> Self {
        Self {
            path: None,
            wanted: None,
            data,
            filter,
            loads: 0,
            opened: Err(Unreadable::Missing),
            item: None,
            notice: None,
            answer: None,
        }
    }

    pub(super) const fn game(&self) -> Game {
        self.filter.game()
    }

    /// What the saved filter does with `item`
    pub(super) fn verdict(&self, item: &Item) -> Option<Visibility> {
        self.filter.verdict(item)
    }

    /// Open `file`, once the edits of another one are saved or taken back
    pub(super) fn want(&mut self, file: Option<PathBuf>) {
        self.wanted = file;
        self.follow();
    }

    /// Open the file the settings name, unless edits of another one wait
    fn follow(&mut self) {
        if self.path == self.wanted || self.is_modified() {
            return;
        }
        self.path.clone_from(&self.wanted);
        // So that nothing of the former filter reaches the new one
        self.opened = Err(Unreadable::Missing);
        self.notice = None;
        self.opened = self.open();
        self.share();
    }

    fn is_modified(&self) -> bool {
        self.opened
            .as_ref()
            .is_ok_and(|opened| opened.session.is_modified())
    }

    fn open(&mut self) -> Result<Opened, Unreadable> {
        let path = self.path.as_ref().ok_or(Unreadable::Missing)?;
        let file = FilterFile::load(path, &self.data).map_err(|error| {
            tracing::warn!(%error, "could not read the filter file");
            match error {
                Error::Io(error) if error.kind() == ErrorKind::NotFound => Unreadable::Missing,
                _ => Unreadable::Refused,
            }
        })?;
        self.loads = self.loads.wrapping_add(1);
        let document = self.parse(file.bytes().to_vec())?.with_load(self.loads);
        let mut session = FilterSession::new(self.filter.clone(), Arc::new(document));
        if let Ok(former) = &self.opened {
            session = session.following(&former.session);
        }
        session = session.remembering(&file);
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

    pub(super) fn check(&mut self, item: Item) {
        if let Ok(opened) = &mut self.opened {
            opened.session.check(item.clone());
        }
        self.item = Some(item);
        self.notice = None;
    }

    pub(super) fn run(&mut self, action: FilterAction) {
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
        self.follow();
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
    pub(super) fn show_edits(&self, known: &mut Option<OpenFilter>) -> bool {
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
        match FilterFile::load(self.path.as_ref()?, &self.data) {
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

    /// `None` without a filter
    pub(super) fn view(&self) -> Option<FilterView> {
        let name = self.path.as_ref()?.file_name().unwrap_or_default();
        let view = FilterView {
            file: name.to_string_lossy().into_owned(),
            modified: false,
            wanted: if self.path == self.wanted {
                Wanted::Open
            } else {
                Wanted::Other
            },
            can_undo: false,
            can_redo: false,
            backups: Vec::new(),
            notice: self.notice.clone(),
            focus: Focus::NoItem,
        };
        Some(match &self.opened {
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
        })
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
