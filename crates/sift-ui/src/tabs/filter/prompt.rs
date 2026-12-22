//! One-line messages above the rule, with the choices they leave

use std::time::{SystemTime, UNIX_EPOCH};

use sift_core::filter_editor::{FilterAction, FilterView, Fit, Notice, RuleView};
use sift_filter::{Edit, EditError, LastBase};
use sift_game::Game;
use sift_widgets::theme::TextClass;

use crate::tabs::{
    filter::{Message, wording},
    price::clock,
};

/// A line of text and the buttons that answer it
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Prompt {
    pub(super) text: String,
    pub(super) class: TextClass,
    pub(super) answers: Vec<(&'static str, Message)>,
}

impl Prompt {
    fn warning(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            class: TextClass::Warning,
            answers: Vec::new(),
        }
    }

    fn answer(mut self, label: &'static str, message: Message) -> Self {
        self.answers.push((label, message));
        self
    }
}

/// When a backup was replaced, such as `5 min ago`
pub(super) fn backup_age(taken: SystemTime, now: u64) -> String {
    let then = taken
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    clock::age(then, now)
}

/// Asks to give up the unsaved edits for the backup from `taken`
pub(super) fn restore(game: Game, taken: SystemTime, now: u64) -> Prompt {
    let age = backup_age(taken, now);
    let restore = Message::ask(game, FilterAction::Restore(taken));
    Prompt::warning(format!(
        "Restore the version from {age} and drop unsaved changes?"
    ))
    .answer("Restore", restore)
    .answer("Keep editing", Message::KeepEdits)
}

/// Why the last request failed
pub(super) fn notice(game: Game, view: &FilterView) -> Option<Prompt> {
    let ask = |action| Message::ask(game, action);
    let reload = if view.modified {
        "Reload, drop changes"
    } else {
        "Reload"
    };
    Some(match view.notice.as_ref()? {
        Notice::Refused { edit, error } => refused(game, edit, error),
        Notice::Changed { saving } => {
            let prompt = Prompt::warning("The filter file changed on disk")
                .answer(reload, ask(FilterAction::Reload));
            let prompt = if *saving {
                prompt.answer("Overwrite", ask(FilterAction::Overwrite))
            } else {
                prompt
            };
            prompt.answer("Keep editing", ask(FilterAction::Dismiss))
        }
        Notice::Missing => Prompt::warning("Not saved: the filter file is missing"),
        Notice::WriteProtected => Prompt::warning("Not saved: the filter file is write-protected"),
        Notice::SaveFailed => Prompt::warning("The filter file could not be saved"),
        Notice::ReloadFailed(error) => Prompt::warning(wording::unreadable(*error)),
        Notice::RestoreFailed => Prompt::warning("The backup could not be restored"),
    })
}

/// A refused edit; taking the last base type can still switch the rule off
fn refused(game: Game, edit: &Edit, error: &EditError) -> Prompt {
    let prompt = Prompt::warning(wording::refusal(error));
    let off = match (error, edit.clone()) {
        (EditError::LastBase(_), Edit::RemoveBase { block, base, .. }) => Edit::RemoveBase {
            block,
            base,
            last: LastBase::CommentOut,
        },
        (EditError::LastBase(_), Edit::MoveBase { from, to, base, .. }) => Edit::MoveBase {
            from,
            to,
            base,
            last: LastBase::CommentOut,
        },
        _ => return prompt,
    };
    prompt
        .answer("Switch rule off", Message::edit(game, off))
        .answer("Keep it", Message::ask(game, FilterAction::Dismiss))
}

/// How the shown rule relates to the item, unless it simply decides
pub(super) fn fit(game: Game, rule: &RuleView) -> Option<Prompt> {
    let prompt = |text| Prompt {
        text,
        class: TextClass::Dim,
        answers: Vec::new(),
    };
    match &rule.fit {
        Fit::Decides => None,
        Fit::Undecided(keywords) => {
            let keywords: Vec<_> = keywords.iter().map(|word| wording::words(word)).collect();
            Some(prompt(format!(
                "May not match: the copied item does not show {}",
                keywords.join(", ")
            )))
        }
        Fit::Misses => {
            let show = Message::ask(game, FilterAction::ShowItemRule);
            Some(
                prompt("This rule does not decide about the item".to_owned())
                    .answer("Show the one that does", show),
            )
        }
    }
}
