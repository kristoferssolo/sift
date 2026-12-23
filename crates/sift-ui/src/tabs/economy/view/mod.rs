//! The economy tab's widgets, laid out as in its mock

mod changes;

use iced::{
    Alignment, Length, Padding,
    widget::{button, column, container, responsive, row},
};
use sift_core::{
    audit::{Audit, Category, Status},
    filter_editor::FilterView,
};
use sift_theme::Tokens;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Fill, FocusWalk, Focusable, Label, hairline},
};

use crate::tabs::{
    Context,
    economy::{
        Board, Event,
        view::changes::changes,
        wording::{self, Units},
    },
    filter,
    parts::{Choice, action, control, message, neighbours, picker, scroll, text_button},
    price::clock,
};

/// Smallest height of the list and the buttons below it, before the whole
/// tab scrolls: three rows and the buttons
const MIN_REST: f32 = 230.0;
/// Up to this width the price goes below the name, as in the mock
const NARROW: f32 = 410.0;

const LOADING: &str = "Comparing prices with filter tiers…";

/// Lengths that shrink in a narrow window, as in the mock
#[derive(Clone, Copy, Debug)]
struct Metrics {
    compact: bool,
    pad_x: f32,
    /// Between the columns
    gap: f32,
    /// Side padding of a row, which clears the scrollbar on the right
    row_pad: [f32; 2],
    /// Width of the price column; `None` below the name
    price: Option<f32>,
    current: f32,
    suggested: f32,
}

impl Metrics {
    fn new(t: &Tokens, width: f32) -> Self {
        let compact = width <= t.panel.compact_width.0;
        let (gap, pad_x) = if compact {
            (t.space.xs.0, t.space.md.0)
        } else {
            (t.space.md.0, t.density.pad_x.0)
        };
        let (price, current, suggested) = match compact {
            _ if width <= NARROW => (None, 54.0, 60.0),
            true => (Some(84.0), 50.0, 60.0),
            false => (Some(94.0), 65.0, 76.0),
        };
        Self {
            compact,
            pad_x,
            gap,
            row_pad: [gap, t.space.md.0],
            price,
            current,
            suggested,
        }
    }

    /// The padding of a row with `pad_y` above and below
    fn row(self, pad_y: f32) -> Padding {
        let [left, right] = self.row_pad;
        Padding::from([pad_y, right]).left(left)
    }
}

/// What every part of the tab draws with
#[derive(Clone, Copy)]
struct Show<'a> {
    theme: &'a SiftTheme,
    metrics: Metrics,
    board: &'a Board,
    now: u64,
}

impl Show<'_> {
    fn units(&self) -> Units {
        Units::new(self.theme.game(), &self.board.audit)
    }

    fn text(&self, class: TextClass, text: impl Into<String>) -> Label {
        let size = self.theme.tokens().typography.label_size.0;
        Label::new(self.theme, FontRole::Body, size, text).class(class)
    }

    fn value(&self, class: TextClass, text: impl Into<String>) -> Label {
        let size = self.theme.tokens().typography.label_size.0;
        Label::new(self.theme, FontRole::Value, size, text).class(class)
    }

    fn caption(&self, class: TextClass, text: impl Into<String>) -> Label {
        let size = self.theme.tokens().typography.caption_size.0;
        Label::new(self.theme, FontRole::Body, size, text).class(class)
    }
}

/// The audit of `board` for the filter in `file`
pub(super) fn tab<'a>(
    board: &'a Board,
    file: Option<&'a FilterView>,
    context: Context,
) -> Element<'a, Event> {
    let view = responsive(move |size| {
        let theme = context.theme;
        let show = Show {
            theme: &theme,
            metrics: Metrics::new(theme.tokens(), size.width),
            board,
            now: context.now,
        };
        let say = |text: &str, button| message(&theme, text, button);
        let retry = Some(("Try again", Event::Retry));
        let band = file.map(|file| band(show, file));
        let body: Element<'_, Event> = match (&board.audit.status, file) {
            (Status::Ready(list), Some(file)) => {
                let category = board.category();
                let top = column![band, title(show, list), legend(show, category)];
                let rest = column![changes(show, list, category), bottom(show, file, true)];
                Fill::new(top, rest, size.height, MIN_REST).into()
            }
            (_, None) => say("No filter is open", None),
            (Status::NoFilter, Some(file)) => {
                let problem = filter::problem(theme.game(), file);
                let line = problem.map_or_else(
                    || say(LOADING, None),
                    |problem| say(&problem, Some(("Try again", Event::Reload))),
                );
                column![band, line].into()
            }
            (Status::Loading, Some(file)) => {
                column![band, say(LOADING, None), bottom(show, file, false)].into()
            }
            (Status::Failed, Some(file)) => {
                let edits = bottom(show, file, false);
                let text = match edits {
                    Some(_) => "Couldn’t load prices.",
                    None => "Couldn’t load prices. Your filter is unchanged.",
                };
                column![band, say(text, retry), edits].into()
            }
            (Status::LeagueEnded, Some(file)) => {
                let text = "This league has ended. Choose another one in Settings.";
                column![band, say(text, None), bottom(show, file, false)].into()
            }
            (Status::Stale(at), Some(file)) => {
                let text = format!(
                    "The newest prices are too old to compare ({}).",
                    clock::age(*at, context.now)
                );
                column![band, say(&text, retry), bottom(show, file, false)].into()
            }
        };
        scroll(&theme, body).into()
    });
    FocusWalk::new(view).into()
}

