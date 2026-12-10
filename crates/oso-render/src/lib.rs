//! The wgpu rendering pipeline (ADR 0004).
//!
//! Must not depend on: winit or `oso`. The caller owns the window, passes it
//! in as a [`wgpu::DisplayAndWindowHandle`] and its size as plain pixels, and
//! requests redraws when told to through [`Redraw`].

mod atlas;
#[cfg(feature = "dev")]
mod capture;
mod cells;
mod grid;
mod image;
mod paint;
mod pane;
mod rows;
mod scene;
mod shape;
mod sprite;
mod text;
pub mod theme;
use atlas::RasterBudget;
#[cfg(feature = "dev")]
pub use capture::{Capture, CaptureError, GpuInfo, Image};
use paint::Painter;
pub use pane::{
    Bands, CursorStyle, Face, FlashFill, GridCell, GridColor, GridCursor, GridCursorShape, GridRow,
    GridStyle, GridView, ImageMark, ImageView, Layer, MarkedLines, Masked, Pane, PaneContent,
    PaneId, PaneImage, PaneRows, Panel, Placement, RowPicture, Rules, Shown, Span, TextMarks,
    TextView,
};
pub use sprite::{Sprite, Sprites};
use text::TextSystems;
use theme::{Theme, themes};

use std::sync::Arc;

use wgpu::CompositeAlphaMode as M;

use oso_core::frame::{FrameSize, PixelGrid};
use oso_platform::text::{CellMetrics, TextSystem};

/// New glyphs a frame rasterizes at most. Each takes tens of
/// microseconds, so a screen of new CJK text fills in over a few frames
/// instead of stalling one (ADR 0040).
const GLYPHS_PER_FRAME: usize = 64;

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

/// What to do after asking the surface for the next texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceAction {
    /// Draw and present the frame.
    Draw,
    /// Draw and present the frame, then configure the surface again.
    DrawThenReconfigure,
    /// Configure the surface again and retry the frame.
    Reconfigure,
    /// Create the surface again, configure it and retry the frame.
    Recreate,
    /// Skip this frame and retry it.
    Retry,
    /// Skip this frame. A later event requests the next one.
    Skip,
    /// Skip this frame and report an error.
    Fail,
}

/// Frames retried in a row before giving up until the next event.
const MAX_RETRIES: u8 = 3;

/// Counts one more frame that failed to draw. Returns the new count and
/// whether to request another redraw at once.
///
/// Under `ControlFlow::Wait` a retry that never succeeds would redraw as fast
/// as the event loop runs, so retries stop after `MAX_RETRIES`. The next
/// event (input, resize, visibility) starts a new attempt.
pub(crate) fn count_failed_frame(failed_frames: u8) -> (u8, bool) {
    let failed_frames = failed_frames.saturating_add(1);
    (failed_frames, failed_frames <= MAX_RETRIES)
}

/// Maps the result of `Surface::get_current_texture` to the recovery that
/// wgpu documents for it. `None` means there is no surface, because creating
/// it again failed, so it is created again.
pub(crate) fn surface_action(status: Option<&wgpu::CurrentSurfaceTexture>) -> SurfaceAction {
    use wgpu::CurrentSurfaceTexture as S;
    let Some(status) = status else {
        return SurfaceAction::Recreate;
    };
    match status {
        S::Success(_) => SurfaceAction::Draw,
        S::Suboptimal(_) => SurfaceAction::DrawThenReconfigure,
        S::Outdated => SurfaceAction::Reconfigure,
        S::Lost => SurfaceAction::Recreate,
        S::Timeout => SurfaceAction::Retry,
        // The caller is told the frame is owed once the window is visible again.
        S::Occluded => SurfaceAction::Skip,
        S::Validation => SurfaceAction::Fail,
    }
}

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
    painter: Painter,
    /// The built-in themes, and which one is drawn (ADR 0089).
    themes: Vec<Theme>,
    theme: usize,
    /// Shapes and rasterizes text; see `oso_platform::text`. A scaled line's text, an Org
    /// heading's, comes from the second, its font loaded larger (ADR 0246).
    text_system: Box<dyn TextSystem>,
    scaled_system: Box<dyn TextSystem>,
    /// Frames in a row that failed to draw; see `count_failed_frame`.
    failed_frames: u8,
    /// Frames presented so far.
    presented: u64,
    #[cfg(feature = "dev")]
    adapter: wgpu::AdapterInfo,
    /// When the last presented frame had been prepared, had its drawable and was presented,
    /// each from the frame's start, for the dev socket's timings.
    #[cfg(feature = "dev")]
    last_frame: FrameTimes,
}

