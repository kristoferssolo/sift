//! The textured panel: translucent stone, sheen, elevation and gilt frame
use crate::{
    Element,
    geometry::{FrameSpec, Inks},
    gpu,
    ornament::Shape,
    theme::{SiftTheme, color, shadow},
    widget::decorated::{Decorated, Decoration},
};
use iced::{
    Background, Color, Gradient, Length, Padding, Radians, Rectangle, Renderer,
    advanced::{Renderer as _, renderer},
    gradient::Linear,
    widget::{Container, container},
};

/// The surface and frame of a panel
#[derive(Clone, Copy, Debug)]
pub struct PanelFrame;

impl PanelFrame {
    /// The sheen: the peak at the top fades out, then the bottom darkens
    fn sheen(theme: &SiftTheme) -> Gradient {
        let s = &theme.tokens().surface;
        Gradient::Linear(
            Linear::new(Radians::PI)
                .add_stop(0.0, color(s.sheen_peak))
                .add_stop(s.sheen_stop.0 / 100.0, Color::TRANSPARENT)
                .add_stop(s.shade_stop.0 / 100.0, Color::TRANSPARENT)
                .add_stop(1.0, color(s.shade)),
        )
    }
}

impl Decoration for PanelFrame {
    fn draw(&self, renderer: &mut Renderer, theme: &SiftTheme, bounds: Rectangle) {
        let t = theme.tokens();
        let surface = color(t.color.surface).scale_alpha(t.surface.alpha);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                shadow: shadow(t.elevation.overlay),
                ..renderer::Quad::default()
            },
            surface,
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            },
            Background::Gradient(Self::sheen(theme)),
        );
        let inks = Inks {
            highlight: color(t.color.frame_highlight),
            base: color(t.color.frame),
        };
        let shape = Shape::Frame {
            spec: FrameSpec::new(theme.game()),
            inks,
        };
        gpu::draw(renderer, shape, shape.draw_bounds(bounds));
    }
}

/// The padding of a panel, as the mock's `.panel`: clear of the frame strip
#[must_use]
pub fn padding(theme: &SiftTheme) -> Padding {
    let t = theme.tokens();
    Padding::from([
        t.frame.inset.0 + t.space.lg.0,
        t.frame.inset.0 + t.density.pad_x.0,
    ])
}

/// A textured panel around `content`, padded like the mock's `.panel`
pub fn panel<'a, Message: 'a>(
    theme: &SiftTheme,
    content: impl Into<Element<'a, Message>>,
) -> Panel<'a, Message> {
    Panel {
        content: container(content).padding(padding(theme)),
    }
}

/// A textured panel under construction
pub struct Panel<'a, Message> {
    content: Container<'a, Message, SiftTheme, Renderer>,
}

impl<'a, Message: 'a> Panel<'a, Message> {
    #[must_use]
    pub fn padding(self, padding: impl Into<Padding>) -> Self {
        Self {
            content: self.content.padding(padding),
        }
    }

    #[must_use]
    pub fn width(self, width: impl Into<Length>) -> Self {
        Self {
            content: self.content.width(width),
        }
    }

    #[must_use]
    pub fn height(self, height: impl Into<Length>) -> Self {
        Self {
            content: self.content.height(height),
        }
    }
}

impl<'a, Message: 'a> From<Panel<'a, Message>> for Element<'a, Message> {
    fn from(panel: Panel<'a, Message>) -> Self {
        Decorated::new(panel.content, PanelFrame).into()
    }
}