/// The filter file, and how old the prices are
fn band<'a>(show: Show<'_>, file: &FilterView) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let prices = show.board.list().map(|list| {
        let age = clock::age(list.fetched_at, show.now);
        let label = format!("{} · {age}", list.credit.text);
        let link = button(show.caption(TextClass::Inherit, label).wrapping())
            .padding(0)
            .class(ButtonClass::Ghost);
        control(link, Some(Event::ShowSource))
    });
    let name = show.text(TextClass::Dim, file.file.as_str()).wrapping();
    let band = row![
        icons::icon(icons::file(), t.icon.md, TextClass::Dim),
        name.width(Length::Fill),
        prices,
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center);
    container(band)
        .padding([t.space.md.0, show.metrics.pad_x])
        .class(ContainerClass::Sunken)
        .into()
}

/// The heading and the category to look at
fn title<'a>(show: Show<'_>, list: &Audit) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let size = t.typography.title_size.0;
    let title = Label::new(show.theme, FontRole::Value, size, "Economy audit");
    let kinds: Vec<String> = list.categories.iter().map(|of| of.kind.clone()).collect();
    let selected = show.board.kind.as_ref();
    let choices = list.categories.iter().map(|category| Choice {
        value: category.kind.clone(),
        label: wording::category(category),
    });
    let list = (!kinds.is_empty()).then(|| {
        let [previous, next] = selected.map_or([None, None], |selected| {
            neighbours(&kinds, selected).map(|kind| kind.map(Event::Category))
        });
        let list = picker(show.theme, choices.collect(), selected, Event::Category);
        Focusable::selector(list, previous, next)
    });
    row![title.width(Length::Fill), list]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
        .padding([t.space.md.0, show.metrics.pad_x])
        .into()
}

/// The prices each tier is for
fn legend<'a>(show: Show<'_>, category: Option<&Category>) -> Option<Element<'a, Event>> {
    let t = show.theme.tokens();
    let tiers = &category?.tiers;
    if tiers.is_empty() {
        return None;
    }
    let limits = wording::limits(tiers, show.units());
    let limits = limits
        .into_iter()
        .map(|limit| show.caption(TextClass::Dim, limit).into());
    let limits = row(limits).spacing(t.space.xl.0).wrap();
    let well = container(limits.vertical_spacing(t.space.xs.0))
        .padding([t.space.sm.0, t.space.md.0])
        .width(Length::Fill)
        .class(ContainerClass::Well);
    let sides = Padding::from([0.0, show.metrics.pad_x]);
    Some(
        container(well)
            .padding(sides.bottom(t.density.section_gap.0))
            .into(),
    )
}

/// How much is ticked, what happened to the filter, and what can be done
///
/// Without a `list` to apply, only what there is to say, undo or save.
fn bottom<'a>(show: Show<'_>, file: &FilterView, list: bool) -> Option<Element<'a, Event>> {
    let theme = show.theme;
    let t = theme.tokens();
    let board = show.board;
    let changes = board
        .category()
        .map_or(0, |category| category.changes.len());
    let on = board.ticked().count();
    let count =
        (changes > 0).then(|| show.text(TextClass::Body, format!("{on} of {changes} selected")));
    let notice = wording::notice(&board.audit, &file.file)
        .map(|notice| show.text(TextClass::Dim, notice).wrapping());
    let unsaved = file
        .modified
        .then(|| show.text(TextClass::Warning, "Unsaved changes"));
    let undo = board.audit.undo.as_ref().map(|_| Event::Undo);
    let problem = filter::problem(theme.game(), file);
    let saying = notice.is_some() || problem.is_some();
    if !(list || file.modified || undo.is_some() || saying) {
        return None;
    }
    let said = row![count, notice, unsaved]
        .spacing(t.space.xl.0)
        .wrap()
        .vertical_spacing(t.space.xs.0);
    let problem = problem.map(|problem| {
        let lead = text_button(theme, "Open filter editor", ButtonClass::Secondary);
        row![
            show.text(TextClass::Warning, problem)
                .wrapping()
                .width(Length::Fill),
            control(lead, Some(Event::ShowFilter)),
        ]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
    });
    let apply = list.then(|| {
        action(
            theme,
            icons::check(),
            wording::apply(on),
            ButtonClass::Primary,
            board.can_apply().then_some(Event::Apply),
            Length::Fill,
        )
    });
    let undo = (list || undo.is_some()).then(|| {
        action(
            theme,
            icons::undo(),
            "Undo",
            ButtonClass::Secondary,
            undo,
            Length::Shrink,
        )
    });
    let save = file.modified.then(|| {
        action(
            theme,
            icons::save(),
            if show.metrics.compact {
                "Save"
            } else {
                "Save filter"
            },
            ButtonClass::Secondary,
            Some(Event::Save),
            Length::Shrink,
        )
    });
    let actions = row![apply, undo, save].spacing(t.space.md.0);
    let content = column![said, problem, actions]
        .spacing(t.space.md.0)
        .padding([t.space.md.0, show.metrics.pad_x]);
    Some(column![hairline(theme), content].into())
}
