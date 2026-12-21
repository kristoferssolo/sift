//! The wgpu pipeline behind [`crate::ornament::Ornament`]
use crate::{
    atlas,
    geometry::Quad,
    gpu::{self, InstancePool, Slot},
    ornament::INSTANCE_SIZE,
};
use iced::{wgpu, widget::shader};
use image::RgbaImage;
use std::borrow::Cow;

/// Atlas texture, render pipeline and per-frame instances of all ornaments
#[derive(Debug)]
pub struct Pipeline {
    render: wgpu::RenderPipeline,
    atlas: wgpu::BindGroup,
    instances: InstancePool,
    /// Scratch space reused by every prepare
    quads: Vec<Quad>,
    bytes: Vec<u8>,
}

impl Pipeline {
    /// Fills the scratch buffers with `fill` and uploads the instances
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fill: impl FnOnce(&mut Vec<Quad>, &mut Vec<u8>),
    ) -> Option<Slot> {
        self.quads.clear();
        self.bytes.clear();
        fill(&mut self.quads, &mut self.bytes);
        let count = u32::try_from(self.quads.len()).ok()?;
        self.instances.upload(device, queue, &self.bytes, count)
    }

    /// Draws the instances of `slot` into iced's render pass
    pub fn draw(&self, slot: Slot, pass: &mut wgpu::RenderPass<'_>) {
        let Some(instances) = self.instances.slice(slot) else {
            return;
        };
        pass.set_pipeline(&self.render);
        pass.set_bind_group(0, &self.atlas, &[]);
        pass.set_vertex_buffer(0, instances);
        pass.draw(0..4, 0..slot.count);
    }
}

/// The decoded atlas, or one transparent texel if the embedded PNG were
/// corrupt, which a test rules out
fn atlas_image() -> RgbaImage {
    atlas::decode().unwrap_or_else(|_| RgbaImage::new(1, 1))
}

fn bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::BindGroupLayout, wgpu::BindGroup) {
    let image = atlas_image();
    let texture = gpu::texture(
        device,
        queue,
        "sift ornament atlas",
        image.dimensions(),
        image.as_raw(),
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("sift ornament sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..wgpu::SamplerDescriptor::default()
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sift ornament atlas layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sift ornament atlas"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    (layout, group)
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let (layout, atlas) = bind_group(device, queue);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sift ornament shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("ornament.wgsl"))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sift ornament pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x4,
        ];
        let render = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sift ornament pipeline"),
            layout: Some(&pipeline_layout),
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
            atlas,
            instances: InstancePool::new("sift ornament instances"),
            quads: Vec::new(),
            bytes: Vec::new(),
        }
    }

    fn trim(&mut self) {
        self.instances.rewind();
    }
}
