//! The agent channel's `picture` (ADR 0259): a PNG of oso's window as the person sees it, with
//! every pixel but the gutter and text area of a window the agent may read painted over. What
//! may show is a list of rectangles made on the UI thread from the frame's windows; floats
//! are painted over even there. Default deny: a pane or a segment no rule names is painted
//! over. The UI thread only plans and submits the capture; waiting for the GPU, painting over,
//! scaling and encoding happen on the picture's own thread.
//!
//! Must not depend on: sockets, `app` or winit; the caller hands the job the capture, a reply
//! channel and what to do once it ends.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, PixelGrid, PixelRect};
use oso_render::{Capture, CaptureError, Image, Layer, Pane, PaneRows};
use serde_json::{Value, json};

use super::png;
use super::server::Reply;
use super::sight::{self, Kind, Seen};

/// The longest side of a picture, in its pixels: a larger window is scaled down.
pub const MAX_SIDE: u32 = 1280;

/// The narrowest a picture is made again at to fit [`MAX_BASE64`].
pub const MIN_WIDTH: u32 = 640;

/// The most base64 a picture's PNG takes, within the channel's line of 1 MiB.
pub const MAX_BASE64: usize = 900 * 1024;

/// How many pictures may start in [`PACE`].
const PICTURES_A_PACE: usize = 2;
const PACE: Duration = Duration::from_secs(1);

/// What a pixel the agent may not see is painted with.
const PAINT: [u8; 3] = [0x40, 0x40, 0x40];

/// Why a picture is refused when no part of the window may be shown.
pub const NOTHING: &str = "nothing on the screen is readable by agents";
/// Why one is refused that no size fits in [`MAX_BASE64`].
pub const TOO_DETAILED: &str = "the picture is too detailed to send; ask for one window";
/// Why `window` is refused that names no tiled window.
const NO_WINDOW: &str = "no window with that id";
/// Why a web page's window is never drawn (ADR 0259).
const PAGE: &str =
    "the window shows a web page, which pictures leave out; browser_screenshot shows your own";
/// Why one is refused while another is being taken.
const BUSY: &str = "wait: the last picture has not finished";
/// Why one is refused past [`PICTURES_A_PACE`] in [`PACE`].
const TOO_OFTEN: &str = "wait: at most 2 pictures a second; try again in a moment";
/// Why one is refused when the GPU fails or takes too long.
const FAILED: &str = "the picture could not be taken; try again";
/// Why one is refused for a surface format capture cannot read.
const FORMAT: &str = "oso cannot take a picture of this window's format";

/// A rectangle of whole pixels on the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// The whole pixels of a `surface` (width, height) that `rect` touches, `None` for none.
    fn of(rect: PixelRect, surface: (u32, u32)) -> Option<Self> {
        // Outward to whole pixels, then into the surface. The casts saturate, and NaN goes to 0,
        // as `RenderState::capture` takes a rectangle.
        let clamp = |at: f32, most: u32| (at.max(0.0) as u32).min(most);
        let (left, top) = (
            clamp(rect.x.floor(), surface.0),
            clamp(rect.y.floor(), surface.1),
        );
        let right = clamp((rect.x + rect.width).ceil(), surface.0);
        let bottom = clamp((rect.y + rect.height).ceil(), surface.1);
        (right > left && bottom > top).then(|| Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    fn right(self) -> u32 {
        self.x + self.width
    }

    fn bottom(self) -> u32 {
        self.y + self.height
    }

    /// The smallest rectangle that holds both.
    fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }

    /// What both hold, if anything.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    /// As the renderer takes it: whole pixels, so it copies exactly these.
    pub fn pixels(self) -> PixelRect {
        PixelRect {
            x: self.x as f32,
            y: self.y as f32,
            width: self.width as f32,
            height: self.height as f32,
        }
    }
}

