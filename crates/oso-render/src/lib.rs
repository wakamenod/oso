//! The wgpu rendering pipeline (ADR 0004).
//!
//! Must not depend on: winit or `oso`. The caller owns the window, passes it
//! in as a [`wgpu::DisplayAndWindowHandle`] and its size as plain pixels, and
//! requests redraws when told to through [`Redraw`].

mod atlas;
mod capture;
mod cells;
mod grid;
mod image;
mod live;
mod paint;
mod pane;
mod rows;
mod scene;
mod shape;
mod sprite;
mod surface;
mod text;
pub mod theme;
use atlas::RasterBudget;
#[cfg(feature = "dev")]
pub use capture::GpuInfo;
pub use capture::{Capture, CaptureError, Image};
pub use live::{LiveFrames, LiveImage, NotWritten};
use paint::Painter;
pub use pane::{
    Bands, CursorStyle, DebugMark, DeviceFrame, DeviceView, Edge, EdgeChip, Face, FlashFill,
    FloatFill, GridCell, GridColor, GridCursor, GridCursorShape, GridRow, GridStyle, GridView,
    ImageMark, ImageView, InFloat, Inside, Layer, Lift, MarkedLines, Masked, Pane, PaneContent,
    PaneId, PaneImage, PaneRows, Panel, Picture, Placement, RowPicture, RowTile, Rules, Shown,
    Span, Sprites, TextMarks, TextView,
};
pub use scene::Origins;
pub use sprite::{Icon, Sprite};
pub use surface::{Acquired, Drawable};
use text::TextSystems;
use theme::{Made, Theme};

use std::sync::Arc;

use wgpu::CompositeAlphaMode as M;

use oso_core::frame::{Cards, FrameSize, PixelGrid};
use oso_platform::text::{CellMetrics, TextSystem};

/// New glyphs a frame rasterizes whatever the time, so text fills in however slow a frame is
/// (ADR 0282).
const GLYPH_FLOOR: usize = 64;

/// Past [`GLYPH_FLOOR`], a frame rasterizes new glyphs until this long after it started. Each
/// takes tens of microseconds, so a screen of new CJK text fills in over a few frames instead
/// of stalling one, and within a 10 ms refresh (ADR 0282).
const GLYPH_TIME: std::time::Duration = std::time::Duration::from_millis(5);

/// The single wgpu backend used on this OS (ADR 0003). There is no GL fallback.
///
/// These conditions match the per-target wgpu features in this crate's
/// `Cargo.toml`, so this is the only backend compiled in.
pub(crate) fn platform_backend() -> wgpu::Backends {
    if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else if cfg!(target_os = "windows") {
        wgpu::Backends::DX12
    } else {
        wgpu::Backends::VULKAN
    }
}

/// Frames retried in a row before giving up until the next event.
pub(crate) const MAX_RETRIES: u8 = 3;

/// The surface's alpha mode for a background at `alpha`, of the `modes` it offers (ADR 0257).
/// Below 1 one that is not opaque: `PostMultiplied`, Metal's, which Core Animation still reads
/// as premultiplied, else `PreMultiplied`, else `None`. At 1 `Opaque`, else the first mode.
pub(crate) fn alpha_mode_for(alpha: f32, modes: &[M]) -> Option<M> {
    if alpha < 1.0 {
        [M::PostMultiplied, M::PreMultiplied]
            .into_iter()
            .find(|mode| modes.contains(mode))
    } else {
        Some(M::Opaque)
            .filter(|mode| modes.contains(mode))
            .or(modes.first().copied())
    }
}

