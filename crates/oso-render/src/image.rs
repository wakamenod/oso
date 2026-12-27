//! Pictures panes show (ADR 0206, B3c), such as a web page's snapshot under a float or a page's
//! icon in a list: one texture each, kept by the picture's id while panes show it and uploaded
//! again when its version changes, and one instanced quad a picture, drawn over the layer's
//! rectangles and under its text.
//!
//! Must not depend on: `text`, `scene` or `paint`; it knows pictures and textures.
//!
//! - A picture larger than the GPU takes in a texture is not drawn, and costs nothing.
//! - Textures of pictures no pane showed in a frame go after it, so a page's snapshot holds GPU
//!   memory only while it shows (ADR 0206), unless their picture asks to be kept: those are kept
//!   up to [`KEPT_UNDRAWN`] in all and [`KEPT_MOST`] of them, the most recently drawn first, so
//!   that showing one again uploads nothing (ADR 0231, step 4d). A kept texture is used again
//!   only for the same id and version.
//! - A picture that moves (ADR 0357, step 2) has one texture for all its frames: a new frame is
//!   written over the last, by the GPU, from the buffer another thread wrote it in.
//! - A texture counts as a new version once the copy is recorded, before the frame is submitted.
//!   That holds as no frame is given up in between: the drawable is there before anything is
//!   prepared (ADR 0258), and nothing returns from there to the submit. A way out there would
//!   leave a picture that then goes still at its frame before.
//! - A mark over a picture, such as a PDF search's match (ADR 0231, step 6b), is one more quad
//!   of the same texture, so it uploads nothing: its ink and paper take a face's colours.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::live::LiveImage;
use crate::pane::{PaneImage, Picture};
use crate::shape::{Uniforms, Uploads};

/// The bytes of the textures of pictures no pane drew in a frame that stay on the GPU.
const KEPT_UNDRAWN: u64 = 64 << 20;

/// The most textures of pictures no pane drew that stay, however small, so that finding one by
/// its id stays cheap.
const KEPT_MOST: usize = 4 * MAX_IMAGES;

/// The format of a picture that moves, which no other picture has.
const LIVE: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

/// The most pictures a frame draws: a page's snapshot a window, and a list's icons, which a
/// float shows a row each (ADR 0206).
pub(crate) const MAX_IMAGES: usize = 64;

/// The most marks over pictures a frame draws, besides the pictures (ADR 0231, step 6b).
pub(crate) const MAX_MARKS: usize = 192;

/// The most quads of pictures and marks a frame draws.
const MAX_DRAWS: usize = MAX_IMAGES + MAX_MARKS;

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
    /// With an alpha over 0, a mark's: the colour its dark parts take, linear, as its light
    /// parts take `dim`'s, by their lightness.
    pub(crate) ink: [f32; 4],
    /// A PDF page's recolour's foreground, linear, with its mode in the alpha: 0 for none, 1
    /// themed, 2 midnight (ADR 0231, step 5e-2).
    pub(crate) fore: [f32; 4],
    /// A recolour's background, linear, and in the alpha how far the picture is faded, from 0
    /// for none (ADR 0299).
    pub(crate) back: [f32; 4],
    /// The radius of its corners, in pixels; 0 for square ones (ADR 0357).
    pub(crate) radius: f32,
}

impl ImageInstance {
    /// The corners of the part of a picture from `u0`, `v0` to `u1`, `v1`, upright.
    pub(crate) const fn upright([u0, v0, u1, v1]: [f32; 4]) -> [f32; 8] {
        [u0, v0, u1, v0, u0, v1, u1, v1]
    }

    fn desc() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32];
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
    pub(crate) image: Picture,
    pub(crate) instance: ImageInstance,
}