/// Where a presented frame's time went, each from its start (dev builds only).
#[cfg(feature = "dev")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameTimes {
    /// The CPU work: shaping, rasterizing and building quads.
    pub prepared: std::time::Duration,
    /// The next drawable had come back from the surface, which may wait for the display.
    pub acquired: std::time::Duration,
    /// The frame was encoded, submitted and presented.
    pub presented: std::time::Duration,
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
        let themes = themes();
        let painter = Painter::new(
            &device,
            surface_format,
            width as f32,
            height as f32,
            themes[0],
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
            painter,
            themes,
            theme: 0,
            text_system,
            scaled_system: scaled,
            failed_frames: 0,
            presented: 0,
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

    /// Draws from the next frame on in the theme called `name`, one of [`theme::themes`].
    /// Nothing is shaped or rasterized again, so a switch costs one frame (ADR 0089).
    /// `None` if there is no theme of that name, and nothing changes.
    pub fn set_theme(&mut self, name: &str) -> Option<Redraw> {
        let index = self.themes.iter().position(|theme| theme.name() == name)?;
        if index == self.theme {
            return Some(Redraw::NotNeeded);
        }
        self.painter.set_theme(&self.queue, self.themes[index]);
        self.theme = index;
        Some(Redraw::Needed)
    }

    /// Where the frame's cells are on the surface, and how large a scaled line's are
    /// (ADR 0246).
    pub fn pixel_grid(&self) -> PixelGrid {
        let metrics = self.text_system.metrics();
        let scaled = self.scaled_system.metrics();
        PixelGrid::new(metrics.width, metrics.height).with_scaled(scaled.width, scaled.height)
    }

    /// The whole cells the surface holds, which the frame is laid out in.
    pub fn frame_size(&self) -> FrameSize {
        self.pixel_grid()
            .frame_size(self.config.width, self.config.height)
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

    /// Recovers from a surface that gave no texture, and asks for a redraw
    /// to retry the frame unless retries are exhausted. `window_size` is as
    /// in [`Self::render`].
    fn recover(
        &mut self,
        action: SurfaceAction,
        window_size: &dyn Fn() -> (u32, u32),
    ) -> Result<Redraw, RenderError> {
        match action {
            SurfaceAction::Reconfigure => {
                let (width, height) = window_size();
                self.configure(width, height);
            }
            SurfaceAction::Recreate => {
                // Drop the old surface first. DXGI allows one swapchain per
                // window and Vulkan fails with NATIVE_WINDOW_IN_USE, and the
                // failed configure would panic in wgpu's default error handler.
                self.surface = None;
                let surface = self
                    .instance
                    .create_surface(self.target.clone())
                    .map_err(|e| RenderError::RecreateSurface(e.to_string()))?;
                surface.configure(&self.device, &self.config);
                self.surface = Some(surface);
            }
            SurfaceAction::Retry => {}
            SurfaceAction::Fail => return Err(RenderError::SurfaceValidation),
            SurfaceAction::Skip => return Ok(Redraw::WhenVisible),
            SurfaceAction::Draw | SurfaceAction::DrawThenReconfigure => {
                return Ok(Redraw::NotNeeded);
            }
        }
        let retry;
        (self.failed_frames, retry) = count_failed_frame(self.failed_frames);
        if retry {
            Ok(Redraw::Needed)
        } else if self.failed_frames == MAX_RETRIES + 1 {
            Err(RenderError::RetriesExhausted)
        } else {
            Ok(Redraw::NotNeeded)
        }
    }

    /// Renders a single frame of `panes`.
    ///
    /// `window_size` returns the window's current size in physical pixels.
    /// It is called only when the surface must be configured again, since
    /// asking the window can be a blocking round trip (for example to the X
    /// server).
    ///
    /// Returns [`Redraw::Needed`] when glyphs were left for the next frame
    /// to rasterize.
    pub fn render(
        &mut self,
        panes: &[Pane<'_>],
        window_size: &dyn Fn() -> (u32, u32),
    ) -> Result<Redraw, RenderError> {
        // The CPU work (shaping, rasterizing, building quads) comes first,
        // so it overlaps the wait for a drawable instead of adding to it.
        let started = std::time::Instant::now();
        let mut budget = RasterBudget::new(GLYPHS_PER_FRAME);
        self.prepare_frame(panes, &mut budget, self.background_alpha);
        let prepared = started.elapsed();
        log::trace!("frame prepared in {prepared:?}");

        // Acquire the next surface texture, or recover as wgpu documents.
        let current = self
            .surface
            .as_ref()
            .map(wgpu::Surface::get_current_texture);
        let acquired = started.elapsed();
        let action = surface_action(current.as_ref());
        let output = match current {
            Some(
                wgpu::CurrentSurfaceTexture::Success(tex)
                | wgpu::CurrentSurfaceTexture::Suboptimal(tex),
            ) => tex,
            other => {
                log::debug!("no surface texture: {other:?}");
                return self.recover(action, window_size);
            }
        };
        let target = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });

        self.painter.encode(&mut encoder, &target);

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        let presented = started.elapsed();
        log::trace!("frame presented {presented:?} after it started");
        #[cfg(feature = "dev")]
        {
            self.last_frame = FrameTimes {
                prepared,
                acquired,
                presented,
            };
        }
        #[cfg(not(feature = "dev"))]
        let _ = (prepared, acquired);

        self.failed_frames = 0;
        self.presented += 1;

        // Configure only after presenting: no surface texture may be alive.
        // Only a size change is fixed here; reconfiguring with the same size
        // would cost a GPU wait on every frame without clearing the status.
        if action == SurfaceAction::DrawThenReconfigure {
            let (width, height) = window_size();
            if width != self.config.width || height != self.config.height {
                self.configure(width, height);
            }
        }

        Ok(if budget.exhausted {
            Redraw::Needed
        } else {
            Redraw::NotNeeded
        })
    }

    /// Shapes, rasterizes and uploads what one frame of `panes` draws, with at
    /// most `budget` new glyphs, its background at `alpha` (ADR 0257). Touches the queue, not
    /// the surface.
    fn prepare_frame(&mut self, panes: &[Pane<'_>], budget: &mut RasterBudget, alpha: f32) {
        let systems = TextSystems {
            base: &mut *self.text_system,
            scaled: &mut *self.scaled_system,
        };
        let gpu = (&self.device, &self.queue);
        self.painter.prepare(gpu, systems, panes, budget, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_RETRIES, SurfaceAction, alpha_mode_for, count_failed_frame, platform_backend,
        surface_action,
    };
    use wgpu::CompositeAlphaMode as M;
    use wgpu::CurrentSurfaceTexture as S;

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

    // --- Surface status mapping ---
    // `Success` and `Suboptimal` carry a texture and need a GPU to construct.

    #[test]
    fn outdated_reconfigures() {
        assert_eq!(
            surface_action(Some(&S::Outdated)),
            SurfaceAction::Reconfigure
        );
    }

    #[test]
    fn missing_surface_is_created_again() {
        assert_eq!(surface_action(None), SurfaceAction::Recreate);
    }

    #[test]
    fn lost_recreates_the_surface() {
        assert_eq!(surface_action(Some(&S::Lost)), SurfaceAction::Recreate);
    }

    #[test]
    fn timeout_retries_the_frame() {
        assert_eq!(surface_action(Some(&S::Timeout)), SurfaceAction::Retry);
    }

    #[test]
    fn occluded_skips_the_frame() {
        assert_eq!(surface_action(Some(&S::Occluded)), SurfaceAction::Skip);
    }

    #[test]
    fn validation_fails_the_frame() {
        assert_eq!(surface_action(Some(&S::Validation)), SurfaceAction::Fail);
    }

    // --- Retry limit ---

    #[test]
    fn retries_stop_after_the_limit() {
        let mut failed = 0;
        let mut retries = 0;
        for _ in 0..100 {
            let retry;
            (failed, retry) = count_failed_frame(failed);
            retries += u32::from(retry);
        }
        assert_eq!(retries, u32::from(MAX_RETRIES));
    }

    #[test]
    fn failed_frame_count_saturates() {
        assert_eq!(count_failed_frame(u8::MAX), (u8::MAX, false));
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
