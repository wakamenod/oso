//! Frame capture, of the whole surface or a rectangle of it: for the dev control socket's
//! `screenshot` (ADR 0016) and the agent channel's `picture` (ADR 0259), in every build; a
//! capture at a size of its own, for a picture of a buffer no window shows (ADR 0263); and
//! the GPU in use, for benchmarks (ADR 0046), in dev builds only.
//!
//! Must not depend on: winit, PNG encoding, the control socket or the channel; it hands back
//! raw pixels, and the tip crate does the rest.
//!
//! The UI thread only records and submits the copy. Waiting for the GPU and
//! reading the pixels back happen in [`Capture::wait`], on another thread.

use std::fmt;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_core::frame::PixelRect;

use crate::atlas::RasterBudget;
use crate::paint::Painter;
use crate::text::TextSystems;
use crate::{Origins, Pane, RenderState};

/// How long [`Capture::wait`] waits for the GPU.
const GPU_TIMEOUT: Duration = Duration::from_secs(5);

/// How often [`Capture::wait`] polls the device.
const POLL_INTERVAL: Duration = Duration::from_millis(1);

/// Bytes per pixel of the formats a capture supports.
const BYTES_PER_PIXEL: u32 = 4;

/// An image in 8-bit RGBA, rows top to bottom, with no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// A frame copy submitted to the GPU and not read back yet. `Send`, so it
/// can be waited on away from the UI thread.
pub struct Capture {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    mapped: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    layout: Layout,
}

/// Why a capture failed.
#[derive(Debug)]
pub enum CaptureError {
    /// The surface uses a pixel format that capture cannot convert, named
    /// here.
    UnsupportedFormat(String),
    /// The GPU did not finish in time, or reported an error.
    Gpu(String),
    /// The rectangle to copy has no pixel on the surface.
    Outside,
    /// A size the device cannot make a texture of: a side of 0, or past `most`.
    Size {
        /// The width asked for, in pixels.
        width: u32,
        /// The height asked for, in pixels.
        height: u32,
        /// The longest side the device makes.
        most: u32,
    },
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(format) => {
                write!(f, "cannot capture the surface format {format}")
            }
            Self::Gpu(e) => write!(f, "capture failed on the GPU: {e}"),
            Self::Outside => write!(f, "the rectangle to capture is off the window"),
            Self::Size {
                width,
                height,
                most,
            } => write!(
                f,
                "cannot capture at {width} x {height} pixels: each side must be 1 to {most}"
            ),
        }
    }
}

impl std::error::Error for CaptureError {}

/// How the copied pixels are laid out in the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    width: u32,
    height: u32,
    /// Bytes per row in the buffer, padded to wgpu's copy alignment.
    padded_row: u32,
    /// Whether the pixels are BGRA rather than RGBA.
    bgra: bool,
}

impl Layout {
    /// The layout for a `width` x `height` copy, or `None` for a format
    /// capture cannot convert.
    fn new(format: wgpu::TextureFormat, width: u32, height: u32) -> Option<Self> {
        use wgpu::TextureFormat as F;
        let bgra = match format {
            F::Rgba8Unorm | F::Rgba8UnormSrgb => false,
            F::Bgra8Unorm | F::Bgra8UnormSrgb => true,
            _ => return None,
        };
        let row = width * BYTES_PER_PIXEL;
        let padded_row =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        Some(Self {
            width,
            height,
            padded_row,
            bgra,
        })
    }

    fn buffer_size(self) -> u64 {
        u64::from(self.padded_row) * u64::from(self.height)
    }

    /// Strips the row padding from `data` and converts it to RGBA.
    fn to_rgba(self, data: &[u8]) -> Vec<u8> {
        let row = (self.width * BYTES_PER_PIXEL) as usize;
        let mut rgba = Vec::with_capacity(row * self.height as usize);
        for padded in data.chunks_exact(self.padded_row as usize) {
            rgba.extend_from_slice(&padded[..row]);
        }
        if self.bgra {
            for pixel in rgba.chunks_exact_mut(BYTES_PER_PIXEL as usize) {
                pixel.swap(0, 2);
            }
        }
        rgba
    }
}

/// Which frame a capture draws (ADR 0257).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// Opaque and undimmed, whatever the window's focus: the dev screenshot, the e2e images
    /// and the benchmarks see the same frame focused or not.
    Opaque,
    /// As the window presents it: translucent and its text dimmed while unfocused.
    AsPresented,
}

impl Drawn {
    /// The background's alpha the frame is drawn at, which its text's dimming follows.
    fn alpha(self, presented: f32) -> f32 {
        match self {
            Self::Opaque => 1.0,
            Self::AsPresented => presented,
        }
    }
}

