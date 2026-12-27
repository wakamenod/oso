//! Painting a frame: its [`Scene`] uploaded and recorded into one render pass,
//! with one draw per layer per pipeline (ADR 0061), and one a picture (ADR 0206). It knows no surface, so a
//! screenshot takes the same path as the window.
//!
//! Must not depend on: `capture`, winit or a font backend.

use oso_core::frame::Cards;
use oso_platform::text::TextSystem;

use crate::atlas::{AtlasGlyph, GlyphAtlas, RasterBudget};
use crate::image::ImageRenderer;
use crate::pane::{Face, Pane};
use crate::scene::{GlyphSource, Limits, Origins, RowWork, Scene};
use crate::shape::{MAX_RECTS, ShapeRenderer, Uploads};
use crate::sprite::GlyphRef;
use crate::text::{TextRenderer, TextSystems};
use crate::theme::{Theme, unfocused_dim};

/// The real atlas, with what it needs to add a glyph this frame.
struct Atlas<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    atlas: &'a mut GlyphAtlas,
    budget: &'a mut RasterBudget,
}

impl GlyphSource for Atlas<'_> {
    fn get(&mut self, system: &mut dyn TextSystem, key: GlyphRef) -> Option<AtlasGlyph> {
        self.atlas
            .get(self.device, self.queue, system, key, self.budget)
    }

    fn take_full(&mut self) -> bool {
        self.atlas.take_full()
    }

    fn clear(&mut self) {
        self.atlas.clear();
    }
}

/// What preparing one frame did, for the dev timings (ADR 0025): how long its scene took to
/// build, the rows it shaped and reused, the glyphs it rasterized and the bytes it wrote to the
/// GPU.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FrameWork {
    pub(crate) scene: std::time::Duration,
    pub(crate) rows: RowWork,
    pub(crate) glyphs: u64,
    pub(crate) bytes: u64,
}

/// The pipelines and what the frame draws with them.
pub(crate) struct Painter {
    shape: ShapeRenderer,
    image: ImageRenderer,
    text: TextRenderer,
    scene: Scene,
    /// How far the text's uniforms dim it now, as [`unfocused_dim`] gives it.
    dim: f32,
    /// The staging buffers a frame's uploads go through, kept from frame to frame.
    belt: wgpu::util::StagingBelt,
}

/// The size of each staging buffer a frame's uploads are carved from: a screen of glyphs fits
/// in one. A larger upload gets a buffer of its own, which is kept too.
const UPLOAD_CHUNK: wgpu::BufferAddress = 256 * 1024;

