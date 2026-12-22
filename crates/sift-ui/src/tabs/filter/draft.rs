//! The value under a dragged slider, drawn before the core has applied it

use std::mem::{Discriminant, discriminant};

use sift_core::filter_editor::{FilterAction, FilterRequest, FilterState, Focus, Notice, RuleView};
use sift_filter::{BlockId, Edit, LabelStyle, Setting};
use sift_game::Game;

/// The newest slider value and the drag it is part of
#[derive(Debug, Default)]
pub(super) struct Draft {
    value: Option<Value>,
    /// Numbers the drags; the edits of one are one undo step
    drag: u32,
    /// What the running drag changes
    dragged: Option<Dragged>,
}

#[derive(Debug)]
struct Value {
    game: Game,
    rule: BlockId,
    setting: Setting,
}

impl Value {
    fn request(&self, drag: u32) -> FilterRequest {
        let edit = Edit::Set {
            block: self.rule,
            setting: self.setting.clone(),
        };
        let drag = Some(drag);
        FilterRequest {
            game: self.game,
            action: FilterAction::Edit { edit, drag },
        }
    }
}

type Dragged = (Game, BlockId, Discriminant<Setting>);

impl Draft {
    /// Move a slider; returns what to ask of the core
    ///
    /// Keys and the wheel move a slider without a release at the end, so a
    /// drag also ends where another property starts to change.
    pub(super) fn slide(&mut self, game: Game, rule: BlockId, setting: Setting) -> FilterRequest {
        let dragged = Some((game, rule, discriminant(&setting)));
        if self.dragged != dragged {
            self.settle();
            self.dragged = dragged;
        }
        let value = Value {
            game,
            rule,
            setting,
        };
        let request = value.request(self.drag);
        self.value = Some(value);
        request
    }

    /// End the drag at a release
    ///
    /// A value the core has not confirmed is asked for again: a burst of
    /// values can fill the command queue, which then drops the newest.
    pub(super) fn release(&mut self) -> Option<FilterRequest> {
        let request = self.value.as_ref().map(|value| value.request(self.drag));
        self.settle();
        request
    }

    /// End the drag, so that the next value is an edit of its own
    pub(super) const fn settle(&mut self) {
        if self.dragged.take().is_some() {
            self.drag = self.drag.wrapping_add(1);
        }
    }

    pub(super) fn clear(&mut self) {
        self.value = None;
    }

    /// Forget the value once `filters` has it, or never will
    pub(super) fn catch_up(&mut self, filters: &FilterState) {
        let waits = self.value.as_ref().is_some_and(|value| {
            let Some(view) = filters.get(value.game) else {
                return false;
            };
            let refused = matches!(view.notice, Some(Notice::Refused { .. }));
            match &view.focus {
                Focus::Rule(rule) if rule.id == value.rule && !refused => {
                    let mut drafted = rule.style.clone();
                    set(&mut drafted, &value.setting);
                    drafted != rule.style
                }
                _ => false,
            }
        });
        if !waits {
            self.clear();
        }
    }

    /// The label of `rule` with the value over it
    pub(super) fn over(&self, game: Game, rule: &RuleView) -> LabelStyle {
        let mut style = rule.style.clone();
        if let Some(value) = &self.value
            && value.game == game
            && value.rule == rule.id
        {
            set(&mut style, &value.setting);
        }
        style
    }
}

/// Only what a slider sets; the effects come from pick lists
const fn set(style: &mut LabelStyle, setting: &Setting) {
    match setting {
        Setting::TextColor(color) => style.text = Some(*color),
        Setting::BorderColor(color) => style.border = Some(*color),
        Setting::BackgroundColor(color) => style.background = Some(*color),
        Setting::FontSize(size) => style.font_size = Some(*size),
        Setting::MinimapIcon(_) | Setting::Beam(_) | Setting::Sound(_) => {}
    }
}
