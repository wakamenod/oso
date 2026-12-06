//! Pictures panes show (ADR 0206, B3c), such as a web page's snapshot under a float or a page's
//! icon in a list: one texture each, kept by the picture's id while panes show it and uploaded
//! again when its version changes, and one instanced quad a picture, drawn over the layer's
//! rectangles and under its text.
//!
//! Must not depend on: `text`, `scene` or `paint`; it knows pictures and textures.
//!
//! - A picture larger than the GPU takes in a texture is not drawn, and costs nothing.
//! - Textures of pictures no pane showed in a frame are dropped after it, so a page's snapshot
//!   holds GPU memory only while it shows.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::pane::PaneImage;
use crate::shape::Uniforms;

/// The most pictures a frame draws: a page's snapshot a window, and a list's icons, which a
/// float shows a row each (ADR 0206).
pub(crate) const MAX_IMAGES: usize = 64;

/// A picture as the GPU takes it (see `image.wgsl`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct ImageInstance {
    /// x, y, width and height, in pixels.
    pub(crate) rect: [f32; 4],
    /// The point of the picture at each corner, u and v: top left, top right, bottom left,
    /// bottom right.
    pub(crate) uv: [f32; 8],
    /// The colour it is dimmed towards, linear, with how far in its alpha.
    pub(crate) dim: [f32; 4],
}

impl ImageInstance {
    /// The corners of the part of a picture from `u0`, `v0` to `u1`, `v1`, upright.
    pub(crate) const fn upright([u0, v0, u1, v1]: [f32; 4]) -> [f32; 8] {
        [u0, v0, u1, v0, u0, v1, u1, v1]
    }

    fn desc() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ImageInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTRIBUTES,
        }
    }
}

/// One picture of a frame: which, and where.
#[derive(Clone)]
pub(crate) struct ImageDraw {
    pub(crate) image: PaneImage,
    pub(crate) instance: ImageInstance,
}

/// A picture's texture, by its id.
struct Kept {
    id: u64,
    version: u64,
    bind_group: wgpu::BindGroup,
    /// Drawn by this frame.
    used: bool,
}

/// The pipeline of pictures, their textures and the frame's instances.
pub(crate) struct ImageRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniforms: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    instances: wgpu::Buffer,
    kept: Vec<Kept>,
    /// The texture of each of this frame's pictures, by its index in `kept`, or none for a
    /// picture not drawn, in the scene's order.
    drawn: Vec<Option<usize>>,
}

impl ImageRenderer {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: f32,
        height: f32,
    ) -> Self {
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Image Uniform Buffer"),
            contents: bytemuck::bytes_of(&Uniforms::new(width, height)),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (uniform_layout, texture_layout) = layouts(device);
        let uniforms = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Image Uniforms"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let pipeline = pipeline(device, format, &uniform_layout, &texture_layout);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Image Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Image Instance Buffer"),
            size: (std::mem::size_of::<ImageInstance>() * MAX_IMAGES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            uniform_buffer,
            uniforms,
            texture_layout,
            sampler,
            instances,
            kept: Vec::new(),
            drawn: Vec::new(),
        }
    }

    /// Updates the projection for a new surface size.
    pub(crate) fn resize(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let uniforms = Uniforms::new(width, height);
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    /// Uploads what `draws` needs that the GPU does not hold yet, drops what no draw needs, and
    /// writes the instances. The scene keeps at most [`MAX_IMAGES`].
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draws: &[ImageDraw],
    ) {
        for kept in &mut self.kept {
            kept.used = false;
        }
        self.drawn.clear();
        let largest = device.limits().max_texture_dimension_2d;
        let mut instances = Vec::with_capacity(draws.len());
        for draw in draws.iter().take(MAX_IMAGES) {
            let image = &draw.image;
            let length = u64::from(image.width) * u64::from(image.height) * 4;
            let whole = u64::try_from(image.pixels.len()).ok() == Some(length);
            let fits = whole
                && image.width > 0
                && image.height > 0
                && image.width <= largest
                && image.height <= largest;
            if !fits {
                self.drawn.push(None);
                instances.push(ImageInstance::zeroed());
                continue;
            }
            let at = match self.kept.iter().position(|kept| kept.id == image.id) {
                Some(at) if self.kept[at].version == image.version => at,
                Some(at) => {
                    self.kept[at] = self.upload(device, queue, image);
                    at
                }
                None => {
                    self.kept.push(self.upload(device, queue, image));
                    self.kept.len() - 1
                }
            };
            self.kept[at].used = true;
            self.drawn.push(Some(at));
            instances.push(draw.instance);
        }
        if !instances.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
        }
        // What no picture of this frame uses goes; the indices of those kept move down.
        let mut moved = Vec::with_capacity(self.kept.len());
        let mut index = 0;
        for kept in &self.kept {
            moved.push(kept.used.then_some(index));
            index += usize::from(kept.used);
        }
        for at in self.drawn.iter_mut().flatten() {
            *at = moved[*at].unwrap_or(*at);
        }
        self.kept.retain(|kept| kept.used);
    }

    /// A texture holding `image`, and its bind group.
    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, image: &PaneImage) -> Kept {
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &image.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: Some(image.height),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Image Bind Group"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Kept {
            id: image.id,
            version: image.version,
            bind_group,
            used: true,
        }
    }

    /// Draws the pictures `range` of the frame's, in order.
    pub(crate) fn render(&self, pass: &mut wgpu::RenderPass<'_>, range: Range<u32>) {
        let end = (range.end as usize).min(self.drawn.len());
        let start = (range.start as usize).min(end);
        if start == end {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.uniforms, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for index in start..end {
            let Some(kept) = self.drawn[index].and_then(|at| self.kept.get(at)) else {
                continue;
            };
            pass.set_bind_group(1, &kept.bind_group, &[]);
            let instance = u32::try_from(index).unwrap_or(u32::MAX);
            pass.draw(0..4, instance..instance + 1);
        }
    }
}

/// The layouts of the bind groups: the projection's, and a picture's texture and sampler.
fn layouts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Image Uniform Layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Image Texture Layout"),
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
    (uniform_layout, texture_layout)
}

/// The pipeline of pictures: instanced quads, premultiplied.
fn pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    uniform_layout: &wgpu::BindGroupLayout,
    texture_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Image Pipeline Layout"),
        bind_group_layouts: &[Some(uniform_layout), Some(texture_layout)],
        immediate_size: 0,
    });
    let shader = device.create_shader_module(wgpu::include_wgsl!("image.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Image Pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[ImageInstance::desc()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