impl Painter {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: f32,
        height: f32,
        theme: Theme,
    ) -> Self {
        let shape = ShapeRenderer::new(device, format, width, height);
        let image = ImageRenderer::new(device, format, width, height);
        let text = TextRenderer::new(device, format, width, height, theme.text());
        let limits = Limits {
            rects: MAX_RECTS,
            quads: text.max_instances(),
        };
        let scene = Scene::new(limits, theme);
        Self {
            shape,
            image,
            text,
            scene,
            dim: 0.0,
            belt: wgpu::util::StagingBelt::new(device.clone(), UPLOAD_CHUNK),
        }
    }

    /// Updates the orthographic projection for a new surface size.
    pub(crate) fn resize(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        self.shape.resize(queue, width, height);
        self.image.resize(queue, width, height);
        self.text.resize(queue, width, height);
    }

    /// Runs `draw` for a target of `size` pixels rather than the surface's (ADR 0263): the
    /// projection set to `size` and the peeks' shaped rows in place of the window's. Both are
    /// put back after, the projection to the surface's `surface`. The glyph atlas is shared.
    ///
    /// `draw` must submit what it records: the projection is a write to the queue, so a submit
    /// after it is put back would draw at the surface's size.
    pub(crate) fn sized<R>(
        &mut self,
        queue: &wgpu::Queue,
        (width, height): (u32, u32),
        surface: (u32, u32),
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.resize(queue, width as f32, height as f32);
        self.scene.swap_rows();
        let drawn = draw(self);
        self.scene.swap_rows();
        self.resize(queue, surface.0 as f32, surface.1 as f32);
        drawn
    }

    /// Draws from the next frame on in `theme` (ADR 0089). Shaped rows and glyphs stay.
    pub(crate) fn set_theme(&mut self, queue: &wgpu::Queue, theme: Theme) {
        self.text.set_look(queue, theme.text(), self.dim);
        self.scene.set_theme(theme);
    }

    /// Places the next frames' panes at the windows' `origins` under `cards` (ADR 0298).
    pub(crate) fn place(&mut self, cards: Option<Cards>, origins: Origins<'_>) {
        self.scene.place(cards, origins);
    }

    /// Drops cached shaping and glyphs, for when the font changes.
    pub(crate) fn invalidate(&mut self) {
        self.text.atlas.clear();
        self.scene.invalidate();
    }

    /// Shapes, rasterizes and uploads what one frame of `panes` draws, with at
    /// most `budget` new glyphs, a scaled line's rows with the scaled text system (ADR 0246).
    /// `alpha` is the background's, which [`Self::encode`] clears at, and the text is dimmed by
    /// it (ADR 0257, ADR 0260). The uploads are recorded into `encoder`, which must be submitted
    /// before [`Self::recall`] is called, and always: the pictures' textures count as written
    /// from here on. Returns what it did.
    pub(crate) fn prepare(
        &mut self,
        (device, queue, encoder): (&wgpu::Device, &wgpu::Queue, &mut wgpu::CommandEncoder),
        mut systems: TextSystems<'_>,
        panes: &[Pane<'_>],
        budget: &mut RasterBudget,
        alpha: f32,
    ) -> FrameWork {
        self.scene.set_default_alpha(alpha);
        let dim = unfocused_dim(alpha);
        if dim != self.dim {
            self.dim = dim;
            self.text.set_look(queue, self.scene.theme().text(), dim);
        }
        let rasterized = self.text.atlas.rasterized();
        let started = std::time::Instant::now();
        let mut atlas = Atlas {
            device,
            queue,
            atlas: &mut self.text.atlas,
            budget,
        };
        self.scene.build(panes, &mut systems, &mut atlas);
        let scene = started.elapsed();
        let glyphs = self.text.atlas.rasterized() - rasterized;
        let rows = self.scene.row_work();
        if glyphs > 0 || rows.shaped > 0 {
            log::debug!(
                "shaped {} rows and rasterized {glyphs} glyphs in {scene:?}",
                rows.shaped
            );
        }
        let mut uploads = Uploads {
            encoder,
            belt: &mut self.belt,
        };
        let to = (queue, &mut uploads);
        let mut bytes = self.text.prepare(device, to, self.scene.quads());
        let to = (queue, &mut uploads);
        bytes += self.image.prepare(device, to, self.scene.images());
        let shapes = (self.scene.rounded(), self.scene.waves());
        bytes += (self.shape).prepare(device, &mut uploads, self.scene.rects(), shapes);
        self.belt.finish();
        FrameWork {
            scene,
            rows,
            glyphs,
            bytes,
        }
    }

    /// Takes back the staging buffers of the frames submitted, once the GPU has copied out of
    /// them. Call it after the encoder given to [`Self::prepare`] is submitted.
    pub(crate) fn recall(&mut self) {
        self.belt.recall();
    }

    /// Records the prepared frame into `view`, its background at the alpha it was prepared at:
    /// below 1 only for a presented frame while the window is unfocused (ADR 0257).
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let alpha = self.scene.default_alpha();
        let wgpu::Color { r, g, b, a } =
            clear_color(self.scene.theme().background(Face::Text), alpha);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Panes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Clear with the editor background color, premultiplied.
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        for layer in self.scene.layers() {
            self.shape.render(&mut pass, layer.rects.clone());
            self.shape.render_waves(&mut pass, layer.waves.clone());
            self.shape.render_rounded(&mut pass, layer.rounded.clone());
            self.image.render(&mut pass, layer.images.clone());
            self.text.render(&mut pass, layer.quads.clone());
        }
    }
}

/// The clear's colour: `background` with its alpha times `alpha`, premultiplied, as Core
/// Animation composites a layer that is not opaque (ADR 0257). The values are linear, as the
/// surface's format is sRGB. At `alpha` 1 an opaque background is unchanged.
fn clear_color(background: [f32; 4], alpha: f32) -> wgpu::Color {
    let [r, g, b, own] = background.map(f64::from);
    let a = own * f64::from(alpha.clamp(0.0, 1.0));
    wgpu::Color {
        r: r * a,
        g: g * a,
        b: b * a,
        a,
    }
}

#[cfg(test)]
mod samples;

#[cfg(test)]
mod tests {
    //! The same frames on a real GPU, in real pixels. Run with `just pixel-tests`:
    //! the rest of the crate's tests need no GPU. The glyphs come from a fake text
    //! system, so these assert the same on an OS with no text backend.

    use super::*;
    use crate::pane::{Bands, FloatFill, Layer, Lift, PaneContent, PaneId, PaneRows, Panel, Span};
    use crate::theme::TextGamma;
    use oso_core::frame::CellRect;
    use oso_platform::text::{
        CellMetrics, FontId, FontRequest, FontStyle, GlyphBitmap, GlyphFormat, GlyphId, GlyphKey,
        NullTextSystem, ShapedGlyph,
    };

