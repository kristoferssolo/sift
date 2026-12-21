//! The overlay and panel surfaces and their views
//!
//! A development scaffold for the shell seam until the overlay UI (U1)
//! replaces it: a small interactive chip on the overlay toggles a panel
//! surface that fades in and out.
use iced::{
    Animation, Border, Center, Element, Fill, Shadow,
    time::Instant,
    widget::{button, column, container, row, space, text},
};
use sift_core::AppSnapshot;
use sift_platform_api::{
    InputMode, KeyboardMode, LogicalRect, SurfaceId, SurfacePlacement, SurfaceRole, SurfaceSpec,
};
use sift_theme::Tokens;
use sift_widgets::{Marker, theme::color};

use crate::regions::{interactive, surface};

/// The overlay covering the game
pub const OVERLAY: SurfaceId = SurfaceId(0);
/// The panel surface
pub const PANEL: SurfaceId = SurfaceId(1);

const PANEL_RECT: LogicalRect = LogicalRect {
    x: 32,
    y: 96,
    width: 320,
    height: 200,
};

/// What the user did in a view
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    TogglePanel,
    ClosePanel,
}

/// View state shared by every surface
#[derive(Debug)]
pub struct Ui {
    panel: Animation<bool>,
}

impl Ui {
    #[must_use]
    pub fn new(snapshot: AppSnapshot) -> Self {
        let motion = sift_theme::tokens(snapshot.game).motion;
        Self {
            panel: Animation::new(false).duration(motion.base),
        }
    }

    pub fn update(&mut self, message: Message, now: Instant) {
        let open = match message {
            Message::TogglePanel => !self.panel.value(),
            Message::ClosePanel => false,
        };
        self.panel.go_mut(open, now);
    }

    /// Whether a transition is running, so the shell needs frames
    #[must_use]
    pub fn is_animating(&self, now: Instant) -> bool {
        self.panel.is_animating(now)
    }

    /// The surfaces the UI wants at `now`
    ///
    /// The panel stays visible until its closing fade ends.
    #[must_use]
    pub fn surfaces(&self, now: Instant) -> [SurfaceSpec; 2] {
        let overlay = SurfaceSpec {
            id: OVERLAY,
            role: SurfaceRole::Overlay,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Regions,
            keyboard: KeyboardMode::None,
            visible: true,
        };
        let panel = SurfaceSpec {
            id: PANEL,
            role: SurfaceRole::Panel,
            placement: SurfacePlacement::GameRelative(PANEL_RECT),
            input: InputMode::Interactive,
            keyboard: KeyboardMode::OnDemand,
            visible: self.panel.value() || self.panel.is_animating(now),
        };
        [overlay, panel]
    }

    /// The view of one surface
    #[must_use]
    pub fn view(
        &self,
        snapshot: AppSnapshot,
        id: SurfaceId,
        now: Instant,
    ) -> Element<'static, Message> {
        let tokens = sift_theme::tokens(snapshot.game);
        let content = match id {
            OVERLAY => overlay_view(snapshot, tokens),
            PANEL => panel_view(snapshot, tokens, self.panel.interpolate(0.0, 1.0, now)),
            _ => space().into(),
        };
        surface(id, content)
    }
}

fn overlay_view(snapshot: AppSnapshot, tokens: &'static Tokens) -> Element<'static, Message> {
    let accent = color(tokens.color.accent);
    let chip = container(
        row![
            Element::new(Marker(accent)),
            text(snapshot.game.to_string()).color(accent),
            button(text("Panel")).on_press(Message::TogglePanel),
        ]
        .spacing(tokens.space.md.0)
        .align_y(Center),
    )
    .padding(tokens.space.sm.0)
    .style(move |_| container::background(color(tokens.color.surface_raised)));
    container(interactive(chip))
        .padding(tokens.space.lg.0)
        .width(Fill)
        .height(Fill)
        .into()
}

fn panel_view(
    snapshot: AppSnapshot,
    tokens: &'static Tokens,
    opacity: f32,
) -> Element<'static, Message> {
    let fade = |token| color(token).scale_alpha(opacity);
    let close = button(text("Close"))
        .on_press(Message::ClosePanel)
        .style(move |theme, status| faded_button(&button::primary(theme, status), opacity));
    let body = column![
        text("Panel").color(fade(tokens.color.text)),
        text(snapshot.game.to_string()).color(fade(tokens.color.text_dim)),
        close,
    ]
    .spacing(tokens.space.sm.0);
    let background = fade(tokens.color.surface);
    container(interactive(body))
        .padding(tokens.space.lg.0)
        .width(Fill)
        .height(Fill)
        .style(move |_| container::background(background))
        .into()
}

/// `style` with every color scaled by `opacity`, so a button fades with its
/// panel
fn faded_button(style: &button::Style, opacity: f32) -> button::Style {
    button::Style {
        background: style
            .background
            .map(|background| background.scale_alpha(opacity)),
        text_color: style.text_color.scale_alpha(opacity),
        border: Border {
            color: style.border.color.scale_alpha(opacity),
            ..style.border
        },
        shadow: Shadow {
            color: style.shadow.color.scale_alpha(opacity),
            ..style.shadow
        },
        ..*style
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sift_game::Game;

    use super::*;

    fn ui() -> Ui {
        Ui::new(AppSnapshot { game: Game::Poe1 })
    }

    fn panel_visible(ui: &Ui, now: Instant) -> bool {
        ui.surfaces(now)
            .iter()
            .find(|spec| spec.id == PANEL)
            .is_some_and(|spec| spec.visible)
    }

    #[test]
    fn the_overlay_takes_clicks_only_in_regions() {
        let now = Instant::now();
        let overlay = ui().surfaces(now)[0];
        assert_eq!(overlay.id, OVERLAY);
        assert_eq!(overlay.input, InputMode::Regions);
        assert!(overlay.visible);
    }

    #[test]
    fn the_panel_starts_hidden_and_shows_on_toggle() {
        let mut ui = ui();
        let now = Instant::now();
        assert!(!panel_visible(&ui, now));

        ui.update(Message::TogglePanel, now);
        assert!(panel_visible(&ui, now));
        assert!(ui.is_animating(now));
    }

    #[test]
    fn a_closing_panel_stays_visible_until_its_fade_ends() {
        let mut ui = ui();
        let start = Instant::now();
        ui.update(Message::TogglePanel, start);
        let open = start + Duration::from_secs(1);
        assert!(!ui.is_animating(open));

        ui.update(Message::ClosePanel, open);
        assert!(panel_visible(&ui, open));
        assert!(ui.is_animating(open));

        let closed = open + Duration::from_secs(1);
        assert!(!ui.is_animating(closed));
        assert!(!panel_visible(&ui, closed));
    }

    #[test]
    fn a_faded_button_scales_every_color() {
        let style = button::primary(&iced::Theme::Dark, button::Status::Active);
        let faded = faded_button(&style, 0.5);
        assert_eq!(faded.text_color, style.text_color.scale_alpha(0.5));
        assert_eq!(faded.border.color, style.border.color.scale_alpha(0.5));
        assert_eq!(faded.shadow.color, style.shadow.color.scale_alpha(0.5));
        assert_eq!(
            faded.background,
            style
                .background
                .map(|background| background.scale_alpha(0.5))
        );
    }

    #[test]
    fn closing_a_closed_panel_changes_nothing() {
        let mut ui = ui();
        let now = Instant::now();
        ui.update(Message::ClosePanel, now);
        assert!(!ui.is_animating(now));
        assert!(!panel_visible(&ui, now));
    }
}
