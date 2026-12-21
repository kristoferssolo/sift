//! GPU plumbing shared by the custom primitives
//!
//! Per-frame instance buffers:
//! iced prepares all primitives of a frame before it draws any, so each
//! primitive copies its instances into a shared chunk and remembers its
//! [`Slot`]. The pipeline's `trim`, which iced calls after each frame, rewinds
//! the pool. Chunks are kept and reused, so a steady UI allocates nothing.
use iced::{
    Color, Rectangle, Renderer,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    wgpu::{self, util::DeviceExt as _},
    widget::{Shader, shader::Program},
};
use std::sync::Mutex;

/// Bytes in a chunk unless one primitive needs more
const CHUNK: u64 = 64 * 1024;

/// Where one primitive's instances live this frame
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    chunk: usize,
    offset: u64,
    size: u64,
    pub count: u32,
}

/// A slot a primitive fills in `prepare` and reads in `draw`
#[derive(Debug, Default)]
pub struct SlotCell(Mutex<Option<Slot>>);

impl SlotCell {
    pub fn set(&self, slot: Option<Slot>) {
        if let Ok(mut cell) = self.0.lock() {
            *cell = slot;
        }
    }

    #[must_use]
    pub fn get(&self) -> Option<Slot> {
        self.0.lock().ok().and_then(|cell| *cell)
    }
}

#[derive(Debug)]
pub struct InstancePool {
    label: &'static str,
    chunks: Vec<wgpu::Buffer>,
    current: usize,
    used: u64,
}

impl InstancePool {
    #[must_use]
    pub const fn new(label: &'static str) -> Self {
        Self {
            label,
            chunks: Vec::new(),
            current: 0,
            used: 0,
        }
    }

    /// Copies `bytes`, holding `count` instances, into the pool
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
        count: u32,
    ) -> Option<Slot> {
        let size = u64::try_from(bytes.len()).ok().filter(|&size| size > 0)?;
        let fits = |buffer: &wgpu::Buffer, used: u64| buffer.size().saturating_sub(used) >= size;
        if !self
            .chunks
            .get(self.current)
            .is_some_and(|b| fits(b, self.used))
        {
            // An empty current chunk is replaced below; a used one is kept
            if self.used > 0 {
                self.current = self.current.saturating_add(1);
            }
            self.used = 0;
            // Chunks past the cursor hold nothing yet this frame, so replacing
            // a small one is safe
            if !self.chunks.get(self.current).is_some_and(|b| fits(b, 0)) {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: size.max(CHUNK),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                match self.chunks.get_mut(self.current) {
                    Some(chunk) => *chunk = buffer,
                    None => self.chunks.push(buffer),
                }
            }
        }
        let buffer = self.chunks.get(self.current)?;
        queue.write_buffer(buffer, self.used, bytes);
        let slot = Slot {
            chunk: self.current,
            offset: self.used,
            size,
            count,
        };
        self.used = self.used.saturating_add(size);
        Some(slot)
    }

    /// The vertex buffer range of a slot
    #[must_use]
    pub fn slice(&self, slot: Slot) -> Option<wgpu::BufferSlice<'_>> {
        let end = slot.offset.checked_add(slot.size)?;
        Some(self.chunks.get(slot.chunk)?.slice(slot.offset..end))
    }

    /// Rewinds the pool for the next frame
    pub const fn rewind(&mut self) {
        self.current = 0;
        self.used = 0;
    }
}

/// Uploads a texture with its data, for pipelines that sample an image
#[must_use]
pub fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &'static str,
    (width, height): (u32, u32),
    rgba: &[u8],
) -> wgpu::Texture {
    device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        rgba,
    )
}

/// Draws the primitive of `program` over `bounds` from a custom widget
///
/// iced 0.14 keeps its `draw_primitive` renderer trait private, so custom
/// widgets draw through a transient shader widget laid out at `bounds`; the
/// shader widget passes `bounds` on as the primitive bounds.
pub fn draw<P: Program<()>>(renderer: &mut Renderer, program: P, bounds: Rectangle) {
    let shader = Shader::new(program);
    let node = layout::Node::new(bounds.size()).move_to(bounds.position());
    let tree = Tree {
        tag: tree::Tag::stateless(),
        state: tree::State::new(P::State::default()),
        children: Vec::new(),
    };
    let style = renderer::Style {
        text_color: Color::TRANSPARENT,
    };
    Widget::<(), (), Renderer>::draw(
        &shader,
        &tree,
        renderer,
        &(),
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &bounds,
    );
}
