//! Text with tracking, small caps and a shadow, shaped through cosmic-text
//!
//! iced 0.14 text has no letter spacing or OpenType features. This widget
//! shapes its own cosmic-text buffer with both, keeps it in the widget tree,
//! and draws it through iced's raw text path, once for the shadow and once for
//! the text.
use crate::{
    Element,
    fonts::FontRole,
    theme::{SiftTheme, TextClass},
};
use iced::{
    Color, Font, Length, Point, Rectangle, Renderer, Size, Vector,
    advanced::{
        Layout, Widget,
        graphics::text::{
            Raw, Renderer as _,
            cosmic_text::{Buffer, FeatureTag, FontFeatures, Metrics, Shaping},
            font_system, to_attributes,
        },
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    alignment::Horizontal,
    widget::text::Catalog as _,
};
use sift_theme::Em;
use std::sync::Arc;

/// A text shadow: an offset copy drawn behind the text
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextShadow {
    pub offset: Vector,
    pub color: Color,
}

/// Everything that changes the shaped buffer
#[derive(Clone, Debug, PartialEq)]
struct Key {
    content: String,
    font: Font,
    size: f32,
    line_height: f32,
    /// Letter spacing in em
    tracking: f32,
    small_caps: bool,
}

/// A label under construction
#[derive(Clone, Debug)]
pub struct Label {
    key: Key,
    class: TextClass,
    shadow: Option<TextShadow>,
    width: Length,
    align: Horizontal,
    wraps: bool,
}

impl Label {
    /// A label in `role`'s font at `size` logical pixels, untracked
    pub fn new(theme: &SiftTheme, role: FontRole, size: f32, content: impl Into<String>) -> Self {
        Self {
            key: Key {
                content: content.into(),
                font: role.font(theme.tokens()),
                size,
                line_height: theme.tokens().typography.line_tight,
                tracking: 0.0,
                small_caps: false,
            },
            class: TextClass::Inherit,
            shadow: None,
            width: Length::Shrink,
            align: Horizontal::Left,
            wraps: false,
        }
    }

    /// An item name: display face, size and tracking
    pub fn display(theme: &SiftTheme, content: impl Into<String>) -> Self {
        let ty = &theme.tokens().typography;
        Self::new(theme, FontRole::Display, ty.display_size.0, content)
            .tracking(ty.display_tracking)
    }

    /// A panel title in the heading face
    pub fn title(theme: &SiftTheme, content: impl Into<String>) -> Self {
        let ty = &theme.tokens().typography;
        Self::new(theme, FontRole::Heading, ty.title_size.0, content)
            .tracking(ty.display_tracking)
            .class(TextClass::Body)
    }

    /// A dim, letter-spaced label in OpenType small caps
    pub fn small_caps(theme: &SiftTheme, content: impl Into<String>) -> Self {
        let ty = &theme.tokens().typography;
        Self::new(theme, FontRole::SmallCaps, ty.label_size.0, content)
            .tracking(ty.label_tracking)
            .small_caps_feature(true)
            .class(TextClass::Dim)
    }

    #[must_use]
    pub const fn tracking(mut self, tracking: Em) -> Self {
        self.key.tracking = tracking.0;
        self
    }

    /// Turns on the `smcp` feature, which Source Sans 3 provides, as CSS
    /// `font-variant-caps: small-caps` does
    #[must_use]
    pub const fn small_caps_feature(mut self, enabled: bool) -> Self {
        self.key.small_caps = enabled;
        self
    }

    #[must_use]
    pub const fn line_height(mut self, line_height: f32) -> Self {
        self.key.line_height = line_height;
        self
    }

    #[must_use]
    pub const fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }

    #[must_use]
    pub const fn shadow(mut self, shadow: TextShadow) -> Self {
        self.shadow = Some(shadow);
        self
    }

    #[must_use]
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Breaks text wider than the available width into lines instead of
    /// clipping it
    #[must_use]
    pub const fn wrapping(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// Horizontal placement of the text when the label is wider than it
    #[must_use]
    pub const fn align(mut self, align: Horizontal) -> Self {
        self.align = align;
        self
    }
}

/// The shaped buffer and its measured size
struct State {
    key: Option<Key>,
    /// The width the lines break at; `None` keeps the text on one line
    wrap: Option<f32>,
    buffer: Arc<Buffer>,
    size: Size,
}

impl State {
    fn empty() -> Self {
        Self {
            key: None,
            wrap: None,
            buffer: Arc::new(Buffer::new_empty(Metrics::new(1.0, 1.0))),
            size: Size::ZERO,
        }
    }

    /// Shapes `key`, breaking lines at `wrap`, unless the buffer already
    /// holds it
    fn shape(&mut self, key: &Key, wrap: Option<f32>) {
        if self.key.as_ref() == Some(key) && self.wrap == wrap {
            return;
        }
        let Ok(mut system) = font_system().write() else {
            return;
        };
        let raw = system.raw();
        let line_height = key.size * key.line_height;
        let mut buffer = Buffer::new(raw, Metrics::new(key.size, line_height));
        buffer.set_size(raw, wrap, None);
        let mut features = FontFeatures::new();
        if key.small_caps {
            features.enable(FeatureTag::SMALL_CAPS);
        }
        let attrs = to_attributes(key.font)
            .letter_spacing(key.tracking)
            .font_features(features);
        buffer.set_text(raw, &key.content, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(raw, false);
        let (width, height) = buffer
            .layout_runs()
            .fold((0.0_f32, 0.0_f32), |(w, h), run| {
                (w.max(run.line_w), h.max(run.line_top + run.line_height))
            });
        // cosmic-text, like CSS, tracks after the last letter too; dropping
        // that keeps centred labels centred
        let trailing = if key.content.is_empty() {
            0.0
        } else {
            key.tracking * key.size
        };
        self.size = Size::new((width - trailing).max(0.0), height.max(line_height));
        self.buffer = Arc::new(buffer);
        self.key = Some(key.clone());
        self.wrap = wrap;
    }
}

/// How far glyphs may paint past their advance, in ems, such as an italic
/// overhang at either end of a label
const OVERHANG: f32 = 0.25;

/// Where a label may paint: its own columns plus `overhang` on each side, so
/// text shaped wider than its layout width never spills far onto neighbours,
/// widened by the shadow offset. Vertically only the viewport clips, so
/// ascenders and descenders that reach past the line box survive
fn clip(
    bounds: Rectangle,
    viewport: Rectangle,
    overhang: f32,
    shadow: Option<TextShadow>,
) -> Option<Rectangle> {
    let dx = shadow.map_or(0.0, |shadow| shadow.offset.x);
    let left = bounds.x - overhang + dx.min(0.0);
    let right = bounds.x + bounds.width + overhang + dx.max(0.0);
    let columns = Rectangle::new(
        Point::new(left, viewport.y),
        Size::new(right - left, viewport.height),
    );
    columns.intersection(&viewport)
}

impl<Message> Widget<Message, SiftTheme, Renderer> for Label {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::empty())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let available = limits.max().width;
        let wrap = (self.wraps && available.is_finite()).then_some(available);
        state.shape(&self.key, wrap);
        layout::Node::new(limits.resolve(self.width, Length::Shrink, state.size))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &SiftTheme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let slack = (bounds.width - state.size.width).max(0.0);
        let x = match self.align {
            Horizontal::Left => bounds.x,
            Horizontal::Center => bounds.x + slack / 2.0,
            Horizontal::Right => bounds.x + slack,
        };
        let Some(clip_bounds) = clip(bounds, *viewport, OVERHANG * self.key.size, self.shadow)
        else {
            return;
        };
        let color = theme.style(&self.class).color.unwrap_or(style.text_color);
        let draw = |renderer: &mut Renderer, position: Point, color: Color| {
            renderer.fill_raw(Raw {
                buffer: Arc::downgrade(&state.buffer),
                position,
                color,
                clip_bounds,
            });
        };
        let position = Point::new(x, bounds.y);
        if let Some(shadow) = self.shadow {
            let offset = Point::new(x + shadow.offset.x, bounds.y + shadow.offset.y);
            draw(renderer, offset, shadow.color);
        }
        draw(renderer, position, color);
    }
}

