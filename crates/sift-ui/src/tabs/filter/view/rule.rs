//! What the rule matches and whether it shows the item

use iced::{
    Alignment, Length,
    widget::{button, column, container, rich_text, row, span},
};
use sift_core::filter_editor::{BaseChoice, RuleView};
use sift_filter::{Edit, LastBase, Visibility};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, TextClass, Tone},
    widget::Label,
};

use crate::tabs::{
    filter::{
        Message,
        look::Look,
        view::{Show, label::loot_label},
        wording,
    },
    parts::picker,
};

/// Width of the conditions' names, as in the mock
const NAME_WIDTH: f32 = 110.0;

/// The tier the item's base type is in and the ones it can move to, or why
/// it cannot
pub(super) fn tier<'a>(show: Show<'_>, rule: &RuleView, look: &Look) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let line = |text: &str| -> Element<'a, Message> {
        show.text(TextClass::Dim, text)
            .wrapping()
            .width(Length::Fill)
            .into()
    };
    let content = match (&rule.tiers, &rule.listed) {
        (Err(error), _) => line(wording::no_tiers(error)),
        (Ok(_), None) => line("This rule does not list the item's base type"),
        (Ok(tiers), Some(base)) => {
            let (game, from, base) = (show.game, rule.id, base.clone());
            let small = Look {
                size: look.size.min(TIER_LABEL_SIZE),
                ..*look
            };
            let list = picker(&show.theme, wording::tiers(tiers), Some(&from), move |to| {
                let base = base.clone();
                let last = LastBase::Refuse;
                let edit = Edit::MoveBase {
                    from,
                    to,
                    base,
                    last,
                };
                Message::choose(game, to == from, edit)
            });
            let title = (!show.metrics.compact).then(|| show.text(TextClass::Dim, "Tier"));
            row![
                title,
                container(loot_label(show, &small)).center_x(Length::Fill),
                list,
            ]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .into()
        }
    };
    container(content)
        .padding([t.space.md.0, t.space.lg.0])
        .width(Length::Fill)
        .class(ContainerClass::Well)
        .into()
}

/// The largest text of the label beside the tiers
const TIER_LABEL_SIZE: u8 = 17;

/// Show, Hide and, in a Ruthless filter, Minimal side by side
pub(super) fn modes<'a>(show: Show<'_>, rule: &RuleView) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let modes = rule.choices.iter().map(|&to| {
        let on = rule.visibility == to;
        let (icon, tone) = match to {
            Visibility::Show => (icons::shown(), Tone::Positive),
            Visibility::Minimal => (icons::shown(), Tone::Accent),
            Visibility::Hide => (icons::hidden(), Tone::Negative),
        };
        let tint = if on {
            TextClass::OnAccent
        } else {
            TextClass::Dim
        };
        let size = t.typography.label_size.0;
        let content = row![
            icons::icon(icon, t.icon.md, tint),
            Label::new(&show.theme, FontRole::Value, size, to.name()),
        ]
        .spacing(t.space.sm.0)
        .align_y(Alignment::Center);
        let edit = Edit::Visibility { block: rule.id, to };
        button(container(content).center(Length::Fill))
            .padding(0)
            .width(Length::Fill)
            .height(t.control.action_height.0)
            .class(ButtonClass::Segment {
                on: on.then_some(tone),
            })
            .on_press(Message::choose(show.game, on, edit))
            .into()
    });
    container(row(modes).spacing(t.space.xs.0))
        .padding(t.space.xs.0)
        .class(ContainerClass::Well)
        .into()
}

/// The rule's conditions, with its base types as chips that switch
pub(super) fn conditions<'a>(show: Show<'_>, rule: &RuleView) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let lines = rule.conditions.iter().map(|condition| {
        let name = show
            .text(TextClass::Dim, wording::words(&condition.keyword))
            .wrapping()
            .width(NAME_WIDTH);
        let value = show
            .text(TextClass::Body, wording::condition(condition))
            .wrapping()
            .width(Length::Fill);
        row![name, value].spacing(t.space.sm.0).into()
    });
    let nothing = (rule.conditions.is_empty() && rule.bases.is_empty())
        .then(|| show.text(TextClass::Dim, "Matches every item"));
    let bases = (!rule.bases.is_empty()).then(|| {
        let chips = rule.bases.iter().map(|base| base_chip(show, rule, base));
        column![
            show.text(TextClass::Dim, "Base types"),
            row(chips).spacing(t.space.sm.0).wrap(),
        ]
        .spacing(t.space.md.0)
    });
    let content = column![show.heading("Conditions")]
        .extend(lines)
        .push(nothing)
        .push(bases)
        .spacing(t.space.md.0);
    container(content)
        .padding(t.space.lg.0)
        .width(Length::Fill)
        .class(ContainerClass::Card)
        .into()
}

/// A base type the rule lists, or listed until the user took it out
fn base_chip<'a>(show: Show<'_>, rule: &RuleView, base: &BaseChoice) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let (block, name) = (rule.id, base.name.clone());
    let edit = if base.on {
        Edit::RemoveBase {
            block,
            base: name,
            last: LastBase::Refuse,
        }
    } else {
        Edit::AddBase { block, base: name }
    };
    // iced's own text, as the labels have no strikethrough
    let name = span::<(), _>(base.name.clone()).strikethrough(!base.on);
    let name = rich_text([name])
        .font(FontRole::Body.font(t))
        .size(t.typography.label_size.0)
        .line_height(t.typography.line_tight);
    button(name)
        .padding([t.space.sm.0, t.space.md.0])
        .class(ButtonClass::Tag {
            on: base.on,
            own: base.own,
        })
        .on_press(Message::edit(show.game, edit))
        .into()
}
