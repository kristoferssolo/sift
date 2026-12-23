//! Edits that rewrite only the text they concern

mod diff;
mod label;
mod rewrite;
mod setting;
mod splice;
mod style;
mod tier;

use std::sync::Arc;

use thiserror::Error;

pub use crate::edit::{
    diff::Hunk,
    label::LabelStyle,
    setting::{Property, Setting, Sound},
    style::{
        AlertSound, Beam, Color, CustomSound, EffectColor, FontSize, IconShape, IconSize,
        MinimapIcon, SoundFile, SoundId, ValueError, Volume,
    },
    tier::{BaseLineError, Tier, TierError, TierTag},
};
use crate::{
    edit::splice::Step,
    keyword::Visibility,
    syntax::{Block, BlockId, Document},
};

/// What to do when an edit takes the last base type out of a block
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LastBase {
    /// Fail with [`EditError::LastBase`]
    Refuse,
    /// Comment out the whole block, the base type's line included
    CommentOut,
}

/// One base type that changes tiers
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BaseMove {
    pub from: BlockId,
    /// A sibling of `from`, from [`Block::tiers`]
    pub to: BlockId,
    pub base: String,
}

/// One change to a filter
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Edit {
    Visibility {
        block: BlockId,
        to: Visibility,
    },
    Set {
        block: BlockId,
        setting: Setting,
    },
    /// Delete the lines that set a property
    Unset {
        block: BlockId,
        property: Property,
    },
    /// List a base type in a block
    AddBase {
        block: BlockId,
        base: String,
    },
    RemoveBase {
        block: BlockId,
        base: String,
        last: LastBase,
    },
    /// Move a base type to a sibling from [`Block::tiers`]
    ///
    /// `last` applies to the block it leaves. Only the lists change, so
    /// another condition of the target can still turn the item away; the
    /// verdict on the edited document tells.
    MoveBase {
        from: BlockId,
        to: BlockId,
        base: String,
        last: LastBase,
    },
    /// Move several base types as one edit, all of them or none
    ///
    /// `last` applies to blocks that lose every name and get none.
    MoveBases {
        moves: Vec<BaseMove>,
        last: LastBase,
    },
}