/// What a capture draws into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// A texture of the surface's size, with the window's shaped rows.
    Surface,
    /// A texture of its own size, with the peeks' shaped rows (ADR 0263).
    Sized(u32, u32),
}

impl Target {
    /// Its size in pixels, on a surface of `surface`.
    fn size(self, surface: (u32, u32)) -> (u32, u32) {
        match self {
            Self::Surface => surface,
            Self::Sized(width, height) => (width, height),
        }
    }
}

/// Whether the device makes a texture of `width` x `height`, with sides of at most `most`.
fn check_size(width: u32, height: u32, most: u32) -> Result<(), CaptureError> {
    let fits = |side| (1..=most).contains(&side);
    if fits(width) && fits(height) {
        Ok(())
    } else {
        Err(CaptureError::Size {
            width,
            height,
            most,
        })
    }
}

/// The whole pixels of a surface of `width` x `height` that `rect` touches, as an origin and a
/// size; all of them for `None`. `None` back when it touches none.
fn copy_box(rect: Option<PixelRect>, width: u32, height: u32) -> Option<([u32; 2], [u32; 2])> {
    let Some(rect) = rect else {
        return (width > 0 && height > 0).then_some(([0, 0], [width, height]));
    };
    // Outward to whole pixels, then into the surface. The casts saturate, and NaN goes to 0.
    let clamp = |at: f32, most: u32| (at.max(0.0) as u32).min(most);
    let (left, top) = (clamp(rect.x.floor(), width), clamp(rect.y.floor(), height));
    let right = clamp((rect.x + rect.width).ceil(), width);
    let bottom = clamp((rect.y + rect.height).ceil(), height);
    (right > left && bottom > top).then_some(([left, top], [right - left, bottom - top]))
}

impl RenderState {
    /// Draws the current frame again into an offscreen texture of the
    /// surface's size and format, and submits a copy of the pixels `rect` touches, or of all
    /// of them for `None`, to a buffer. It never takes the surface's drawable (ADR 0258).
    /// This does not wait for the GPU; call [`Capture::wait`] on another
    /// thread for the pixels.
    /// Every glyph of the frame is rasterized, so the image is complete.
    /// The frame is opaque and its text undimmed, whatever the window's focus (ADR 0257, ADR 0260).
    /// `origins` are as [`Self::draw`] takes them.
    pub fn capture(
        &mut self,
        frame: (&[Pane<'_>], Origins<'_>),
        rect: Option<PixelRect>,
    ) -> Result<Capture, CaptureError> {
        self.capture_drawn(frame, rect, Drawn::Opaque)
    }

    /// As [`Self::capture`], but the frame as the window presents it: while unfocused, its
    /// background translucent and premultiplied, and its text dimmed (ADR 0260). For a flow
    /// that checks what the person sees.
    pub fn capture_as_presented(
        &mut self,
        frame: (&[Pane<'_>], Origins<'_>),
        rect: Option<PixelRect>,
    ) -> Result<Capture, CaptureError> {
        self.capture_drawn(frame, rect, Drawn::AsPresented)
    }

    /// Draws `panes` into an offscreen texture of `width` x `height` pixels, in the surface's
    /// format, and submits a copy of all of it, as [`Self::capture`] does: for a picture of a
    /// buffer no window shows (ADR 0263). The panes' regions are on the same grid as the
    /// frame's without cards, from the texture's top left. Their shaped rows are kept apart from the window's,
    /// so its next frame shapes nothing again; the glyph atlas is shared.
    /// A size the device cannot make, a side of 0 or past its largest texture, is refused.
    pub fn capture_sized(
        &mut self,
        panes: &[Pane<'_>],
        width: u32,
        height: u32,
    ) -> Result<Capture, CaptureError> {
        let most = self.device.limits().max_texture_dimension_2d;
        check_size(width, height, most)?;
        let frame = (panes, None);
        self.capture_into(frame, Target::Sized(width, height), None, Drawn::Opaque)
    }

    fn capture_drawn(
        &mut self,
        (panes, origins): (&[Pane<'_>], Origins<'_>),
        rect: Option<PixelRect>,
        drawn: Drawn,
    ) -> Result<Capture, CaptureError> {
        self.capture_into((panes, Some(origins)), Target::Surface, rect, drawn)
    }

    /// A texture of `width` x `height` in the surface's format, to draw a capture into.
    fn capture_texture(&self, width: u32, height: u32) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    /// Draws `panes` into `target`, under cards at `origins` if some, on the one grid if none.
    fn capture_into(
        &mut self,
        (panes, origins): (&[Pane<'_>], Option<Origins<'_>>),
        target: Target,
        rect: Option<PixelRect>,
        drawn: Drawn,
    ) -> Result<Capture, CaptureError> {
        let surface = (self.config.width, self.config.height);
        let (width, height) = target.size(surface);
        let format = self.config.format;
        let ([x, y], [copy_width, copy_height]) =
            copy_box(rect, width, height).ok_or(CaptureError::Outside)?;
        let layout = Layout::new(format, copy_width, copy_height)
            .ok_or_else(|| CaptureError::UnsupportedFormat(format!("{format:?}")))?;

        let copied = wgpu::Extent3d {
            width: copy_width,
            height: copy_height,
            depth_or_array_layers: 1,
        };
        let texture = self.capture_texture(width, height);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture readback"),
            size: layout.buffer_size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("capture"),
            });
        let alpha = drawn.alpha(self.background_alpha);
        let (device, queue) = (&self.device, &self.queue);
        let systems = TextSystems {
            base: &mut *self.text_system,
            scaled: &mut *self.scaled_system,
        };
        // Submitted here, so a sized target's projection is put back only after.
        let cards = origins.and(self.cards);
        let record = |painter: &mut Painter| {
            painter.place(cards, origins.unwrap_or_default());
            let gpu = (device, queue, &mut encoder);
            painter.prepare(gpu, systems, panes, &mut RasterBudget::unlimited(), alpha);
            painter.encode(&mut encoder, &view);
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(layout.padded_row),
                        rows_per_image: Some(copy_height),
                    },
                },
                copied,
            );
            queue.submit(std::iter::once(encoder.finish()));
            painter.recall();
        };
        match target {
            Target::Surface => record(&mut self.painter),
            Target::Sized(..) => self.painter.sized(queue, (width, height), surface, record),
        }

        let (sender, mapped) = mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let _ = sender.send(result);
        });
        Ok(Capture {
            device: self.device.clone(),
            buffer,
            mapped,
            layout,
        })
    }
}

