//! Local wall-clock benchmark for preparing and drawing a textured panel on
//! the GPU
//!
//! Each iteration prepares and draws one item card frame, three separators
//! and a name glow into an offscreen target, submits the frame and waits for
//! the GPU to finish, as iced's wgpu backend would for those primitives. It
//! leaves out the surface fill and text, which iced's own pipelines draw.
//! The benchmark skips itself on machines without a GPU adapter.

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use divan::{Bencher, black_box};
use iced::{
    Color, Point, Rectangle, Size,
    wgpu::{self, PollType},
    widget::shader::{Pipeline as _, Primitive, Viewport},
};
use sift_game::Game;
use sift_widgets::{
    geometry::{FrameSpec, Inks, SeparatorSpec},
    glow::{self, Glow, GlowPrimitive},
    ornament::{self, Ornament, Shape},
};

fn main() {
    divan::main();
}

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Physical target size, large enough for the card at the largest scale
const TARGET: (u32, u32) = (960, 1280);

/// Resolves a future that is already complete, as wgpu's native adapter and
/// device requests are
fn ready<F: Future>(future: F) -> Option<F::Output> {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::default();
    let adapter = ready(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))?.ok()?;
    ready(adapter.request_device(&wgpu::DeviceDescriptor::default()))?.ok()
}

/// The render pass viewport iced sets for a primitive
fn clip(pass: &mut wgpu::RenderPass<'_>, bounds: Rectangle, scale: f32) {
    let physical = sift_widgets::geometry::scaled(bounds, scale);
    pass.set_viewport(
        physical.x,
        physical.y,
        physical.width,
        physical.height,
        0.0,
        1.0,
    );
}

/// An offscreen render target the size of [`TARGET`]
fn target(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("divan_render"),
            size: wgpu::Extent3d {
                width: TARGET.0,
                height: TARGET.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Begins a render pass that clears `view`
fn clear<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
    })
}

/// The fixed cost every frame pays: clear, submit and wait for the GPU.
/// Subtract it from `render_full_panel` for the panel's own share
#[divan::bench]
fn submit_empty_frame(bencher: Bencher<'_, '_>) {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping submit_empty_frame");
        return;
    };
    let view = target(&device);
    bencher.bench_local(|| {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(clear(&mut encoder, &view));
        queue.submit([encoder.finish()]);
        black_box(device.poll(PollType::wait_indefinitely()).is_ok())
    });
}

#[divan::bench(args = SCALES)]
fn render_full_panel(bencher: Bencher<'_, '_>, scale: f32) {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping render_full_panel");
        return;
    };
    let game = Game::Poe1;
    let inks = Inks {
        highlight: Color::from_rgb8(0xcf, 0xa9, 0x5e),
        base: Color::from_rgb8(0x6e, 0x5a, 0x38),
    };
    let card = Rectangle::new(Point::new(40.0, 60.0), Size::new(392.0, 520.0));
    let frame = Shape::Frame {
        spec: FrameSpec::new(game),
        inks,
    };
    let separator = Shape::Separator {
        spec: SeparatorSpec::new(game),
        color: inks.base,
    };
    let mut shapes = vec![(frame, frame.draw_bounds(card))];
    shapes.extend([140.0, 220.0, 400.0].into_iter().map(|y| {
        let rule = Rectangle::new(Point::new(64.0, y), Size::new(344.0, 12.0));
        (separator, separator.draw_bounds(rule))
    }));
    let halo = Glow {
        color: Color::from_rgba8(0xd7, 0x86, 0x41, 0.12),
        blur: 16.0,
        radius: 28.0,
    };
    let halo_bounds = Rectangle::new(Point::new(96.0, 84.0), Size::new(280.0, 64.0));

    let viewport = Viewport::with_physical_size(Size::new(TARGET.0, TARGET.1), scale);
    let view = target(&device);
    let mut ornaments = ornament::Pipeline::new(&device, &queue, FORMAT);
    let mut glows = glow::Pipeline::new(&device, &queue, FORMAT);

    bencher.bench_local(|| {
        let primitives: Vec<_> = shapes
            .iter()
            .map(|&(shape, bounds)| (Ornament::new(shape), bounds))
            .collect();
        let halo = GlowPrimitive::new(black_box(halo));
        halo.prepare(&mut glows, &device, &queue, &halo_bounds, &viewport);
        for (primitive, bounds) in &primitives {
            primitive.prepare(&mut ornaments, &device, &queue, bounds, &viewport);
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = clear(&mut encoder, &view);
            clip(&mut pass, halo_bounds, scale);
            halo.draw(&glows, &mut pass);
            for (primitive, bounds) in &primitives {
                clip(&mut pass, *bounds, scale);
                primitive.draw(&ornaments, &mut pass);
            }
        }
        queue.submit([encoder.finish()]);
        let finished = device.poll(PollType::wait_indefinitely());
        ornaments.trim();
        glows.trim();
        black_box(finished.is_ok())
    });
}
