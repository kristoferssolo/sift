//! Editing one filter in memory: the item it is about, the shown rule and
//! the undo history

use std::sync::Arc;

use sift_filter::{Applied, BlockId, Document, Edit, EditError, Editor, LastBase};
use sift_item::Item;
use sift_store::FilterFile;

use crate::filter_editor::{
    Fit, Focus, RuleView, SavedFilter, TierMoves,
    rule::{self, Decision, Kind},
};

/// A filter being edited
///
/// Every change goes through [`Editor`]. The session adds which rule shows:
/// the one that decides about the item until an edit or undo stays with the
/// rule it changed.
#[derive(Debug)]
pub struct FilterSession {
    filter: SavedFilter,
    saved: Arc<Document>,
    /// Told by the file as it was loaded, because an edit can take the last
    /// sign of it away; `None` when the file had none
    kind: Option<Kind>,
    /// Made by the first edit, as it keeps two more versions of the filter
    editor: Option<Editor>,
    item: Option<Item>,
    /// The rule to show; `None` follows the item
    pinned: Option<BlockId>,
    /// The base types to show for a rule, those taken out included
    offered: Option<(BlockId, Vec<String>)>,
    /// One step per undoable edit, latest last
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The drag that made the latest step
    drag: Option<u32>,
}

/// The rule to show before and after an edit
#[derive(Clone, Debug)]
struct Step {
    before: Option<BlockId>,
    after: Option<BlockId>,
    /// What the edit moved, when it was a [`FilterSession::move_tiers`]
    moved: Option<TierMoves>,
}

impl FilterSession {
    /// A session on the `saved` filter; `filter` tells base types
    #[must_use]
    pub fn new(filter: SavedFilter, saved: Arc<Document>) -> Self {
        Self {
            filter,
            kind: Kind::of(&saved),
            saved,
            editor: None,
            item: None,
            pinned: None,
            offered: None,
            done: Vec::new(),
            undone: Vec::new(),
            drag: None,
        }
    }

    /// Take over the kind of filter from `former`, an older version of the
    /// file, unless this one tells its own
    #[must_use]
    pub(super) fn following(mut self, former: &Self) -> Self {
        self.kind = self.kind.or(former.kind);
        self
    }

    /// Remember with `file` which kind of filter this is, for a later start
    /// at which the file no longer tells
    ///
    /// Reads and writes on the calling thread.
    #[must_use]
    pub(super) fn remembering(mut self, file: &FilterFile) -> Self {
        let noted = file.note().as_deref().and_then(Kind::noted);
        self.kind = self.kind.or(noted);
        let kind = self.kind.unwrap_or_default();
        if kind != noted.unwrap_or_default()
            && let Err(error) = file.set_note(kind.note())
        {
            tracing::warn!(%error, "could not remember the kind of the filter");
        }
        self
    }

    /// Show the rule for `item`; edits so far stay
    pub fn check(&mut self, item: Item) {
        self.item = Some(item);
        self.show_item_rule();
    }

    /// Go back from an edited rule to the one that decides about the item
    pub fn show_item_rule(&mut self) {
        self.pinned = None;
        self.offered = None;
        self.drag = None;
        self.offer();
    }

    /// The filter with every edit
    #[must_use]
    pub fn document(&self) -> &Document {
        self.editor.as_ref().map_or(&self.saved, Editor::document)
    }

    /// The filter with every edit, to keep; the same pointer means the same
    /// version
    #[must_use]
    pub fn shared(&self) -> &Arc<Document> {
        self.editor.as_ref().map_or(&self.saved, Editor::shared)
    }

    /// The version on disk
    #[must_use]
    pub const fn saved(&self) -> &Arc<Document> {
        &self.saved
    }