/// A tiled window as the reply lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub window: u64,
    pub buffer: u64,
    /// Whether its gutter and text area are drawn, not painted over.
    pub drawn: bool,
    /// Its gutter and text area on the surface, if the frame has room for it.
    pub area: Option<Rect>,
}

/// What a picture copies and what of that may show, made on the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The rectangle of the surface copied: one window's area, or the bounding box of every
    /// area drawn.
    pub copy: Rect,
    /// The areas drawn, on the surface. Everything else is painted over.
    pub shown: Vec<Rect>,
    /// What is painted over within them: the floats of docked windows the agent may not see,
    /// which lie over their hosts' text (ADR 0308), each with a cell's margin.
    pub hidden: Vec<Rect>,
    pub windows: Vec<Listed>,
}

/// Why a window the agent may not see is not drawn: a web page's with [`PAGE`], any other with
/// `text`'s reason, the rule being [`sight`]'s (ADR 0259, ADR 0294). `None` for one that is
/// drawn, and for one left out.
fn refusal(seen: Seen) -> Option<&'static str> {
    match seen {
        Seen::Withheld {
            kind: Kind::Page, ..
        } => Some(PAGE),
        Seen::Withheld { why, .. } => Some(why),
        Seen::Read | Seen::LeftOut => None,
    }
}

/// What a picture of `editor`'s frame copies and shows, its cells on `grid` and its surface
/// `surface` (width, height) pixels; of the window `window` alone, if given.
///
/// # Errors
///
/// Why there is no picture to take: `window` names no tiled window or one the agent may not
/// read, or no window may be drawn at all.
pub fn plan(
    editor: &Editor,
    grid: PixelGrid,
    surface: (u32, u32),
    window: Option<u64>,
) -> Result<Plan, String> {
    let mut windows = Vec::new();
    let mut hidden = Vec::new();
    for (id, regions) in editor.frame().windows() {
        let Some(shown) = editor.window_by_id(*id) else {
            continue;
        };
        let seen = sight::window(shown, editor.shown(shown));
        // A composer floats over its host's text, which may be drawn: it is painted over, its
        // frame too (ADR 0308), and so is a request's line above it (ADR 0353).
        if let Some(float) = editor.frame().floated(*id).filter(|_| seen != Seen::Read) {
            let grid = editor.frame().grid_of(grid, float);
            hidden.extend(Rect::of(margined(grid, float), surface));
        }
        // A docked window of a buffer withheld is left out, as the state leaves it out: its
        // size says how much the person wrote (ADR 0170).
        if seen == Seen::LeftOut {
            continue;
        }
        // On the window's own grid under cards (ADR 0298).
        let grid = editor.frame().grid_of(grid, regions.area());
        let area = Rect::of(grid.rect(regions.area()), surface);
        let why = refusal(seen);
        windows.push((
            Listed {
                window: id.get(),
                buffer: shown.buffer().get(),
                drawn: why.is_none() && area.is_some(),
                area,
            },
            why,
        ));
    }
    if let Some(wanted) = window {
        let (listed, why) = windows
            .into_iter()
            .find(|(listed, _)| listed.window == wanted)
            .ok_or(NO_WINDOW)?;
        if let Some(why) = why {
            return Err(why.into());
        }
        let area = listed.area.ok_or(NOTHING)?;
        return Ok(Plan {
            copy: area,
            shown: vec![area],
            hidden,
            windows: vec![listed],
        });
    }
    let shown: Vec<Rect> = (windows.iter())
        .filter(|(listed, _)| listed.drawn)
        .filter_map(|(listed, _)| listed.area)
        .collect();
    let copy = shown.iter().copied().reduce(Rect::union).ok_or(NOTHING)?;
    Ok(Plan {
        copy,
        shown,
        hidden,
        windows: windows.into_iter().map(|(listed, _)| listed).collect(),
    })
}