impl<'a, Message: 'a> From<Label> for Element<'a, Message> {
    fn from(label: Label) -> Self {
        Self::new(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sift_game::Game;

    fn shaped(label: &Label) -> State {
        crate::fonts::load();
        let mut state = State::empty();
        state.shape(&label.key, None);
        state
    }

    #[test]
    fn tracking_widens_the_label_by_its_spacing() {
        let theme = SiftTheme::new(Game::Poe1);
        let text = "Requires";
        let plain = shaped(&Label::new(&theme, FontRole::SmallCaps, 12.0, text));
        let tracked =
            shaped(&Label::new(&theme, FontRole::SmallCaps, 12.0, text).tracking(Em(0.12)));
        // Seven gaps between eight letters, 0.12 em each at 12 px
        let expected = 7.0 * 0.12 * 12.0;
        assert!((tracked.size.width - plain.size.width - expected).abs() < 0.01);
    }

    #[test]
    fn text_is_clipped_to_the_label_width_and_its_shadow() {
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(400.0, 300.0));
        let bounds = Rectangle::new(Point::new(40.0, 20.0), Size::new(120.0, 18.0));
        let right = |clip: Option<Rectangle>| clip.map(|clip| (clip.x, clip.x + clip.width));
        assert_eq!(
            right(clip(bounds, viewport, 0.0, None)),
            Some((40.0, 160.0))
        );
        assert_eq!(
            right(clip(bounds, viewport, 4.0, None)),
            Some((36.0, 164.0))
        );
        let shadow = TextShadow {
            offset: Vector::new(2.0, 1.0),
            color: Color::BLACK,
        };
        assert_eq!(
            right(clip(bounds, viewport, 0.0, Some(shadow))),
            Some((40.0, 162.0))
        );
        let outside = Rectangle::new(Point::new(500.0, 20.0), bounds.size());
        assert_eq!(clip(outside, viewport, 0.0, None), None);
    }

    #[test]
    fn shaping_is_skipped_when_nothing_changed() {
        let theme = SiftTheme::new(Game::Poe2);
        let label = Label::display(&theme, "Gale Tread");
        let mut state = shaped(&label);
        let buffer = Arc::clone(&state.buffer);
        state.shape(&label.key, None);
        assert!(Arc::ptr_eq(&buffer, &state.buffer));
    }

    #[test]
    fn wrapped_text_keeps_every_word_within_the_width() {
        let theme = SiftTheme::new(Game::Poe1);
        let text = "Rate limited, retry in 60 s";
        let label = Label::new(&theme, FontRole::Body, 14.0, text);
        let mut state = shaped(&label);
        let line = state.size;
        let width = line.width * 0.6;
        state.shape(&label.key, Some(width));
        assert!(state.size.width <= width);
        assert!(line.height.mul_add(-2.0, state.size.height).abs() < 0.01);
        state.shape(&label.key, Some(line.width * 2.0));
        assert_eq!(state.size, line, "text that fits keeps its size");
    }

    #[test]
    fn small_caps_feature_changes_the_glyphs() {
        let theme = SiftTheme::new(Game::Poe1);
        let glyphs = |label: &Label| {
            let state = shaped(label);
            state
                .buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.glyph_id))
                .collect::<Vec<_>>()
        };
        let body = Label::new(&theme, FontRole::Body, 14.0, "corrupted");
        assert_ne!(
            glyphs(&body),
            glyphs(&body.clone().small_caps_feature(true))
        );
    }
}
