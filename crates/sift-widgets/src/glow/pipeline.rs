//! The wgpu pipeline behind [`crate::glow::GlowPrimitive`]
use crate::{
    glow::INSTANCE_SIZE,
    gpu::{InstancePool, Slot},
};
use iced::{wgpu, widget::shader};
use std::borrow::Cow;

/// Render pipeline and per-frame instances of all glows
#[derive(Debug)]
pub struct Pipeline {
    render: wgpu::RenderPipeline,
    instances: InstancePool,
    bytes: Vec<u8>,
}

impl Pipeline {
    /// Encodes one glow with `fill` and uploads it
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fill: impl FnOnce(&mut Vec<u8>),
    ) -> Option<Slot> {
        self.bytes.clear();
        fill(&mut self.bytes);
        self.instances.upload(device, queue, &self.bytes, 1)
    }

    /// Draws the glow of `slot`, covering iced's viewport for the primitive
    pub fn draw(&self, slot: Slot, pass: &mut wgpu::RenderPass<'_>) {
        let Some(instances) = self.instances.slice(slot) else {
            return;
        };
        pass.set_pipeline(&self.render);
        pass.set_vertex_buffer(0, instances);
        pass.draw(0..4, 0..slot.count);
    }
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sift glow shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("glow.wgsl"))),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sift glow pipeline layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let render = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sift glow pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_SIZE,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        Self {
            render,
            instances: InstancePool::new("sift glow instances"),
            bytes: Vec::new(),
        }
    }

    fn trim(&mut self) {
        self.instances.rewind();
    }
}