/// The pixels of `cells` on `grid`, with a cell's margin on each side, so that neither text nor
/// a panel's edge or shadow near it shows.
fn margined(grid: PixelGrid, cells: CellRect) -> PixelRect {
    let at = grid.rect(cells);
    let cell = grid.rect(CellRect {
        row: 0,
        column: 0,
        rows: 1,
        columns: 1,
    });
    PixelRect {
        x: at.x - cell.width,
        y: at.y - cell.height,
        width: at.width + 2.0 * cell.width,
        height: at.height + 2.0 * cell.height,
    }
}

/// Where the floats of `panes` are, each with a cell's margin, so that neither their text nor
/// their panel's edge shows (ADR 0259): every pane at [`Layer::FLOAT`] and up, on the host's
/// `grid` as the floats are placed, while `cards` are on at the origin each names, its
/// anchor's (ADR 0298, ADR 0315).
pub fn covers(
    panes: &[Pane<'_>],
    (grid, cards): (PixelGrid, bool),
    surface: (u32, u32),
) -> Vec<Rect> {
    let cell = grid.rect(CellRect {
        row: 0,
        column: 0,
        rows: 1,
        columns: 1,
    });
    (panes.iter())
        .filter(|pane| pane.layer >= Layer::FLOAT)
        .filter_map(|pane| {
            let on = match pane.origin {
                Some(origin) if cards => grid.with_origin(origin),
                _ => grid,
            };
            let mut at = on.rect(pane.region);
            if let PaneRows::Shifted(down) = pane.rows {
                at.y += down as f32;
            }
            let margined = PixelRect {
                x: at.x - cell.width,
                y: at.y - cell.height,
                width: at.width + 2.0 * cell.width,
                height: at.height + 2.0 * cell.height,
            };
            Rect::of(margined, surface)
        })
        .collect()
}

/// The copied pixels of `image`, the surface's `copy`, in RGB, with every pixel outside
/// `shown` or inside `covers` painted over.
///
/// # Errors
///
/// [`FAILED`] if the image is not the size of `copy`.
fn painted(image: &Image, copy: Rect, shown: &[Rect], covers: &[Rect]) -> Result<Vec<u8>, String> {
    let (width, height) = (copy.width as usize, copy.height as usize);
    if (image.width, image.height) != (copy.width, copy.height)
        || image.rgba.len() != width * height * 4
    {
        return Err(FAILED.into());
    }
    let mut rgb = Vec::with_capacity(width * height * 3);
    let mut keep = vec![false; width];
    // The columns of `rect` on the row `y` of the surface, within the copy.
    let columns = |rect: &Rect, y: u32| {
        let on = (rect.y..rect.bottom()).contains(&y);
        let start = rect.x.max(copy.x).min(copy.right()) - copy.x;
        let end = rect.right().max(copy.x).min(copy.right()) - copy.x;
        on.then_some(start as usize..end as usize)
    };
    for (row, pixels) in image.rgba.chunks_exact(width * 4).enumerate() {
        let y = copy.y + row as u32;
        keep.fill(false);
        for range in shown.iter().filter_map(|rect| columns(rect, y)) {
            keep[range].fill(true);
        }
        for range in covers.iter().filter_map(|rect| columns(rect, y)) {
            keep[range].fill(false);
        }
        for (pixel, &kept) in pixels.chunks_exact(4).zip(&keep) {
            rgb.extend_from_slice(if kept { &pixel[..3] } else { &PAINT });
        }
    }
    Ok(rgb)
}

/// The size `width` x `height` takes to fit `most` on its longer side, never larger.
pub fn fitted(width: u32, height: u32, most: u32) -> (u32, u32) {
    let longer = width.max(height);
    if longer <= most {
        return (width, height);
    }
    let side = |side: u32| ((u64::from(side) * u64::from(most)) / u64::from(longer)).max(1);
    (side(width) as u32, side(height) as u32)
}

/// The source pixels each of `to` pixels takes from `from`: a box, at least one wide.
fn spans(from: u32, to: u32) -> Vec<std::ops::Range<usize>> {
    (0..to)
        .map(|at| {
            let start = (u64::from(at) * u64::from(from) / u64::from(to)) as usize;
            let end = (u64::from(at + 1) * u64::from(from) / u64::from(to)) as usize;
            start..end.max(start + 1)
        })
        .collect()
}

/// `rgb`, `width` x `height`, scaled down to `to` (width, height) with a box filter: each pixel
/// the mean of the pixels it covers.
fn scaled(rgb: &[u8], (width, height): (u32, u32), to: (u32, u32)) -> Vec<u8> {
    if (width, height) == to {
        return rgb.to_vec();
    }
    let (columns, rows) = (spans(width, to.0), spans(height, to.1));
    let stride = width as usize * 3;
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 3);
    for rows in &rows {
        for columns in &columns {
            let mut sum = [0u32; 3];
            for y in rows.clone() {
                let line = &rgb[y * stride..(y + 1) * stride];
                for x in columns.clone() {
                    for (total, &value) in sum.iter_mut().zip(&line[x * 3..x * 3 + 3]) {
                        *total += u32::from(value);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u32;
            out.extend(sum.map(|total| ((total + count / 2) / count) as u8));
        }
    }
    out
}

/// How long `len` bytes are in base64, with padding.
fn base64_len(len: usize) -> usize {
    len.div_ceil(3) * 4
}

/// A picture's PNG and its size.
#[derive(Debug)]
pub struct Encoded {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// `rgb`, `width` x `height`, as a PNG at most [`MAX_SIDE`] on a side, made again at three
/// quarters of the size while its base64 is past `most` bytes, down to `least` wide.
///
/// # Errors
///
/// [`TOO_DETAILED`] past that.
pub fn encoded(
    rgb: &[u8],
    (width, height): (u32, u32),
    (most, least): (usize, u32),
) -> Result<Encoded, &'static str> {
    let (mut to_width, mut to_height) = fitted(width, height, MAX_SIDE);
    loop {
        let pixels = scaled(rgb, (width, height), (to_width, to_height));
        let png = png::encode_rgb(to_width, to_height, &pixels);
        if base64_len(png.len()) <= most {
            return Ok(Encoded {
                png,
                width: to_width,
                height: to_height,
            });
        }
        let narrower = to_width * 3 / 4;
        if narrower < least {
            return Err(TOO_DETAILED);
        }
        to_height =
            ((u64::from(to_height) * u64::from(narrower)) / u64::from(to_width)).max(1) as u32;
        to_width = narrower;
    }
}

/// `area` in the picture: its part within `copy`, scaled by `scale`, as an object; null for
/// none.
fn in_picture(area: Option<Rect>, copy: Rect, scale: f64) -> Value {
    let Some(within) = area.and_then(|area| area.intersection(copy)) else {
        return Value::Null;
    };
    let at = |pixels: u32| (f64::from(pixels) * scale).round() as u64;
    json!({
        "x": at(within.x - copy.x),
        "y": at(within.y - copy.y),
        "width": at(within.width),
        "height": at(within.height),
    })
}

/// How many pictures start: one at a time, and at most [`PICTURES_A_PACE`] in [`PACE`].
#[derive(Debug, Default)]
pub struct Pace {
    taking: bool,
    started: VecDeque<Instant>,
}

impl Pace {
    /// Notes that a picture starts `now`, if one may.
    ///
    /// # Errors
    ///
    /// Why one may not: one is being taken, or two started within the last second.
    pub fn start(&mut self, now: Instant) -> Result<(), &'static str> {
        if self.taking {
            return Err(BUSY);
        }
        while (self.started.front()).is_some_and(|&at| now.duration_since(at) >= PACE) {
            self.started.pop_front();
        }
        if self.started.len() >= PICTURES_A_PACE {
            return Err(TOO_OFTEN);
        }
        self.started.push_back(now);
        self.taking = true;
        Ok(())
    }

    /// The picture being taken ended, however.
    pub fn ended(&mut self) {
        self.taking = false;
    }
}

/// Why a capture could not be submitted, for the agent.
pub fn submit_failed(error: &CaptureError) -> &'static str {
    match error {
        CaptureError::UnsupportedFormat(_) => FORMAT,
        CaptureError::Outside => NOTHING,
        CaptureError::Gpu(_) => FAILED,
        CaptureError::Size { .. } => FAILED,
    }
}

/// A picture submitted to the GPU, finished on a thread of its own.
pub struct PictureJob {
    pub capture: Capture,
    pub plan: Plan,
    pub covers: Vec<Rect>,
}

impl std::fmt::Debug for PictureJob {
    /// Never pixels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PictureJob")
            .field("copy", &self.plan.copy)
            .finish_non_exhaustive()
    }
}