/// A picture's texture, by its id.
struct Kept {
    id: u64,
    version: u64,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    /// Its texture's bytes.
    bytes: u64,
    /// It may stay when no pane draws it ([`PaneImage::keep`]).
    keep: bool,
    /// Drawn by this frame.
    used: bool,
    /// The frame it was last drawn in.
    drawn_in: u64,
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
    /// Counts the frames prepared.
    frame: u64,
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
            size: (std::mem::size_of::<ImageInstance>() * MAX_DRAWS) as u64,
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
            frame: 0,
        }
    }

    /// Updates the projection for a new surface size.
    pub(crate) fn resize(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let uniforms = Uniforms::new(width, height);
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
    }

    /// Uploads what `draws` needs that the GPU does not hold yet, keeps of what no draw needs
    /// only the most recently drawn up to [`KEPT_UNDRAWN`], and writes the instances. The scene
    /// keeps at most [`MAX_IMAGES`] pictures and [`MAX_MARKS`] marks. Returns the bytes written.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        (queue, uploads): (&wgpu::Queue, &mut Uploads<'_>),
        draws: &[ImageDraw],
    ) -> u64 {
        let mut bytes = 0;
        for kept in &mut self.kept {
            kept.used = false;
        }
        self.frame += 1;
        self.drawn.clear();
        let largest = device.limits().max_texture_dimension_2d;
        let mut instances = Vec::with_capacity(draws.len());
        for draw in draws.iter().take(MAX_DRAWS) {
            let pixels = Pixels::of(&draw.image).filter(|pixels| {
                (1..=largest).contains(&pixels.width) && (1..=largest).contains(&pixels.height)
            });
            let Some(pixels) = pixels else {
                self.drawn.push(None);
                instances.push(ImageInstance::zeroed());
                continue;
            };
            let there = self.kept.iter().position(|kept| pixels.fit(kept));
            let at = there.unwrap_or_else(|| {
                self.kept.push(self.texture(device, &pixels));
                self.kept.len() - 1
            });
            if there.is_none() || self.kept[at].version != pixels.version {
                bytes += pixels.write(queue, uploads.encoder, &mut self.kept[at]);
            }
            self.kept[at].used = true;
            self.kept[at].drawn_in = self.frame;
            self.drawn.push(Some(at));
            instances.push(draw.instance);
        }
        let written: &[u8] = bytemuck::cast_slice(&instances);
        uploads.write(&self.instances, written);
        bytes += written.len() as u64;
        // What no picture of this frame uses goes past what is kept; the indices of those that
        // stay move down.
        let stays = stays(self.kept.iter().map(|kept| Stay {
            drawn: kept.used,
            keep: kept.keep,
            drawn_in: kept.drawn_in,
            bytes: kept.bytes,
        }));
        let mut moved = Vec::with_capacity(self.kept.len());
        let mut index = 0;
        for stay in &stays {
            moved.push(stay.then_some(index));
            index += usize::from(*stay);
        }
        for at in self.drawn.iter_mut().flatten() {
            *at = moved[*at].unwrap_or(*at);
        }
        let mut stays = stays.into_iter();
        self.kept.retain(|_| stays.next().unwrap_or(false));
        bytes
    }

    /// An empty texture for `pixels`, and its bind group.
    fn texture(&self, device: &wgpu::Device, pixels: &Pixels<'_>) -> Kept {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Image"),
            size: pixels.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: pixels.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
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
            id: pixels.id,
            version: pixels.version,
            texture,
            bind_group,
            bytes: u64::from(pixels.width) * u64::from(pixels.height) * 4,
            keep: pixels.keep,
            used: true,
            drawn_in: self.frame,
        }
    }

    /// The textures kept.
    #[cfg(test)]
    pub(crate) fn textures(&self) -> Vec<wgpu::Texture> {
        self.kept.iter().map(|kept| kept.texture.clone()).collect()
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

/// A picture's pixels as they go into its texture.
struct Pixels<'a> {
    id: u64,
    version: u64,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    keep: bool,
    source: Source<'a>,
}

/// Where a picture's pixels come from.
enum Source<'a> {
    /// Rows with nothing between them, which this thread copies.
    Rows(&'a [u8]),
    /// A buffer of the GPU's, which it copies itself.
    Buffer(&'a LiveImage),
}

impl<'a> Pixels<'a> {
    /// `picture`'s, or `None` when its sizes and its pixels do not agree.
    fn of(picture: &'a Picture) -> Option<Self> {
        match picture {
            Picture::Still(image) => Self::still(image),
            Picture::Live(image) => Some(Self::live(image)),
        }
    }

    fn still(image: &'a PaneImage) -> Option<Self> {
        let length = u64::from(image.width) * u64::from(image.height) * 4;
        (u64::try_from(image.pixels.len()).ok() == Some(length)).then_some(())?;
        Some(Self {
            id: image.id,
            version: image.version,
            width: image.width,
            height: image.height,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            keep: image.keep,
            source: Source::Rows(&image.pixels),
        })
    }

    fn live(image: &'a LiveImage) -> Self {
        let (width, height) = image.size();
        Self {
            id: image.id(),
            version: image.version(),
            width,
            height,
            format: LIVE,
            keep: false,
            source: Source::Buffer(image),
        }
    }

    fn size(&self) -> wgpu::Extent3d {
        wgpu::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        }
    }

    /// Whether `kept`'s texture is these pixels', or one they may be written over: only a frame
    /// of a picture that moves is, and only at its size.
    fn fit(&self, kept: &Kept) -> bool {
        let is = (kept.id, kept.texture.format()) == (self.id, self.format);
        is && if self.format == LIVE {
            (kept.texture.width(), kept.texture.height()) == (self.width, self.height)
        } else {
            kept.version == self.version
        }
    }

    /// Writes them over what `kept`'s texture holds, and gives the bytes this thread copied.
    fn write(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        kept: &mut Kept,
    ) -> u64 {
        kept.version = self.version;
        let rows = match self.source {
            Source::Rows(rows) => rows,
            Source::Buffer(image) => {
                image.copy_to(encoder, &kept.texture);
                return 0;
            }
        };
        queue.write_texture(
            kept.texture.as_image_copy(),
            rows,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            self.size(),
        );
        rows.len() as u64
    }
}

