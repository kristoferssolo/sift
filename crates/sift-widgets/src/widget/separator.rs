//! The ornamental separator between tooltip sections
use crate::{
    Element,
    geometry::SeparatorSpec,
    gpu,
    ornament::Shape,
    theme::{SiftTheme, color},
};
use iced::{
    Color, Length, Rectangle, Renderer, Size,
    advanced::{Layout, Widget, layout, mouse, renderer, widget::Tree},
};

/// A full-width separator, `space.lg` tall, with a centred ornament
#[derive(Clone, Copy, Debug)]
pub struct Separator {
    height: f32,
    tint: Option<Color>,
}

/// A separator tinted with the accent, as on panels
#[must_use]
pub const fn separator(theme: &SiftTheme) -> Separator {
    Separator {
        height: theme.tokens().space.lg.0,
        tint: None,
    }
}

impl Separator {
    /// Tints the rule towards a rarity colour, as on item cards
    #[must_use]
    pub const fn tint(self, tint: Color) -> Self {
        Self {
            tint: Some(tint),
            ..self
        }
    }
}

/// The mock's `--sep`: 35% of the tint mixed into the frame colour in sRGB
#[must_use]
pub fn rule_color(tint: Color, frame: Color) -> Color {
    let mix = |a: f32, b: f32| a.mul_add(0.35, b * 0.65);
    Color::from_rgba(
        mix(tint.r, frame.r),
        mix(tint.g, frame.g),
        mix(tint.b, frame.b),
        mix(tint.a, frame.a),
    )
}

impl<Message> Widget<Message, SiftTheme, Renderer> for Separator {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, self.height, Size::ZERO))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        theme: &SiftTheme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let t = theme.tokens();
        let tint = self.tint.unwrap_or_else(|| color(t.color.accent));
        let shape = Shape::Separator {
            spec: SeparatorSpec::new(theme.game()),
            color: rule_color(tint, color(t.color.frame)),
        };
        gpu::draw(renderer, shape, shape.draw_bounds(layout.bounds()));
    }
}

impl<'a, Message: 'a> From<Separator> for Element<'a, Message> {
    fn from(separator: Separator) -> Self {
        Self::new(separator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_colour_mixes_35_percent_of_the_tint() {
        let mixed = rule_color(Color::WHITE, Color::BLACK);
        assert!((mixed.r - 0.35).abs() < 1e-6);
        assert!((mixed.a - 1.0).abs() < 1e-6);
    }
}
