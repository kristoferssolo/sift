//! The ornament primitive: atlas-textured quads for frames and separators
//!
//! A widget hands iced an [`Ornament`] in logical pixels. In `prepare`, with
//! the scale factor known, it becomes pixel-snapped [`Quad`]s from
//! [`crate::geometry`], encoded as GPU instances. One instanced draw renders
//! all quads of an ornament.
mod pipeline;

use crate::{
    geometry::{self, FrameSpec, Inks, Quad, SeparatorSpec},
    gpu::SlotCell,
};
use iced::{
    Color, Rectangle,
    advanced::graphics::{Viewport, color},
    mouse, wgpu,
    widget::shader::{Primitive, Program},
};

pub use pipeline::Pipeline;

/// Bytes of one encoded instance: five `vec4<f32>` attributes
pub const INSTANCE_SIZE: u64 = 80;

/// What an ornament draws, in logical pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Frame { spec: FrameSpec, inks: Inks },
    Separator { spec: SeparatorSpec, color: Color },
}

impl Shape {
    /// Logical pixels the drawing reaches beyond the widget bounds, plus one
    /// so iced's rounded scissor rectangle never cuts an edge
    fn margin(&self) -> f32 {
        let reach = match self {
            Self::Frame { spec, .. } => spec.overhang.max(0.0),
            Self::Separator { spec, .. } => spec.ornament.logical_size().1,
        };
        reach + 1.0
    }

    /// Appends the pixel-snapped quads for a widget at `bounds`
    pub fn quads(&self, bounds: Rectangle, scale: f32, out: &mut Vec<Quad>) {
        match self {
            Self::Frame { spec, inks } => geometry::frame(bounds, scale, spec, *inks, out),
            Self::Separator { spec, color } => {
                geometry::separator(bounds, scale, spec, *color, out);
            }
        }
    }
}

/// A drawable ornament
#[derive(Debug)]
pub struct Ornament {
    shape: Shape,
    slot: SlotCell,
}

impl Ornament {
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            slot: SlotCell::default(),
        }
    }
}

impl Shape {
    /// The primitive bounds for a widget at `bounds`, wide enough for
    /// overhanging corners and ornaments
    #[must_use]
    pub fn draw_bounds(&self, bounds: Rectangle) -> Rectangle {
        bounds.expand(self.margin())
    }
}

/// An ornament is a shader program, so it can also stand alone as a shader
/// widget; its bounds must then include [`Shape::draw_bounds`]'s margin
impl<Message> Program<Message> for Shape {
    type State = ();
    type Primitive = Ornament;

    fn draw(&self, _state: &(), _cursor: mouse::Cursor, _bounds: Rectangle) -> Ornament {
        Ornament::new(*self)
    }
}

/// Premultiplied colour in the space iced renders in
fn premultiplied(color: Color) -> [f32; 4] {
    let [r, g, b, a] = color::pack(color).components();
    [r * a, g * a, b * a, a]
}

/// Encodes `quads` as instances for a draw whose viewport is `target`, in
/// physical pixels
///
/// iced sets the render pass viewport to the primitive bounds, so positions
/// are converted to clip space relative to `target`. They keep their whole
/// pixel values through the GPU's viewport transform.
pub fn encode(quads: &[Quad], target: Rectangle, out: &mut Vec<u8>) {
    let ndc_x = |x: f32| ((x - target.x) / target.width).mul_add(2.0, -1.0);
    let ndc_y = |y: f32| ((y - target.y) / target.height).mul_add(-2.0, 1.0);
    for quad in quads {
        let r = quad.rect;
        let sprite = quad.sprite;
        let [ou, ov] = sprite.uv(quad.uv.origin);
        let [su, sv] = sprite.uv_delta(quad.uv.along_s);
        let [tu, tv] = sprite.uv_delta(quad.uv.along_t);
        let [a0, a1] = quad.alpha;
        let attributes = [
            [ndc_x(r.x0), ndc_y(r.y0), ndc_x(r.x1), ndc_y(r.y1)],
            [ou, ov, su, sv],
            [tu, tv, a0, a1],
            premultiplied(quad.inks.highlight),
            premultiplied(quad.inks.base),
        ];
        for value in attributes.iter().flatten() {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
}

impl Primitive for Ornament {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let scale = viewport.scale_factor();
        let widget = bounds.shrink(self.shape.margin());
        let slot = pipeline.upload(device, queue, |quads, bytes| {
            self.shape.quads(widget, scale, quads);
            encode(quads, geometry::scaled(*bounds, scale), bytes);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas;
    use crate::geometry::{PixelRect, UvMap};
    use iced::{Point, Size};

    fn floats(bytes: &[u8]) -> Vec<f32> {
        let (words, _) = bytes.as_chunks::<4>();
        words.iter().map(|&word| f32::from_le_bytes(word)).collect()
    }

    #[test]
    fn instances_map_pixels_to_the_primitive_viewport() {
        let quad = Quad::new(
            PixelRect::new(10.0, 20.0, 30.0, 60.0),
            atlas::SOLID,
            UvMap::IDENTITY,
            Inks::solid(Color::from_rgba(1.0, 1.0, 1.0, 0.5)),
        );
        let target = Rectangle::new(Point::new(10.0, 20.0), Size::new(40.0, 80.0));
        let mut bytes = Vec::new();
        encode(&[quad], target, &mut bytes);
        assert_eq!(u64::try_from(bytes.len()).unwrap(), INSTANCE_SIZE);
        let values = floats(&bytes);
        assert_eq!(values[..4], [-1.0, 1.0, 0.0, 0.0]);
        // Premultiplied: white at half opacity
        assert_eq!(values[12..16], [0.5, 0.5, 0.5, 0.5]);
    }
}