/// What decides whether a texture stays after a frame.
#[derive(Clone, Copy)]
struct Stay {
    /// This frame drew it.
    drawn: bool,
    /// Its picture asks to be kept when not drawn.
    keep: bool,
    /// The frame it was last drawn in.
    drawn_in: u64,
    bytes: u64,
}

/// Which of the textures `kept` stay: every one drawn, and of the others those whose picture
/// asks to be kept, the most recently drawn first, while they come to at most [`KEPT_UNDRAWN`]
/// and [`KEPT_MOST`].
fn stays(kept: impl Iterator<Item = Stay>) -> Vec<bool> {
    let kept: Vec<Stay> = kept.collect();
    let mut undrawn: Vec<usize> = (0..kept.len())
        .filter(|at| !kept[*at].drawn && kept[*at].keep)
        .collect();
    undrawn.sort_by_key(|at| std::cmp::Reverse(kept[*at].drawn_in));
    let mut stays: Vec<bool> = kept.iter().map(|each| each.drawn).collect();
    let (mut total, mut count) = (0, 0);
    for at in undrawn {
        let bytes = kept[at].bytes;
        if total + bytes > KEPT_UNDRAWN {
            continue;
        }
        if count == KEPT_MOST {
            break;
        }
        total += bytes;
        count += 1;
        stays[at] = true;
    }
    stays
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

#[cfg(test)]
mod tests {
    use super::{KEPT_MOST, KEPT_UNDRAWN, Stay, stays};

    /// A texture image-mode asks to keep, not drawn now.
    const fn kept(drawn_in: u64, bytes: u64) -> Stay {
        Stay {
            drawn: false,
            keep: true,
            drawn_in,
            bytes,
        }
    }

    #[test]
    fn drawn_textures_stay_and_undrawn_ones_the_most_recent_within_the_budget() {
        let quarter = KEPT_UNDRAWN / 4;
        let textures = [
            // Drawn now, however large.
            Stay {
                drawn: true,
                ..kept(9, KEPT_UNDRAWN * 2)
            },
            kept(5, quarter * 2),
            kept(8, quarter * 2),
            kept(7, quarter),
            kept(6, quarter),
        ];
        assert_eq!(
            stays(textures.into_iter()),
            [true, false, true, true, true],
            "the oldest that does not fit goes; a smaller, newer one stays"
        );
        assert_eq!(stays([kept(1, KEPT_UNDRAWN + 1)].into_iter()), [false]);
        assert!(stays(std::iter::empty()).is_empty());
        // However small, at most KEPT_MOST stay, the most recent.
        let small = stays((0..=KEPT_MOST as u64).map(|frame| kept(frame, 1)));
        assert_eq!(small.iter().filter(|stay| **stay).count(), KEPT_MOST);
        assert!(!small[0], "the oldest goes");
    }

    #[test]
    fn a_picture_not_asked_to_be_kept_goes_after_the_first_frame_that_does_not_draw_it() {
        // A page's snapshot or icon (ADR 0206): drawn, it stays; not drawn, it goes, however
        // recent and small, while a kept one beside it stays.
        let page = |drawn| Stay {
            drawn,
            keep: false,
            ..kept(3, 16)
        };
        assert_eq!(stays([page(true), kept(2, 16)].into_iter()), [true, true]);
        assert_eq!(stays([page(false), kept(2, 16)].into_iter()), [false, true]);
    }
}