impl Capture {
    /// Waits for the GPU and reads the frame back. Blocks: call it away from
    /// the UI thread.
    pub fn wait(self) -> Result<Image, CaptureError> {
        // `PollType::Wait` would hold the device's locks for the whole GPU
        // wait, stalling the UI thread's submit and present. Short
        // non-blocking polls hold them only for microseconds.
        let deadline = Instant::now() + GPU_TIMEOUT;
        let mapped = loop {
            self.device
                .poll(wgpu::PollType::Poll)
                .map_err(|e| CaptureError::Gpu(e.to_string()))?;
            match self.mapped.recv_timeout(POLL_INTERVAL) {
                Ok(result) => break result,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(e) => return Err(CaptureError::Gpu(e.to_string())),
            }
        };
        mapped.map_err(|e| CaptureError::Gpu(e.to_string()))?;
        let rgba = self.layout.to_rgba(&self.buffer.get_mapped_range(..));
        self.buffer.unmap();
        Ok(Image {
            width: self.layout.width,
            height: self.layout.height,
            rgba,
        })
    }
}

/// The GPU in use, for benchmarks to tell hardware from software rendering.
#[cfg(feature = "dev")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuInfo {
    /// The adapter's name.
    pub name: String,
    /// The kind of adapter: `integrated`, `discrete`, `virtual`, `cpu` or
    /// `other`.
    pub kind: &'static str,
}