impl PictureJob {
    /// Waits for the GPU, paints over, scales and encodes on a thread of its own, which calls
    /// `ended` with a row for the log that names the outcome, never pixels, and then replies,
    /// `base64` encoding the PNG. If the thread cannot start, `ended` is called here.
    pub fn spawn(
        self,
        base64: fn(&[u8]) -> String,
        reply: mpsc::Sender<Reply>,
        ended: impl FnOnce(String) + Send + 'static,
    ) {
        // Whoever takes it calls it: the thread, or this function if the thread never ran.
        let ended = Arc::new(Mutex::new(Some(ended)));
        let take =
            |ended: &Mutex<Option<_>>| ended.lock().unwrap_or_else(PoisonError::into_inner).take();
        let in_thread = Arc::clone(&ended);
        let spawned = thread::Builder::new()
            .name("oso-agent-picture".into())
            .spawn(move || {
                // A panic here must still end the picture, or the pace would refuse every one
                // after it.
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(base64)))
                        .unwrap_or_else(|_| Err(FAILED.into()));
                let row = match &result {
                    Ok(reply) => format!("{}x{}", reply["width"], reply["height"]),
                    Err(why) => format!("refused: {why}"),
                };
                // The UI hears of the end before the agent does, so that the agent's next
                // picture, which reaches the UI after this, finds this one ended.
                if let Some(ended) = take(&in_thread) {
                    ended(row);
                }
                let _ = reply.send(result);
            });
        if let Err(e) = spawned {
            log::warn!("agent channel: cannot start the picture thread: {e}");
            if let Some(ended) = take(&ended) {
                ended("refused: no thread".into());
            }
        }
    }

    fn run(self, base64: fn(&[u8]) -> String) -> Reply {
        let Self {
            capture,
            plan,
            covers,
        } = self;
        let started = Instant::now();
        let image = capture.wait().map_err(|_| FAILED.to_owned())?;
        let read = started.elapsed();
        let covers: Vec<Rect> = covers.into_iter().chain(plan.hidden).collect();
        let rgb = painted(&image, plan.copy, &plan.shown, &covers)?;
        let size = (plan.copy.width, plan.copy.height);
        let picture = encoded(&rgb, size, (MAX_BASE64, MIN_WIDTH))?;
        // What ADR 0259 asks the implementation to measure: the scaled path, off the UI thread.
        log::debug!(
            "agent picture: {}x{} copied, {}x{} sent, {} bytes; read back in {read:?}, \
             all in {:?}",
            size.0,
            size.1,
            picture.width,
            picture.height,
            picture.png.len(),
            started.elapsed()
        );
        let scale = f64::from(picture.width) / f64::from(plan.copy.width);
        let windows: Vec<Value> = (plan.windows.iter())
            .map(|listed| {
                json!({
                    "id": listed.window,
                    "buffer": listed.buffer,
                    "drawn": listed.drawn,
                    "rect": in_picture(listed.area, plan.copy, scale),
                })
            })
            .collect();
        Ok(json!({
            "image": base64(&picture.png),
            "width": picture.width,
            "height": picture.height,
            "scale": scale,
            "windows": windows,
        }))
    }
}

#[cfg(test)]
mod tests;