    #[must_use]
    pub fn is_modified(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::is_modified)
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::can_undo)
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::can_redo)
    }

    /// Take the current text as the version on disk
    pub fn mark_saved(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.mark_saved();
            self.saved = Arc::clone(editor.shared());
        }
        self.drag = None;
    }

    /// Apply `edit` and stay with the rule it changed
    ///
    /// Edits with the same `drag` make one undo step: each replaces the
    /// one before it.
    ///
    /// # Errors
    ///
    /// Returns the editor's [`EditError`] and changes nothing.
    pub fn apply(&mut self, edit: &Edit, drag: Option<u32>) -> Result<Applied, EditError> {
        if drag.is_some() && drag == self.drag {
            self.undo();
        }
        self.drag = None;
        let Some((block, target)) = blocks_of(edit) else {
            return self.apply_moves(edit, None);
        };
        let place = |id| self.document().blocks().position(|block| block.id() == id);
        let (from, to) = (place(block), target.and_then(place));
        let editor = self.editor();
        let applied = editor.apply(edit)?;
        let after = match applied {
            Applied::Unchanged => return Ok(applied),
            Applied::Changed => Some(target.unwrap_or(block)),
            // The ids are new, and the rules after the lost one moved up
            Applied::CommentedOut => to.and_then(|to| {
                let lost_before = usize::from(from.is_some_and(|from| from < to));
                let place = to.checked_sub(lost_before)?;
                Some(editor.document().blocks().nth(place)?.id())
            }),
        };
        self.done.push(Step {
            before: Some(block),
            after,
            moved: None,
        });
        self.undone.clear();
        self.pinned = after;
        self.drag = drag;
        self.offer();
        Ok(applied)
    }

    /// Move base types between tiers in one step, all of them or none
    ///
    /// The shown rule stays, unless a tier lost all its names: that gives
    /// the rules new ids, and the item's rule shows.
    ///
    /// # Errors
    ///
    /// Returns the editor's [`EditError`] and changes nothing.
    pub fn move_tiers(&mut self, moved: TierMoves) -> Result<Applied, EditError> {
        let edit = Edit::MoveBases {
            moves: moved.moves.clone(),
            // A rule without names would match everything
            last: LastBase::CommentOut,
        };
        self.apply_moves(&edit, Some(moved))
    }

    fn apply_moves(&mut self, edit: &Edit, moved: Option<TierMoves>) -> Result<Applied, EditError> {
        self.drag = None;
        let applied = self.editor().apply(edit)?;
        if applied == Applied::Unchanged {
            return Ok(applied);
        }
        let before = self.pinned;
        self.pinned = before.filter(|_| applied == Applied::Changed);
        self.done.push(Step {
            before,
            after: self.pinned,
            moved,
        });
        self.undone.clear();
        self.offer();
        Ok(applied)
    }

    /// The moves that [`FilterSession::undo`] would take back; `None` when
    /// the latest edit was another one
    #[must_use]
    pub fn last_moves(&self) -> Option<&TierMoves> {
        self.done.last()?.moved.as_ref()
    }

    fn editor(&mut self) -> &mut Editor {
        self.editor
            .get_or_insert_with(|| Editor::new(Arc::clone(&self.saved)))
    }

    /// Take the latest edit back and show its rule
    pub fn undo(&mut self) {
        self.drag = None;
        if self.editor.as_mut().is_some_and(Editor::undo)
            && let Some(step) = self.done.pop()
        {
            self.pinned = step.before;
            self.undone.push(step);
            self.offer();
        }
    }

    /// Bring the latest undone edit back and show its rule
    pub fn redo(&mut self) {
        self.drag = None;
        if self.editor.as_mut().is_some_and(Editor::redo)
            && let Some(step) = self.undone.pop()
        {
            self.pinned = step.after;
            self.done.push(step);
            self.offer();
        }
    }

    /// Keep the base types of the shown rule on offer after an edit takes
    /// them out, as long as the same rule shows
    fn offer(&mut self) {
        let Some(block) = self.shown() else {
            self.offered = None;
            return;
        };
        let listed = self
            .document()
            .block(block)
            .map_or_default(rule::listed_bases);
        let mut names = match self.offered.take() {
            Some((offered, names)) if offered == block => names,
            _ => Vec::new(),
        };
        for name in listed {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        self.offered = Some((block, names));
    }

    fn decision(&self) -> Option<Decision<'_>> {
        Decision::of(self.document(), self.item.as_ref()?, &self.filter.context())
    }

    /// The rule that shows
    fn shown(&self) -> Option<BlockId> {
        self.pinned.or_else(|| match self.decision()? {
            Decision::Rule(block, ..) => Some(block.id()),
            Decision::Unmatched | Decision::Import { .. } => None,
        })
    }

    /// What the view shows
    #[must_use]
    pub fn focus(&self) -> Focus {
        let Some(decision) = self.decision() else {
            return Focus::NoItem;
        };
        let pinned = self.pinned.and_then(|id| self.document().block(id));
        let (block, fit, style) = match (pinned, decision) {
            (None, Decision::Rule(block, fit, style)) => (block, fit, style),
            (Some(pinned), Decision::Rule(block, fit, style)) if pinned.id() == block.id() => {
                (block, fit, style)
            }
            (Some(pinned), _) => (pinned, Fit::Misses, pinned.label()),
            (None, Decision::Unmatched) => return Focus::Unmatched,
            (None, Decision::Import { line, file }) => return Focus::Import { line, file },
        };
        let offered = match &self.offered {
            Some((id, names)) if *id == block.id() => names.as_slice(),
            _ => &[],
        };
        let context = self.filter.context();
        let base = self.item.as_ref().and_then(|item| context.base_type(item));
        let bases = rule::bases(block, offered, base);
        Focus::Rule(Arc::new(RuleView {
            id: block.id(),
            fit,
            visibility: block.visibility(),
            choices: self.kind.unwrap_or_default().choices(),
            tiers: rule::tiers(block),
            listed: rule::listed(&bases),
            conditions: rule::conditions(block),
            bases,
            style,
        }))
    }
}

/// The rule an edit changes and, for a move, the one it moves to; `None`
/// for an edit of many rules
const fn blocks_of(edit: &Edit) -> Option<(BlockId, Option<BlockId>)> {
    match edit {
        Edit::Visibility { block, .. }
        | Edit::Set { block, .. }
        | Edit::Unset { block, .. }
        | Edit::AddBase { block, .. }
        | Edit::RemoveBase { block, .. } => Some((*block, None)),
        Edit::MoveBase { from, to, .. } => Some((*from, Some(*to))),
        Edit::MoveBases { .. } => None,
    }
}