/// Why an edit was refused; the document stays as it was
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum EditError {
    #[error("the block is no longer in the filter")]
    UnknownBlock,
    #[error(transparent)]
    Tier(#[from] TierError),
    #[error(transparent)]
    BaseLine(#[from] BaseLineError),
    /// The block may still match the base type through a shorter name
    #[error("the block does not list `{0}`")]
    NotListed(String),
    #[error("`{0}` is the block's last base type")]
    LastBase(String),
    #[error("the blocks are not tiers of the same list")]
    NotSibling,
    #[error("`{0}` cannot name a base type")]
    InvalidName(String),
    #[error("`Hide` does not work in Ruthless filters, and this one uses `Minimal`")]
    HideInRuthless,
    #[error("`Minimal` works only in Ruthless filters, and this one uses `Hide`")]
    MinimalOutsideRuthless,
}

/// What an accepted edit did
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Applied {
    /// The filter already said so
    Unchanged,
    Changed,
    /// The edit commented a block out, so earlier [`BlockId`]s name nothing
    CommentedOut,
}

/// A filter being edited, with its undo history and its saved version
#[derive(Clone, Debug)]
pub struct Editor {
    saved: Arc<Document>,
    document: Arc<Document>,
    /// Versions before each edit, latest last
    undo: Vec<Version>,
    redo: Vec<Version>,
    /// Latest shape given to a document
    shapes: u32,
}

/// How to get from the current document to another version
#[derive(Clone, Debug)]
struct Version {
    step: Step,
    shape: u32,
}

impl Editor {
    /// Edit a document whose current text is the saved filter
    #[must_use]
    pub fn new(document: impl Into<Arc<Document>>) -> Self {
        let document = document.into();
        Self {
            saved: Arc::clone(&document),
            shapes: document.shape(),
            document,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// The filter with every edit applied
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The filter with every edit applied, to keep
    ///
    /// Every edit, undo and redo makes a new document, so the same pointer
    /// means the same version.
    #[must_use]
    pub const fn shared(&self) -> &Arc<Document> {
        &self.document
    }

    /// Apply an edit; a change clears what [`Editor::redo`] could bring back
    ///
    /// # Errors
    /// Returns [`EditError`] and changes nothing when the edit does not fit
    /// the filter.
    pub fn apply(&mut self, edit: &Edit) -> Result<Applied, EditError> {
        let mut step = Step::default();
        let commented_out = self.plan(&mut step, edit)?;
        if step.is_empty() {
            return Ok(Applied::Unchanged);
        }
        if commented_out {
            self.shapes = self.shapes.saturating_add(1);
        }
        let shape = if commented_out {
            self.shapes
        } else {
            self.document.shape()
        };
        self.redo.clear();
        let previous = self.go_to(&Version { step, shape });
        self.undo.push(previous);
        Ok(if commented_out {
            Applied::CommentedOut
        } else {
            Applied::Changed
        })
    }

    /// `true` when the step comments a block out
    fn plan(&self, step: &mut Step, edit: &Edit) -> Result<bool, EditError> {
        match edit {
            Edit::Visibility { block, to } => {
                rewrite::visibility(step, self.block(*block)?, *to)?;
            }
            Edit::Set { block, setting } => rewrite::set(step, self.block(*block)?, setting),
            Edit::Unset { block, property } => {
                rewrite::unset(step, self.block(*block)?, property.actions());
            }
            Edit::AddBase { block, base } => rewrite::add_base(step, self.block(*block)?, base)?,
            Edit::RemoveBase { block, base, last } => {
                return rewrite::remove_base(step, self.block(*block)?, base, *last);
            }
            Edit::MoveBase {
                from,
                to,
                base,
                last,
            } => {
                let (from, to) = (self.block(*from)?, self.block(*to)?);
                return rewrite::move_base(step, from, to, base, *last);
            }
            Edit::MoveBases { moves, last } => {
                return rewrite::move_bases(step, &self.document, moves, *last);
            }
        }
        Ok(false)
    }

    fn block(&self, id: BlockId) -> Result<Block<'_>, EditError> {
        self.document.block(id).ok_or(EditError::UnknownBlock)
    }

    /// Switch to another version and return the way back
    fn go_to(&mut self, version: &Version) -> Version {
        let text = version.step.apply(self.document.text());
        let (load, shape) = (self.document.load(), self.document.shape());
        let document = Document::parse(text, self.document.game())
            .with_load(load)
            .with_shape(version.shape);
        self.document = Arc::new(document);
        Version {
            step: version.step.inverse(),
            shape,
        }
    }

    /// Take back the latest edit; `false` when there is none
    pub fn undo(&mut self) -> bool {
        let Some(version) = self.undo.pop() else {
            return false;
        };
        let undone = self.go_to(&version);
        self.redo.push(undone);
        true
    }

    /// Bring back the latest undone edit; `false` when there is none
    pub fn redo(&mut self) -> bool {
        let Some(version) = self.redo.pop() else {
            return false;
        };
        let previous = self.go_to(&version);
        self.undo.push(previous);
        true
    }

    #[must_use]
    pub const fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub const fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Whether the text differs from the saved filter
    #[must_use]
    pub fn is_modified(&self) -> bool {
        self.document.text() != self.saved.text()
    }

    /// Lines that differ from the saved filter, in file order
    ///
    /// Edits that cancel out leave nothing here.
    #[must_use]
    pub fn diff(&self) -> Vec<Hunk<'_>> {
        diff::hunks(&self.saved, &self.document)
    }

    /// Take the current text as the saved filter; undo still goes back past it
    pub fn mark_saved(&mut self) {
        self.saved = Arc::clone(&self.document);
    }
}