/// A frame that could not be drawn. None of these are fatal: the frame is
/// skipped, and the next requested frame tries again.
#[derive(Debug)]
pub enum RenderError {
    /// Acquiring the surface texture raised a validation error.
    SurfaceValidation,
    /// The surface still failed after `MAX_RETRIES` retries in a row.
    RetriesExhausted,
    /// Creating the surface again after it was lost failed.
    RecreateSurface(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SurfaceValidation => {
                f.write_str("validation error acquiring the surface texture")
            }
            Self::RetriesExhausted => write!(
                f,
                "surface did not recover after {MAX_RETRIES} retries; waiting for the next event"
            ),
            Self::RecreateSurface(e) => write!(f, "could not recreate the lost surface: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Logs the GPU and the surface's setup.
fn log_setup(info: &wgpu::AdapterInfo, config: &wgpu::SurfaceConfiguration, alphas: &[M]) {
    log::debug!(
        "wgpu backend {:?}, adapter {:?} ({:?}), present mode {:?}, frame latency {}, alpha modes {alphas:?}",
        info.backend,
        info.name,
        info.device_type,
        config.present_mode,
        config.desired_maximum_frame_latency,
    );
}

/// Whether the caller should request another frame from its window.
#[must_use = "the caller must request a redraw when one is needed"]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redraw {
    /// Request a redraw: the view changed, or a failed frame is retried.
    Needed,
    /// Draw nothing until the next event.
    NotNeeded,
    /// The window is hidden by others, so the frame was skipped: it is owed once the window
    /// is visible again.
    WhenVisible,
}

/// Manages the wgpu device, queue, and surface; issues frame draws.
///
/// A frame is a list of panes, drawn layer by layer: each layer's rectangles,
/// then its glyph quads (architecture.md, "GPU rendering").
pub struct RenderState {
    /// The window the surface draws to, kept to create the surface again
    /// after it is lost.
    target: Arc<dyn wgpu::DisplayAndWindowHandle>,
    instance: wgpu::Instance,
    /// `None` only after creating a lost surface again failed.
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// The surface's alpha modes, and the presented frames' background alpha (ADR 0257).
    alpha_modes: Vec<M>,
    background_alpha: f32,
    /// The cards the host lays its windows out as, none on the one grid (ADR 0298).
    cards: Option<Cards>,
    painter: Painter,
    /// The theme drawn in, and those made so far (ADR 0089).
    themes: Made,
    /// Shapes and rasterizes text; see `oso_platform::text`. A scaled line's text, an Org
    /// heading's, comes from the second, its font loaded larger (ADR 0246).
    text_system: Box<dyn TextSystem>,
    scaled_system: Box<dyn TextSystem>,
    /// Frames in a row that failed to draw; see `count_failed_frame`.
    failed_frames: u8,
    /// Frames presented so far.
    presented: u64,
    /// How long the last presented frame waited for its drawable.
    acquire_waited: std::time::Duration,
    #[cfg(feature = "dev")]
    adapter: wgpu::AdapterInfo,
    /// When the last presented frame had been prepared, had its drawable and was presented,
    /// each from the frame's start, for the dev socket's timings.
    #[cfg(feature = "dev")]
    last_frame: FrameTimes,
}

/// Where a presented frame's time went (dev builds only).
#[cfg(feature = "dev")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameTimes {
    /// How long the surface took to give the drawable, which may wait for the display.
    pub acquired: std::time::Duration,
    /// From the start of [`RenderState::draw`]: the CPU work, shaping, rasterizing and
    /// building quads, was done.
    pub prepared: std::time::Duration,
    /// From the start of [`RenderState::draw`]: the frame was encoded, submitted and presented.
    pub presented: std::time::Duration,
    /// Within `prepared`: how long the scene took to build, shaping and rasterizing included.
    pub scene: std::time::Duration,
    /// Rows the frame shaped, rows it drew as they were shaped before, and rows it took from
    /// the store of rows shown before (ADR 0274), none of them shaped.
    pub rows_shaped: u64,
    pub rows_reused: u64,
    pub rows_restored: u64,
    /// Glyphs the frame rasterized.
    pub glyphs_rasterized: u64,
    /// Bytes the frame wrote to the GPU: glyphs, pictures and instances.
    pub bytes_uploaded: u64,
}

impl RenderState {
    /// Sets up the GPU for `target`, whose drawable area is `width` x
    /// `height` physical pixels. Text is drawn with `text_system`, whose
    /// fonts are loaded for the window's scale factor, and a scaled line's with `scaled`, the
    /// same fonts loaded at its scale (ADR 0246).
    pub async fn new(
        target: Arc<dyn wgpu::DisplayAndWindowHandle>,
        width: u32,
        height: u32,
        text_system: Box<dyn TextSystem>,
        scaled: Box<dyn TextSystem>,
    ) -> Self {
        // 1. Create a wgpu instance for this OS's backend.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: platform_backend(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            backend_options: Default::default(),
            display: None,
        });

        // 2. Create a surface tied to the window.
        let surface = instance.create_surface(target.clone()).unwrap();

        // 3. Request a physical GPU adapter. An editor draws very little, and
        //    low power keeps dual-GPU machines on the integrated GPU.
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .unwrap();

        // 4. Request a logical device and a command queue.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await
            .unwrap();

        // 5. Configure the surface (format, dimensions, present mode, etc.).
        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        // Fifo is the only present mode every backend must support, and it
        // never tears. Frames are drawn on demand, so vsync costs nothing while
        // idle. A frame latency of 2 gives three drawables (ADR 0124): a key
        // that draws twice, its own frame and then a worker's result, leaves
        // the next key's frame a free drawable while the compositor still holds
        // the one before, where with two that frame waited, on the UI thread,
        // for up to a refresh.
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let info = adapter.get_info();
        log_setup(&info, &config, &surface_caps.alpha_modes);

        // 6. Initialize the shape and text renderers.
        let themes = Made::first();
        let painter = Painter::new(
            &device,
            surface_format,
            width as f32,
            height as f32,
            *themes.drawn(),
        );