    /// The request of a text system that draws nothing.
    const NO_FONT: FontRequest<'static> = FontRequest {
        families: &[],
        size_pt: 12.0,
        line_height: None,
        ligatures: false,
    };

    mod images;
    mod inactive;
    mod lift;
    mod live;
    mod rules;
    mod sized;
    mod translucent;

    const WIDTH: u32 = 128;
    const HEIGHT: u32 = 128;

    /// One glyph per character. Its bitmap fills its cell, 6 px above it and
    /// 8 px below it, past the bands of ADR 0052 on both sides, at the coverage it holds.
    struct Blocks(u8);

    impl TextSystem for Blocks {
        fn metrics(&self) -> CellMetrics {
            CellMetrics {
                width: 10.0,
                height: 20.0,
                ascent: 16.0,
                descent: 4.0,
                above: 0.0,
                below: 0.0,
            }
        }

        fn shape(&mut self, text: &str, _style: FontStyle, out: &mut Vec<ShapedGlyph>) {
            out.clear();
            for (i, (byte, _)) in text.char_indices().enumerate() {
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(0),
                        glyph: GlyphId(1),
                    },
                    cluster: byte as u32,
                    x: i as f32 * 10.0,
                    y: 0.0,
                    advance: 10.0,
                });
            }
        }

        fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
            Some(GlyphBitmap {
                width: 10,
                height: 34,
                left: 0,
                top: 22,
                format: GlyphFormat::Coverage,
                data: vec![self.0; 340],
            })
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    /// Draws `panes` on a real device, and gives back RGBA pixels.
    fn draw(panes: &[Pane<'_>]) -> Vec<u8> {
        draw_in(panes, 255, theme())
    }

    /// `dusk`: on its grey, a shadow and a hairline show in 8-bit linear pixels, where on
    /// a near-black they round to nothing.
    fn theme() -> Theme {
        let themes = crate::theme::themes();
        *themes.iter().find(|theme| theme.name() == "dusk").unwrap()
    }

    /// Draws `panes` in `theme`, with glyphs of `coverage`.
    fn draw_in(panes: &[Pane<'_>], coverage: u8, theme: Theme) -> Vec<u8> {
        let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
        render(panes, &mut Blocks(coverage), theme, target)
    }

    /// The one device every test draws on, made by the first test that asks.
    ///
    /// The tests run on threads of their own. Were each to make its own instance, the
    /// Vulkan loader (1.4.341, as on Ubuntu 26.04) would load every installed driver for
    /// each and unload those without a device in `vkEnumeratePhysicalDevices`, while the
    /// other tests call into it: that crashed the test binary now and then.
    fn gpu() -> &'static (wgpu::Device, wgpu::Queue) {
        #[expect(
            clippy::disallowed_types,
            reason = "one device for the whole test binary: a device per test thread crashes the Vulkan loader (ADR 0038)"
        )]
        static GPU: std::sync::OnceLock<(wgpu::Device, wgpu::Queue)> = std::sync::OnceLock::new();
        GPU.get_or_init(another_gpu)
    }

    /// A device of its own, for a test that loses it. Only where a second one is safe; see
    /// [`gpu`].
    fn another_gpu() -> (wgpu::Device, wgpu::Queue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            backend_options: Default::default(),
            display: None,
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("this test needs a GPU");
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap()
    }

    /// Draws `panes` in `theme` with the glyphs of `system`, on a real device, into a texture
    /// of `width` by `height` in `format`, and gives back its RGBA pixels.
    pub(super) fn render(
        panes: &[Pane<'_>],
        system: &mut dyn TextSystem,
        theme: Theme,
        target: (u32, u32, wgpu::TextureFormat),
    ) -> Vec<u8> {
        render_at(panes, system, theme, target, 1.0)
    }

    /// As [`render`], with the background at `alpha` (ADR 0257).
    fn render_at(
        panes: &[Pane<'_>],
        system: &mut dyn TextSystem,
        theme: Theme,
        (width, height, format): (u32, u32, wgpu::TextureFormat),
        alpha: f32,
    ) -> Vec<u8> {
        let (device, _) = gpu();
        let mut painter = Painter::new(device, format, width as f32, height as f32, theme);
        render_with(&mut painter, panes, system, (width, height, format), alpha)
    }

    /// As [`render_at`], with `painter`, which keeps what earlier frames left in it.
    fn render_with(
        painter: &mut Painter,
        panes: &[Pane<'_>],
        system: &mut dyn TextSystem,
        (width, height, format): (u32, u32, wgpu::TextureFormat),
        alpha: f32,
    ) -> Vec<u8> {
        let (device, queue) = gpu();
        // One encoder takes every frame's uploads: the last frame's are copied last.
        let mut encoder = device.create_command_encoder(&Default::default());
        // Frames until every glyph is rasterized, as the app draws them.
        for _ in 0..64 {
            let mut budget = RasterBudget::new(64);
            // No row is scaled here: the scaled system draws nothing.
            let systems = TextSystems {
                base: &mut *system,
                scaled: &mut NullTextSystem::new(&NO_FONT, 1.0),
            };
            let gpu = (device, queue, &mut encoder);
            painter.prepare(gpu, systems, panes, &mut budget, alpha);
            if !budget.exhausted {
                break;
            }
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let bytes_per_row = 4 * width.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT / 4);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(bytes_per_row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        painter.encode(&mut encoder, &view);
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        queue.submit(std::iter::once(encoder.finish()));
        painter.recall();
        buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = buffer.get_mapped_range(..);
        mapped
            .chunks_exact(bytes_per_row as usize)
            .flat_map(|row| row[..width as usize * 4].iter().copied())
            .collect()
    }

    fn red(pixels: &[u8], x: u32, y: u32) -> u8 {
        pixels[((y * WIDTH + x) * 4) as usize]
    }

    /// The red of a color drawn to an 8-bit surface.
    fn eight_bit(color: [f32; 4]) -> i32 {
        (color[0] * 255.0).round() as i32
    }

    fn assert_is(pixels: &[u8], (x, y): (u32, u32), color: [f32; 4], what: &str) {
        let (got, want) = (i32::from(red(pixels, x, y)), eight_bit(color));
        assert!(
            (got - want).abs() <= 1,
            "{what} at ({x}, {y}): {got}, not {want}"
        );
    }

    fn pane<'a>(
        id: u32,
        (row, column, rows, columns): (usize, usize, usize, usize),
        layer: u8,
        background: Option<Face>,
        lines: &'a [&'a [Span<'a>]],
    ) -> Pane<'a> {
        Pane {
            id: PaneId(id),
            region: CellRect {
                row,
                column,
                rows,
                columns,
            },
            layer: Layer(layer),
            origin: None,
            background,
            panel: None,
            bands: Bands::NONE,
            rules: crate::pane::Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(lines),
            dim: 0.0,
            lift: Lift::NONE,
        }
    }

    const INK: fn() -> [f32; 4] = || theme().foreground(Face::Text);
    const PAPER: fn() -> [f32; 4] = || theme().background(Face::Text);

    fn alpha(pixels: &[u8], x: u32, y: u32) -> u8 {
        pixels[((y * WIDTH + x) * 4 + 3) as usize]
    }

    // --- A translucent background (ADR 0257) ---

    #[test]
    fn the_clear_is_the_background_premultiplied_at_the_alpha() {
        let paper = [0.5, 0.25, 0.125, 1.0];
        let clear = clear_color(paper, 0.6);
        let close = |got: f64, want: f64| (got - want).abs() < 1e-6;
        assert!(close(clear.r, 0.3), "{clear:?}");
        assert!(close(clear.g, 0.15), "{clear:?}");
        assert!(close(clear.b, 0.075), "{clear:?}");
        assert!(close(clear.a, 0.6), "{clear:?}");
    }

    #[test]
    fn at_alpha_one_the_clear_is_the_background_as_before() {
        let paper = [0.5, 0.25, 0.125, 1.0];
        let clear = clear_color(paper, 1.0);
        assert_eq!([clear.r, clear.g, clear.b, clear.a], paper.map(f64::from));
        // Out of range is clamped.
        assert_eq!(clear_color(paper, 1.5), clear);
        assert_eq!(clear_color(paper, -1.0).a, 0.0);
    }

    /// A pane of text with no fill, on the clear, and one filled in the region's face.
    fn text_and_region<'a>(lines: &'a [&'a [Span<'a>]]) -> [Pane<'a>; 2] {
        [
            pane(0, (1, 1, 1, 4), 0, None, lines),
            pane(1, (3, 1, 1, 4), 0, Some(Face::Region), &[]),
        ]
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_translucent_background_reads_back_premultiplied() {
        let pixels = render_at(
            &[],
            &mut Blocks(255),
            theme(),
            (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm),
            0.6,
        );
        let paper = PAPER();
        for (x, y) in [(0, 0), (64, 64), (127, 127)] {
            let a = i32::from(alpha(&pixels, x, y));
            assert!((a - 153).abs() <= 1, "alpha at ({x}, {y}): {a}");
            let want = eight_bit([paper[0] * 0.6, 0.0, 0.0, 1.0]);
            let got = i32::from(red(&pixels, x, y));
            assert!(
                (got - want).abs() <= 1,
                "red at ({x}, {y}): {got}, not {want}"
            );
        }
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn glyphs_and_fills_of_their_own_stay_opaque_and_glyphs_dim_on_a_translucent_background() {
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
        let pixels = render_at(
            &text_and_region(&lines),
            &mut Blocks(255),
            theme(),
            target,
            0.6,
        );
        assert_eq!(alpha(&pixels, 22, 38), 255, "a glyph's core");
        let dimmed = crate::theme::unfocused_ink(INK(), PAPER(), unfocused_dim(0.6));
        assert_is(&pixels, (22, 38), dimmed, "a glyph's core, dimmed");
        assert_eq!(alpha(&pixels, 22, 78), 255, "the region's fill");
        let a = i32::from(alpha(&pixels, 52, 38));
        assert!((a - 153).abs() <= 1, "the background past the glyphs: {a}");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn at_alpha_one_every_pixel_is_opaque_as_captures_draw() {
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let target = (WIDTH, HEIGHT, wgpu::TextureFormat::Rgba8Unorm);
        let pixels = render_at(
            &text_and_region(&lines),
            &mut Blocks(255),
            theme(),
            target,
            1.0,
        );
        assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
        assert_is(&pixels, (22, 38), INK(), "a glyph's core, undimmed");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn an_opaque_pane_in_front_hides_the_text_under_it() {
        let text = [Span {
            text: "xxxxxxxxxx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 4] = [&text, &text, &text, &text];
        // The grid starts at (8, 8) with cells of 10 x 20 px. A pane over rows
        // 1 and 2, columns 2 to 5, listed before the text it covers.
        let panes = [
            pane(1, (1, 2, 2, 4), 1, Some(Face::Text), &[]),
            pane(0, (0, 0, 4, 10), 0, None, &lines),
        ];
        let pixels = draw(&panes);
        assert_is(&pixels, (12, 18), INK(), "text beside the pane");
        assert_is(&pixels, (72, 38), INK(), "text beside the pane");
        assert_is(&pixels, (12, 38), INK(), "text on the row of the pane");
        assert_is(&pixels, (32, 38), PAPER(), "text under the pane");
        assert_is(&pixels, (67, 67), PAPER(), "the pane's last pixel");
        assert_is(&pixels, (68, 67), INK(), "the first pixel past it");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn text_at_half_coverage_looks_as_blended_in_srgb() {
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let panes = [pane(0, (1, 1, 1, 4), 0, Some(Face::Text), &lines)];
        let gamma = TextGamma { strength: 1.0 };
        let pixels = draw_in(&panes, 128, theme().with_text(gamma));
        let (ink, paper) = (INK(), PAPER());
        let coverage = 128.0 / 255.0;
        let a = crate::theme::corrected_coverage(
            coverage,
            crate::theme::luminance(ink),
            crate::theme::luminance(paper),
            gamma,
        );
        let want = a * ink[0] + (1.0 - a) * paper[0];
        assert_is(
            &pixels,
            (22, 38),
            [want, 0.0, 0.0, 1.0],
            "a glyph at half coverage",
        );
        // Lighter than blending in linear light, which the theme corrects.
        let linear = coverage * ink[0] + (1.0 - coverage) * paper[0];
        assert!(f32::from(red(&pixels, 22, 38)) < linear * 255.0 - 20.0);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_panes_text_goes_over_its_own_background() {
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let panes = [pane(0, (1, 1, 1, 4), 0, Some(Face::Boxed), &lines)];
        let pixels = draw(&panes);
        assert_is(&pixels, (22, 38), INK(), "a glyph on the background");
        let fill = theme().background(Face::Boxed);
        assert_is(&pixels, (52, 38), fill, "the background past the glyphs");
        assert_is(&pixels, (58, 67), PAPER(), "below the pane");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn both_layers_draw_their_own_ranges() {
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        // Built front to back, the back layer's rectangles and quads start past
        // the front's in the buffers. The front pane is on rows 1 and 2.
        let panes = [
            pane(0, (0, 0, 4, 10), 0, Some(Face::Boxed), &lines),
            pane(1, (1, 1, 2, 4), 1, Some(Face::Text), &lines),
        ];
        let pixels = draw(&panes);
        let fill = theme().background(Face::Boxed);
        assert_is(&pixels, (12, 18), INK(), "the back pane's text");
        assert_is(&pixels, (52, 18), fill, "the back pane's background");
        assert_is(&pixels, (22, 38), INK(), "the front pane's text");
        assert_is(&pixels, (52, 38), PAPER(), "the front pane's background");
        assert_is(
            &pixels,
            (72, 38),
            fill,
            "the back pane beside the front one",
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_frames_top_row_keeps_its_band_and_no_more() {
        let word = [Span {
            text: "x",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let panes = [pane(0, (0, 0, 1, 4), 0, None, &lines)];
        let pixels = draw(&panes);
        // Row 0 starts at y 8, the band at y 4 and the bitmap at y 2.
        assert_is(&pixels, (12, 4), INK(), "the band in the top margin");
        assert_is(&pixels, (12, 3), PAPER(), "the bitmap above the band");
        assert_is(&pixels, (7, 12), PAPER(), "the left margin");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_glyph_stays_in_its_pane() {
        let word = [Span {
            text: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        // Row 1 of the frame, 4 columns: x 8..48 and y 28..48.
        let panes = [pane(0, (1, 0, 1, 4), 0, None, &lines)];
        let pixels = draw(&panes);
        assert_is(&pixels, (8, 28), INK(), "the first pixel in the pane");
        assert_is(&pixels, (47, 47), INK(), "the last pixel in the pane");
        assert_is(&pixels, (7, 38), PAPER(), "the left margin");
        assert_is(&pixels, (48, 38), PAPER(), "past the right edge");
        assert_is(&pixels, (20, 27), INK(), "the band above a tiled row");
        assert_is(&pixels, (20, 23), PAPER(), "above the band");
        assert_is(&pixels, (20, 48), PAPER(), "below the pane");

        let panes = [pane(0, (1, 0, 2, 4), 0, None, &lines)];
        let pixels = draw(&panes);
        assert_is(&pixels, (20, 28), INK(), "the first row of a taller pane");
        assert_is(&pixels, (20, 27), PAPER(), "above a taller pane");

        let panes = [pane(0, (1, 0, 1, 4), 1, None, &lines)];
        let pixels = draw(&panes);
        assert_is(&pixels, (20, 27), PAPER(), "above a row in a higher layer");
    }

    /// After new fonts, a painter that drew at another size draws what a new one does: none of
    /// the old size's glyphs, box shapes or shaped rows is left (ADR 0324).
    #[test]
    #[ignore = "needs a GPU"]
    fn a_new_size_leaves_nothing_of_the_old_one() {
        let word = [Span {
            text: "gjpq ÅÇ ┌─┐",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let panes = [pane(0, (0, 0, 1, 11), 0, None, &lines)];
        let target = (400, 100, wgpu::TextureFormat::Rgba8UnormSrgb);
        let load = |size_pt, line_height| {
            let request = FontRequest {
                families: &["Menlo"],
                size_pt,
                line_height,
                ligatures: false,
            };
            oso_platform::text::load(&request, 2.0).ok()
        };
        let sizes = [(13.0, None), (20.0, Some(1.5)), (8.0, None), (13.0, None)];
        let (device, _) = gpu();
        let mut painter = Painter::new(device, target.2, 400.0, 100.0, theme());
        let mut drawn = Vec::new();
        for (size, line_height) in sizes {
            let Some(mut system) = load(size, line_height) else {
                return;
            };
            painter.invalidate();
            let kept = render_with(&mut painter, &panes, &mut *system, target, 1.0);
            let fresh = render(&panes, &mut *system, theme(), target);
            assert!(kept == fresh, "{size} pt after another size");
            drawn.push(kept);
        }
        assert!(drawn[0] == drawn[3] && drawn[0] != drawn[1] && drawn[0] != drawn[2]);
    }

    /// A float's panel over rows 0 to 2 and columns 2 to 7, x 28..88 and y 0..68, with a
    /// field on row 1 and a key on row 2, in a pane of `rows` rows from the top. A point
    /// is 20 / 16 px.
    fn panel(rows: usize) -> Vec<u8> {
        let keys = [(
            CellRect {
                row: 2,
                column: 5,
                rows: 1,
                columns: 3,
            },
            Face::Key,
        )];
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: CellRect {
                    row: 0,
                    column: 2,
                    rows: 3,
                    columns: 6,
                },
                field: Some(CellRect {
                    row: 1,
                    column: 3,
                    rows: 1,
                    columns: 4,
                }),
                field_room: CellRect {
                    row: 0,
                    column: 2,
                    rows: 3,
                    columns: 6,
                },
                keys: &keys,
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, (0, 0, rows, 12), 16, None, &[])
        }];
        draw(&panes)
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_panel_hangs_from_the_top_with_its_bottom_corners_rounded() {
        let pixels = panel(6);
        let fill = theme().panel().prompt;
        assert_is(&pixels, (28, 0), fill, "the square top corner");
        assert_is(&pixels, (29, 38), fill, "the panel's left edge");
        assert_is(&pixels, (58, 66), fill, "the panel's bottom edge");
        let corner = i32::from(red(&pixels, 28, 67));
        assert!(
            corner < eight_bit(fill) - 2,
            "outside the rounded corner: {corner}"
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_panels_shadow_darkens_below_it_and_fades() {
        let pixels = panel(6);
        let paper = eight_bit(PAPER());
        let at = |y| i32::from(red(&pixels, 58, y));
        let (near, far) = (at(72), at(120));
        assert!(near < far && far <= paper, "{near} then {far}, on {paper}");
        assert!(
            paper - near >= 3,
            "the shadow shows below the panel: {near}"
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_panels_shadow_stays_in_its_pane() {
        // The pane is rows 0 to 3, y 0..88: 20 px below the panel, less than its shadow
        // reaches, so the shadow shrinks to end before the pane's edge.
        let pixels = panel(4);
        let paper = eight_bit(PAPER());
        assert!(
            i32::from(red(&pixels, 58, 70)) < paper,
            "just below the panel"
        );
        assert_is(
            &pixels,
            (58, 87),
            PAPER(),
            "faded out at the pane's last pixel",
        );
        assert_is(&pixels, (58, 88), PAPER(), "the first row past the pane");
        assert_is(&pixels, (4, 40), PAPER(), "the left margin");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_field_has_its_outline_around_the_texts_background() {
        // Its cells are x 38..78 and y 28..48; it reaches 6 points across and 4 down and
        // up, rounded: 8 and 5 px.
        let pixels = panel(6);
        assert_is(
            &pixels,
            (58, 38),
            theme().background(Face::Field),
            "inside the field",
        );
        assert_is(
            &pixels,
            (58, 23),
            theme().foreground(Face::Field),
            "its top outline",
        );
        assert_is(&pixels, (58, 22), theme().panel().prompt, "above it");
        assert_is(
            &pixels,
            (30, 38),
            theme().foreground(Face::Field),
            "its left outline",
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_selected_candidate_is_a_band_on_its_row_inside_the_panel() {
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: CellRect {
                    row: 0,
                    column: 1,
                    rows: 5,
                    columns: 10,
                },
                field: None,
                field_room: CellRect {
                    row: 0,
                    column: 0,
                    rows: 0,
                    columns: 0,
                },
                keys: &[],
                marked: None,
                selected: Some(CellRect {
                    row: 3,
                    column: 2,
                    rows: 1,
                    columns: 8,
                }),
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, (0, 0, 6, 12), 16, None, &[])
        }];
        let pixels = draw(&panes);
        // The row's cells are x 28..108 and y 68..88, more than 6 points inside the panel:
        // the band keeps to them (ADR 0299).
        let selected = theme().background(Face::CompletionSelected);
        assert_is(&pixels, (60, 78), selected, "on the row");
        assert_is(&pixels, (30, 78), selected, "the row's left cell");
        assert_is(
            &pixels,
            (24, 78),
            theme().panel().prompt,
            "left of the row, inside the panel",
        );
        assert_is(&pixels, (60, 66), theme().panel().prompt, "the row above");
        assert_is(&pixels, (60, 90), theme().panel().prompt, "the row below");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_key_is_a_chip_inside_its_cells() {
        // Its cells are x 58..88 and y 48..68, inset 1 px across and 3 px at the top, below the
        // field's reach. It ends where the font's line does, under its letters' tails.
        let pixels = panel(6);
        assert_is(&pixels, (73, 60), theme().background(Face::Key), "the chip");
        assert_is(
            &pixels,
            (73, 66),
            theme().background(Face::Key),
            "under a tail",
        );
        assert_is(
            &pixels,
            (58, 60),
            theme().panel().prompt,
            "left of the chip",
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn only_the_answers_row_keeps_a_band_in_the_gap_above_it() {
        // A label on row 0 and an answer on row 2, with the gap between them, y 28..48, as a
        // float gives them their bands. Each glyph reaches 8 px below its cell and 6 above.
        let word = [Span {
            text: "xx",
            face: Face::Text,
        }];
        let lines: [&[Span<'_>]; 1] = [&word];
        let label = pane(0, (0, 2, 1, 6), 17, None, &lines);
        let answer = Pane {
            rows: PaneRows::Grid,
            bands: Bands {
                above: true,
                below: false,
            },
            ..pane(1, (2, 2, 1, 6), 17, None, &lines)
        };
        let pixels = draw(&[label, answer]);
        assert_is(&pixels, (32, 27), INK(), "the label's own row");
        assert_is(
            &pixels,
            (32, 29),
            PAPER(),
            "the label's marks stop at its row",
        );
        assert_is(&pixels, (32, 40), PAPER(), "the middle of the gap");
        assert_is(&pixels, (32, 45), INK(), "the answer's band in the gap");
        assert_is(&pixels, (32, 43), PAPER(), "above the answer's band");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_box_narrower_than_its_corners_never_lightens_what_is_around_it() {
        // A panel one column wide, x 28..38, with corners of 10 px: wider than half of it.
        let panes = [Pane {
            rows: PaneRows::Grid,
            panel: Some(Panel {
                cells: CellRect {
                    row: 0,
                    column: 2,
                    rows: 3,
                    columns: 1,
                },
                field: None,
                field_room: CellRect {
                    row: 0,
                    column: 0,
                    rows: 0,
                    columns: 0,
                },
                keys: &[],
                marked: None,
                selected: None,
                fill: FloatFill::Prompt,
                edge: Face::FloatEdge,
                chips: &[],
                inside: crate::pane::Inside::NONE,
            }),
            ..pane(0, (0, 0, 6, 12), 16, None, &[])
        }];
        let pixels = draw(&panes);
        let paper = eight_bit(PAPER());
        for (x, y) in [(33, 75), (33, 100), (20, 40), (45, 40), (60, 90)] {
            let got = i32::from(red(&pixels, x, y));
            assert!(got <= paper, "({x}, {y}): {got}, lighter than {paper}");
        }
        assert_is(
            &pixels,
            (33, 30),
            theme().panel().prompt,
            "the panel itself",
        );
        let below = i32::from(red(&pixels, 33, 72));
        assert!(below < paper, "its shadow still shows below it: {below}");
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_labels_cells_show_nothing_of_the_rows_beside_it() {
        use crate::pane::{CursorStyle, TextView};
        use oso_core::buffer::Buffer;
        use oso_core::display_map::DisplayPoint;
        use oso_core::window::{Screen, ViewSize, ViewTop};

        // Each glyph reaches past its row, as stacked marks do: 4 px into the row above and
        // 2 px into the row below.
        let buffer = Buffer::from_text("t", "xxxx\nxxxx\nxxxx");
        let mut screen = Screen::default();
        screen.show_lines(
            &buffer.display(),
            ViewTop::default(),
            ViewSize::new(3, 6),
            20,
        );
        // On row 1, columns 0 and 1, x 8..28 and y 28..48. The space draws no key.
        let label = (
            CellRect {
                row: 1,
                column: 0,
                rows: 1,
                columns: 2,
            },
            Span {
                text: "a ",
                face: Face::JumpLabel,
            },
        );
        let labels = [label];
        let panes = [Pane {
            rows: PaneRows::Grid,
            content: PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: oso_core::editor::Editor::default().window().buffer(),
                revision: 1,
                screen: &screen,
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::Box,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &labels,
                whitespace: false,
                flash: None,
                highlights: None,
                marks: crate::pane::TextMarks::NONE,
                styled: false,
                bold: false,
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            }),
            ..pane(0, (0, 0, 3, 6), 0, Some(Face::Text), &[])
        }];
        let pixels = draw(&panes);
        let fill = theme().background(Face::JumpLabel);
        assert_is(&pixels, (22, 27), INK(), "the row above, beside the label");
        assert_is(
            &pixels,
            (22, 28),
            fill,
            "the label's top, where the row above reaches",
        );
        assert_is(
            &pixels,
            (22, 47),
            fill,
            "its bottom, where the row below reaches",
        );
        assert_is(&pixels, (22, 48), INK(), "the row below");
        let key = theme().foreground(Face::JumpLabel);
        assert_is(&pixels, (12, 28), key, "the key, over the row above");
        assert_is(&pixels, (12, 47), key, "the key, over the row below");
        assert_is(
            &pixels,
            (32, 47),
            INK(),
            "the row below reaches up past the label",
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn a_wave_swings_along_the_bottom_of_its_cells_and_draws_nothing_above_its_band() {
        use crate::pane::{CursorStyle, TextView};
        use oso_core::buffer::Buffer;
        use oso_core::display_map::DisplayPoint;
        use oso_core::window::{Screen, ViewSize, ViewTop};

        // No text, so only the wave is drawn: under columns 0 to 7 of row 0, x 8..88, its band
        // y 25..28.
        let buffer = Buffer::from_text("t", "");
        let mut screen = Screen::default();
        screen.show_lines(
            &buffer.display(),
            ViewTop::default(),
            ViewSize::new(1, 10),
            20,
        );
        let cells = [CellRect {
            row: 0,
            column: 0,
            rows: 1,
            columns: 8,
        }];
        let underlines = [(Face::DiagnosticError, &cells[..])];
        let panes = [Pane {
            rows: PaneRows::Grid,
            content: PaneContent::Text(TextView {
                display: buffer.display(),
                buffer: oso_core::editor::Editor::default().window().buffer(),
                revision: 1,
                screen: &screen,
                cursor: DisplayPoint::new(1000, 0),
                cursor_style: CursorStyle::None,
                others: &[],
                preedit: None,
                fills: &[],
                labels: &[],
                whitespace: false,
                flash: None,
                highlights: None,
                styled: false,
                bold: false,
                marks: crate::pane::TextMarks {
                    underlines: &underlines,
                    ..crate::pane::TextMarks::NONE
                },
                sprites: Default::default(),
                pictures: &[],
                secret: false,
                looks: &[],
            }),
            ..pane(0, (0, 0, 1, 10), 0, Some(Face::Text), &[])
        }];
        let pixels = draw(&panes);
        let (ink, paper) = (
            eight_bit(theme().foreground(Face::DiagnosticError)),
            eight_bit(PAPER()),
        );
        let inked = |x: u32, y: u32| {
            (i32::from(red(&pixels, x, y)) - paper).abs() * 3 > (ink - paper).abs()
        };
        let mut lowest = Vec::new();
        for x in 9..87 {
            let rows: Vec<u32> = (25..28).filter(|&y| inked(x, y)).collect();
            assert!(!rows.is_empty(), "the line at x {x}");
            lowest.push(*rows.last().unwrap());
            for y in (8..24).chain(29..40) {
                assert!(!inked(x, y), "nothing at ({x}, {y}), outside the band");
            }
        }
        for x in [7, 89] {
            assert!(
                (25..28).all(|y| !inked(x, y)),
                "nothing past its cells at x {x}"
            );
        }
        assert!(
            lowest.iter().any(|&y| y != lowest[0]),
            "it swings: {lowest:?}"
        );
    }
}