#[cfg(feature = "dev")]
impl RenderState {
    /// The GPU in use.
    pub fn gpu_info(&self) -> GpuInfo {
        GpuInfo {
            name: self.adapter.name.clone(),
            kind: match self.adapter.device_type {
                wgpu::DeviceType::IntegratedGpu => "integrated",
                wgpu::DeviceType::DiscreteGpu => "discrete",
                wgpu::DeviceType::VirtualGpu => "virtual",
                wgpu::DeviceType::Cpu => "cpu",
                wgpu::DeviceType::Other => "other",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureError, Drawn, Layout, Target, check_size, copy_box};
    use crate::theme::unfocused_dim;
    use oso_core::frame::PixelRect;
    use wgpu::TextureFormat as F;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Option<PixelRect> {
        Some(PixelRect {
            x,
            y,
            width,
            height,
        })
    }

    #[test]
    fn no_rectangle_copies_the_whole_surface() {
        assert_eq!(copy_box(None, 30, 20), Some(([0, 0], [30, 20])));
        assert_eq!(copy_box(None, 0, 0), None);
    }

    #[test]
    fn a_rectangle_takes_every_pixel_it_touches() {
        assert_eq!(
            copy_box(rect(2.5, 3.0, 4.0, 1.25), 30, 20),
            Some(([2, 3], [5, 2]))
        );
        assert_eq!(
            copy_box(rect(10.0, 5.0, 8.0, 4.0), 30, 20),
            Some(([10, 5], [8, 4]))
        );
    }

    #[test]
    fn a_rectangle_stops_at_the_surface() {
        assert_eq!(
            copy_box(rect(-4.0, 15.0, 40.0, 10.0), 30, 20),
            Some(([0, 15], [30, 5]))
        );
    }

    #[test]
    fn a_rectangle_off_the_surface_or_empty_copies_nothing() {
        assert_eq!(copy_box(rect(30.0, 0.0, 5.0, 5.0), 30, 20), None);
        assert_eq!(copy_box(rect(-9.0, 0.0, 5.0, 5.0), 30, 20), None);
        assert_eq!(copy_box(rect(3.0, 3.0, 0.0, 5.0), 30, 20), None);
        assert_eq!(copy_box(rect(f32::NAN, 0.0, 5.0, 5.0), 30, 20), None);
    }

    #[test]
    fn a_capture_is_opaque_and_undimmed_while_unfocused_unless_asked_as_presented() {
        // The window unfocused at the default translucency, 0.4.
        let presented = 0.6;
        assert_eq!(Drawn::Opaque.alpha(presented), 1.0, "opaque");
        assert_eq!(
            unfocused_dim(Drawn::Opaque.alpha(presented)),
            0.0,
            "undimmed"
        );
        assert_eq!(Drawn::AsPresented.alpha(presented), presented);
        assert!(unfocused_dim(Drawn::AsPresented.alpha(presented)) > 0.0);
        assert_eq!(unfocused_dim(Drawn::AsPresented.alpha(1.0)), 0.0, "focused");
    }

    #[test]
    fn a_sized_target_has_its_own_size_and_the_surface_its() {
        assert_eq!(Target::Surface.size((800, 600)), (800, 600));
        assert_eq!(Target::Sized(300, 1200).size((800, 600)), (300, 1200));
    }

    #[test]
    fn a_size_the_device_cannot_make_is_refused() {
        assert!(check_size(1, 1, 8192).is_ok());
        assert!(check_size(8192, 8192, 8192).is_ok());
        for (width, height) in [(0, 10), (10, 0), (8193, 10), (10, 8193)] {
            let refused = check_size(width, height, 8192);
            assert!(
                matches!(refused, Err(CaptureError::Size { most: 8192, .. })),
                "{width} x {height}"
            );
        }
        assert_eq!(
            check_size(0, 5, 8192).unwrap_err().to_string(),
            "cannot capture at 0 x 5 pixels: each side must be 1 to 8192"
        );
    }

    #[test]
    fn a_sized_capture_is_laid_out_at_its_size() {
        let layout = Layout::new(F::Bgra8UnormSrgb, 300, 1200).unwrap();
        assert_eq!((layout.width, layout.height), (300, 1200));
        assert_eq!(layout.buffer_size(), 1280 * 1200);
    }

    #[test]
    fn rows_are_padded_to_the_copy_alignment() {
        let layout = Layout::new(F::Rgba8UnormSrgb, 3, 2).unwrap();
        assert_eq!(layout.padded_row, 256);
        assert_eq!(layout.buffer_size(), 512);
        assert_eq!(Layout::new(F::Rgba8Unorm, 64, 1).unwrap().padded_row, 256);
        assert_eq!(Layout::new(F::Rgba8Unorm, 65, 1).unwrap().padded_row, 512);
    }

    #[test]
    fn other_formats_are_refused() {
        assert_eq!(Layout::new(F::Rgba16Float, 1, 1), None);
        assert_eq!(Layout::new(F::Rgb10a2Unorm, 1, 1), None);
    }

    /// A 2x2 buffer with a pixel `[i, 10 + i, 20 + i, 255]` per position,
    /// padded as wgpu lays it out.
    fn padded_2x2(layout: Layout) -> Vec<u8> {
        let mut data = vec![0xEE; layout.buffer_size() as usize];
        for y in 0..2u8 {
            for x in 0..2u8 {
                let i = y * 2 + x;
                let at = usize::from(y) * layout.padded_row as usize + usize::from(x) * 4;
                data[at..at + 4].copy_from_slice(&[i, 10 + i, 20 + i, 255]);
            }
        }
        data
    }

    #[test]
    fn strips_padding_from_rgba() {
        let layout = Layout::new(F::Rgba8UnormSrgb, 2, 2).unwrap();
        let rgba = layout.to_rgba(&padded_2x2(layout));
        assert_eq!(
            rgba,
            [
                0, 10, 20, 255, 1, 11, 21, 255, //
                2, 12, 22, 255, 3, 13, 23, 255,
            ]
        );
    }

    #[test]
    fn swaps_bgra_to_rgba() {
        let layout = Layout::new(F::Bgra8UnormSrgb, 2, 2).unwrap();
        let rgba = layout.to_rgba(&padded_2x2(layout));
        assert_eq!(
            rgba,
            [
                20, 10, 0, 255, 21, 11, 1, 255, //
                22, 12, 2, 255, 23, 13, 3, 255,
            ]
        );
    }
}