        Self {
            target,
            instance,
            surface: Some(surface),
            device,
            queue,
            config,
            alpha_modes: surface_caps.alpha_modes,
            background_alpha: 1.0,
            cards: None,
            painter,
            themes,
            text_system,
            scaled_system: scaled,
            failed_frames: 0,
            presented: 0,
            acquire_waited: std::time::Duration::ZERO,
            #[cfg(feature = "dev")]
            adapter: info,
            #[cfg(feature = "dev")]
            last_frame: FrameTimes::default(),
        }
    }

    /// The cell grid text is drawn on, in physical pixels.
    pub fn cell_metrics(&self) -> CellMetrics {
        self.text_system.metrics()
    }

    /// Replaces the text systems, the base one and a scaled line's (ADR 0246), for example
    /// after the scale factor changed. Cached shaping and glyphs are dropped and redone on the
    /// next frame.
    pub fn set_text_system(
        &mut self,
        base: Box<dyn TextSystem>,
        scaled: Box<dyn TextSystem>,
    ) -> Redraw {
        self.text_system = base;
        self.scaled_system = scaled;
        self.painter.invalidate();
        Redraw::Needed
    }

    /// Draws from the next frame on in the theme called `name`, one of [`theme::sources`].
    /// Nothing is shaped or rasterized again, so a switch costs one frame (ADR 0089).
    /// `None` if there is no theme of that name, and nothing changes.
    pub fn set_theme(&mut self, name: &str) -> Option<Redraw> {
        if !self.themes.draw_in(name)? {
            return Some(Redraw::NotNeeded);
        }
        self.painter.set_theme(&self.queue, *self.themes.drawn());
        Some(Redraw::Needed)
    }

    /// Makes the theme called `name` ready to be drawn in, if it was not made before, so that the
    /// frame that draws in it makes none (ADR 0376). An unknown name is passed over.
    pub fn make_theme(&mut self, name: &str) {
        self.themes.make(name);
    }

    /// The theme drawn in, as [`RenderState::set_theme`] last set it: what is drawn beside a frame,
    /// as a web page's chips, is in the frame's own, and makes no theme again (ADR 0376).
    pub fn theme(&self) -> &Theme {
        self.themes.drawn()
    }

    /// Where the frame's cells are on the surface, and how large a scaled line's are
    /// (ADR 0246).
    pub fn pixel_grid(&self) -> PixelGrid {
        let metrics = self.text_system.metrics();
        let scaled = self.scaled_system.metrics();
        PixelGrid::new(metrics.width, metrics.height)
            .with_scaled(scaled.width, scaled.height)
            .with_line(metrics.height - metrics.above - metrics.below)
    }

    /// The whole cells the surface holds, which the frame is laid out in.
    pub fn frame_size(&self) -> FrameSize {
        self.pixel_grid()
            .frame_size(self.config.width, self.config.height)
    }

    /// How long the last presented frame waited for its drawable. A wait means frames were
    /// presented faster than the display showed them (ADR 0258).
    pub fn last_acquire_wait(&self) -> std::time::Duration {
        self.acquire_waited
    }

    /// The buffers of a picture that moves, whose `id` no other picture has, for the thread that
    /// writes its frames (ADR 0357). `freed` is called when one is free again, on any thread, the
    /// UI thread too: it must be short, and must not write a frame.
    ///
    /// Who waits for a free buffer, to write the last frame before a picture goes still:
    ///
    /// - `freed` must leave something that is remembered, such as a message in a channel. It may
    ///   be called while [`LiveFrames::write`] is about to say [`NotWritten::NoneFree`], before
    ///   its caller starts to wait.
    /// - The wait needs an end, after which the frame is written again. Only a frame of oso's or
    ///   a `write` takes back what the GPU is done with, so that with nothing drawn any more
    ///   `freed` is not called.
    pub fn live_frames(&self, id: u64, freed: impl Fn() + Send + Sync + 'static) -> LiveFrames {
        LiveFrames::new(&self.device, id, freed)
    }

    /// How many frames have been presented. A frame skipped because the
    /// window is hidden does not count.
    pub fn presented_frames(&self) -> u64 {
        self.presented
    }

    /// Where the last presented frame's time went (dev builds only).
    #[cfg(feature = "dev")]
    pub fn last_frame_times(&self) -> FrameTimes {
        self.last_frame
    }

    /// The size of the surface in physical pixels, as last configured.
    pub fn surface_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Draws the presented frames' background at `alpha`, clamped to 0..=1, in an alpha mode
    /// that is not opaque below 1 (ADR 0257); captures draw at 1. A surface with no such mode,
    /// as the setup's log says, stays at 1. A change of mode configures the surface again.
    pub fn set_background_alpha(&mut self, alpha: f32) -> Redraw {
        let alpha = if alpha < 1.0 { alpha.max(0.0) } else { 1.0 };
        let mode = alpha_mode_for(alpha, &self.alpha_modes);
        let Some(mode) = mode.filter(|_| alpha != self.background_alpha) else {
            return Redraw::NotNeeded;
        };
        if mode != self.config.alpha_mode {
            self.config.alpha_mode = mode;
            // A lost surface created again later takes this config, so the mode holds.
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
        }
        self.background_alpha = alpha;
        Redraw::Needed
    }

    /// Draws the frames to come under `cards`, each window's cells at the origin the frame's
    /// layout gives them, as the editor lays them out (ADR 0298); on the one grid for none.
    pub fn set_cards(&mut self, cards: Option<Cards>) -> Redraw {
        if cards == self.cards {
            return Redraw::NotNeeded;
        }
        self.cards = cards;
        Redraw::Needed
    }

    /// The presented frames' background alpha, as [`Self::set_background_alpha`] left it.
    pub fn background_alpha(&self) -> f32 {
        self.background_alpha
    }

    /// Reconfigures the surface and updates the orthographic matrix on window
    /// resize. The new size is in physical pixels.
    pub fn resize(&mut self, width: u32, height: u32) -> Redraw {
        if self.configure(width, height) {
            Redraw::Needed
        } else {
            Redraw::NotNeeded
        }
    }

    /// Configures the surface and the orthographic matrix for the given size.
    /// Returns false, and does nothing, for a zero-sized (minimized) window.
    fn configure(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
        self.painter
            .resize(&self.queue, width as f32, height as f32);
        true
    }

    /// Shapes, rasterizes and uploads what one frame of `panes` draws, at `origins` under cards, with at
    /// most `budget` new glyphs, its background at `alpha` (ADR 0257), its uploads recorded into
    /// `encoder`. Touches the queue, not the surface. Returns what it did.
    fn prepare_frame(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        (panes, origins): (&[Pane<'_>], Origins<'_>),
        budget: &mut RasterBudget,
        alpha: f32,
    ) -> paint::FrameWork {
        self.painter.place(self.cards, origins);
        let systems = TextSystems {
            base: &mut *self.text_system,
            scaled: &mut *self.scaled_system,
        };
        let gpu = (&self.device, &self.queue, encoder);
        self.painter.prepare(gpu, systems, panes, budget, alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::{alpha_mode_for, platform_backend};
    use wgpu::CompositeAlphaMode as M;

    // --- The background's alpha mode (ADR 0257) ---

    #[test]
    fn a_translucent_background_takes_post_multiplied_as_metal_offers() {
        let metal = [M::Opaque, M::PostMultiplied];
        assert_eq!(alpha_mode_for(0.6, &metal), Some(M::PostMultiplied));
        assert_eq!(alpha_mode_for(0.0, &metal), Some(M::PostMultiplied));
    }

    #[test]
    fn a_translucent_background_falls_back_to_pre_multiplied() {
        let modes = [M::Opaque, M::PreMultiplied];
        assert_eq!(alpha_mode_for(0.6, &modes), Some(M::PreMultiplied));
        let both = [M::PreMultiplied, M::PostMultiplied];
        assert_eq!(alpha_mode_for(0.6, &both), Some(M::PostMultiplied));
    }

    #[test]
    fn an_opaque_only_surface_cannot_be_translucent() {
        assert_eq!(alpha_mode_for(0.6, &[M::Opaque]), None);
        assert_eq!(alpha_mode_for(0.6, &[M::Opaque, M::Inherit]), None);
    }

    #[test]
    fn an_opaque_background_takes_opaque_or_the_first_mode() {
        assert_eq!(
            alpha_mode_for(1.0, &[M::PostMultiplied, M::Opaque]),
            Some(M::Opaque)
        );
        assert_eq!(alpha_mode_for(1.0, &[M::Inherit]), Some(M::Inherit));
    }

    // --- Backend selection ---

    #[test]
    fn exactly_one_backend_and_never_gl() {
        let backends = platform_backend();
        assert_eq!(backends.iter().count(), 1, "{backends:?}");
        assert!(!backends.contains(wgpu::Backends::GL));
    }

    #[test]
    fn only_the_platform_backend_is_compiled_in() {
        assert_eq!(
            wgpu::Instance::enabled_backend_features(),
            platform_backend()
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn macos_uses_metal() {
        assert_eq!(platform_backend(), wgpu::Backends::METAL);
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn windows_uses_dx12() {
        assert_eq!(platform_backend(), wgpu::Backends::DX12);
    }

    #[test]
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn other_systems_use_vulkan() {
        assert_eq!(platform_backend(), wgpu::Backends::VULKAN);
    }
}
