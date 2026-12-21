//! The glow primitive: a soft Gaussian halo around a rounded rectangle
//!
//! It reproduces the mock's `box-shadow` glows and the name's `text-shadow`
//! halo. CSS blurs a shadow with a Gaussian of standard deviation half the
//! blur radius; the shader evaluates that falloff analytically from a signed
//! distance, so a glow costs one quad.
mod pipeline;

use crate::{geometry::scaled, gpu::SlotCell};
use iced::{
    Color, Rectangle,
    advanced::graphics::{Viewport, color},
    mouse, wgpu,
    widget::{
        Shader,
        shader::{self, Primitive},
    },
};

pub use pipeline::Pipeline;

/// Bytes of one encoded glow instance: three `vec4<f32>` attributes
pub const INSTANCE_SIZE: u64 = 48;

/// A glow in logical pixels
///
/// The glowing shape is the widget bounds shrunk by `blur`, so the halo fades
/// out inside the widget
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub color: Color,
    /// CSS blur radius
    pub blur: f32,
    /// Corner radius of the glowing shape
    pub radius: f32,
}

impl Glow {
    /// A glow from a zero-offset token shadow, such as `glow.accent`
    #[must_use]
    pub fn from_shadow(shadow: sift_theme::Shadow) -> Self {
        Self {
            color: crate::theme::color(shadow.color),
            blur: shadow.blur.0,
            radius: 0.0,
        }
    }

    #[must_use]
    pub const fn radius(self, radius: f32) -> Self {
        Self { radius, ..self }
    }

    /// The instance for a glow filling `bounds`, both in physical pixels
    fn instance(self, bounds: Rectangle, scale: f32) -> [[f32; 4]; 3] {
        let shape = bounds.shrink(self.blur * scale);
        let [r, g, b, a] = color::pack(self.color).components();
        [
            [
                shape.x,
                shape.y,
                shape.x + shape.width,
                shape.y + shape.height,
            ],
            [self.radius * scale, self.blur * scale / 2.0, 0.0, 0.0],
            [r * a, g * a, b * a, a],
        ]
    }
}

/// Encodes a glow filling `bounds` (logical) at `scale`
pub fn encode(glow: Glow, bounds: Rectangle, scale: f32, out: &mut Vec<u8>) {
    for value in glow.instance(scaled(bounds, scale), scale).iter().flatten() {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// A glow ready to draw
#[derive(Debug)]
pub struct GlowPrimitive {
    glow: Glow,
    slot: SlotCell,
}

impl GlowPrimitive {
    #[must_use]
    pub fn new(glow: Glow) -> Self {
        Self {
            glow,
            slot: SlotCell::default(),
        }
    }
}

impl Primitive for GlowPrimitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let slot = pipeline.upload(device, queue, |bytes| {
            encode(self.glow, *bounds, viewport.scale_factor(), bytes);
        });
        self.slot.set(slot);
    }

    fn draw(&self, pipeline: &Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Some(slot) = self.slot.get() {
            pipeline.draw(slot, render_pass);
        }
        true
    }
}

impl<Message> shader::Program<Message> for Glow {
    type State = ();
    type Primitive = GlowPrimitive;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> GlowPrimitive {
        GlowPrimitive::new(*self)
    }
}

/// A glow as a shader widget, to place behind content in a stack
#[must_use]
pub fn glow<Message>(glow: Glow) -> Shader<Message, Glow> {
    Shader::new(glow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Point, Size};

    #[test]
    fn glow_shape_is_inset_by_the_blur_and_sigma_is_half_of_it() {
        let glow = Glow {
            color: Color::WHITE,
            blur: 12.0,
            radius: 4.0,
        };
        let bounds = Rectangle::new(Point::new(10.0, 10.0), Size::new(100.0, 40.0));
        let [shape, params, _] = glow.instance(scaled(bounds, 1.5), 1.5);
        assert_eq!(shape, [33.0, 33.0, 147.0, 57.0]);
        assert_eq!(params[..2], [6.0, 9.0]);
    }

    #[test]
    fn token_glows_keep_their_colour_and_blur() {
        for game in [sift_game::Game::Poe1, sift_game::Game::Poe2] {
            let shadow = sift_theme::tokens(game).glow.accent;
            let glow = Glow::from_shadow(shadow);
            assert!((glow.blur - shadow.blur.0).abs() < f32::EPSILON);
            assert_eq!(glow.color, crate::theme::color(shadow.color));
        }
    }
}
