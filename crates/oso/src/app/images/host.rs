//! Pictures in image-mode on Unix (ADR 0231, steps 4a to 4c): each tiled window that shows an
//! image-mode buffer draws the picture the view helper decodes, as large, turned, flipped and
//! scrolled as image-mode's keys asked, or one line that says why it does not; of an animation,
//! the frame its buffer's animation shows, which its modeline counts, `[2/12]`.
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread. The helper is found and
//! each file opened on a thread of its own, oso-view-open, which hands the file to the viewer,
//! whose thread drives the helper. What a view asks and shows is `view`'s.
//!
//! - A view is a (window, buffer) pair. It probes its file first, then asks for the picture
//!   scaled down to fit the window's text area in device pixels, never up, as Emacs's
//!   `image-auto-resize` set to t does. A window whose size changed asks again once it has kept
//!   its new size for a second; a key that changed the view asks at once.
//! - A load of the buffer, a revert among them, starts its views again: the file may have
//!   changed.
//! - A view not shown in a frame lets go of its pixels; one whose window or buffer is gone is
//!   dropped. An animation no window shows stops.
//! - An animation's next frame is due on a deadline of the event loop; each view of its buffer
//!   then asks for it, and the animation goes on once one has shown it (`animation`).
//! - Opening a picture's file runs nothing of the file's: the helper reads its bytes in its
//!   sandbox. Off macOS no helper starts, and a view says that pictures are not shown there yet.

use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::mpsc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{ImageChange, ImageRequest};
use oso_core::frame::PixelGrid;
use oso_core::window::WindowId;
use oso_view::client::{Ask, Viewer};
#[cfg(target_os = "macos")]
use oso_view::client::{Bounds, Job};
use oso_view::message::Format;

use super::super::App;
use super::super::draw::{ImageDrawn, ImageShows};
use super::animation::{Animations, TOO_BIG};
use super::transform::Room;
use super::view::{Info, View};

#[cfg(target_os = "macos")]
use super::super::{UserEvent, Waker};

/// The view helper's executable, beside oso's.
#[cfg(target_os = "macos")]
const HELPER: &str = "oso-view-helper";

/// Why a request never reached the helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAsked {
    /// No helper beside oso's executable.
    NoHelper,
    /// The file could not be opened, or is not a regular file.
    Unreadable,
}

/// A request for the opener's thread: open `path` and ask the viewer `ask` of it.
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "no helper off macOS")
)]
struct Open {
    slot: u64,
    path: PathBuf,
    ask: Ask,
}

/// The pictures' views and the thread that opens their files.
#[derive(Default)]
pub(in crate::app) struct Images {
    /// The opener's queue, once its thread has started.
    opener: Option<Sender<Open>>,
    /// The viewer, once the opener found the helper and started it.
    viewer: SharedViewer,
    views: Vec<View>,
    next_slot: u64,
    /// Each buffer's animation, of those views showed with more than one frame.
    animations: Animations,
}

/// The viewer as the opener's thread started it, shared with the UI thread, which takes its
/// answers.
type SharedViewer = Arc<Mutex<Option<Arc<Viewer>>>>;

fn lock(viewer: &SharedViewer) -> MutexGuard<'_, Option<Arc<Viewer>>> {
    viewer.lock().unwrap_or_else(PoisonError::into_inner)
}

fn not_asked_line(not_asked: NotAsked) -> &'static str {
    match not_asked {
        NotAsked::NoHelper => "Pictures are not shown: there is no view helper beside oso.",
        NotAsked::Unreadable => "The picture's file could not be opened.",
    }
}

/// A format's name as the modeline gives it, `png`.
fn format_name(format: Format) -> &'static str {
    match format {
        Format::Png => "png",
        Format::Jpeg => "jpeg",
        Format::Gif => "gif",
        Format::Webp => "webp",
        Format::Bmp => "bmp",
        Format::Svg => "svg",
        Format::Heic => "heic",
        Format::Tiff => "tiff",
    }
}

/// The line a view shows where no helper runs.
#[cfg(not(target_os = "macos"))]
const NOT_HERE: &str = if cfg!(target_os = "linux") {
    "Images are not yet shown on Linux."
} else {
    "Images are not yet shown on this system."
};

/// The arguments and bounds the helper starts with: none, and the default bounds (ADR 0231,
/// step 4). A test holds them there.
#[cfg(target_os = "macos")]
fn launch() -> (Vec<std::ffi::OsString>, Bounds) {
    (Vec::new(), Bounds::default())
}

/// The helper beside oso's executable, where links lead.
#[cfg(target_os = "macos")]
fn helper() -> Option<oso_platform::process::Executable> {
    let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
    let path = oso.with_file_name(HELPER);
    std::fs::metadata(&path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    oso_platform::process::Executable::absolute(path).ok()
}

/// The opener's thread: finds and starts the helper at the first request, then opens each
/// request's file as oso opens any file, and hands it to the viewer.
#[cfg(target_os = "macos")]
fn open_files(queue: &mpsc::Receiver<Open>, shared: &SharedViewer, waker: &Waker) {
    let mut viewer: Option<Arc<Viewer>> = None;
    let mut no_helper = false;
    while let Ok(open) = queue.recv() {
        if viewer.is_none() && !no_helper {
            viewer = start_viewer(waker).map(Arc::new);
            no_helper = viewer.is_none();
            *lock(shared) = viewer.clone();
        }
        let Some(viewer) = &viewer else {
            let _ = waker.send(UserEvent::NotViewed(open.slot, NotAsked::NoHelper));
            continue;
        };
        match oso_platform::file_meta::open_for_reading(&open.path) {
            Ok(Some((file, _))) => viewer.ask(Job {
                slot: open.slot,
                file: file.into(),
                ask: open.ask,
            }),
            Ok(None) | Err(_) => {
                let _ = waker.send(UserEvent::NotViewed(open.slot, NotAsked::Unreadable));
            }
        }
    }
}

/// The viewer of the helper beside oso, which wakes the UI thread with each answer; none if
/// there is no helper there or its thread could not start.
#[cfg(target_os = "macos")]
fn start_viewer(waker: &Waker) -> Option<Viewer> {
    let program = helper()?;
    let waker = waker.clone();
    let wake = Box::new(move || {
        // It fails only once the event loop is gone.
        let _ = waker.send(UserEvent::Viewed);
    });
    let (args, bounds) = launch();
    Viewer::start(program, args, bounds, wake)
        .inspect_err(|error| log::warn!("the viewer's thread did not start: {error}"))
        .ok()
}

impl Images {
    /// Sends `open` to the opener, starting its thread the first time. False if it cannot.
    #[cfg(target_os = "macos")]
    fn send(&mut self, open: Open, waker: &Waker) -> bool {
        if self.opener.is_none() {
            let (opener, queue) = mpsc::channel::<Open>();
            let viewer = Arc::clone(&self.viewer);
            let waker = waker.clone();
            let spawned = std::thread::Builder::new()
                .name("oso-view-open".into())
                .spawn(move || open_files(&queue, &viewer, &waker));
            if spawned.is_err() {
                return false;
            }
            self.opener = Some(opener);
        }
        self.opener
            .as_ref()
            .is_some_and(|opener| opener.send(open).is_ok())
    }

    fn view_mut(&mut self, slot: u64) -> Option<&mut View> {
        self.views.iter_mut().find(|view| view.slot == slot)
    }

    /// When a view asks again to fit its window's new size, the earliest.
    fn refit_at(&self) -> Option<Instant> {
        self.views.iter().filter_map(View::refit_at).min()
    }

    /// A view of `buffer` that read its picture's header, for agents.
    fn info(&self, buffer: BufferId) -> Option<(Info, &View)> {
        let mut views = self.views.iter().filter(|view| view.buffer == buffer);
        let view = views.find(|view| view.info.is_some())?;
        Some((view.info?, view))
    }

    /// Adds to each buffer of the agent channel's `state` that shows a picture, unless it may
    /// hold secrets or is withheld from agents, `kind` and what its header says: its mode, its
    /// format, its size, its frames, and how a window shows it: its size there, its turn in
    /// degrees, its flip and its scroll; and its animation's frame, from 1, whether it plays and
    /// its speed.
    pub(in crate::app) fn add_to_state(
        &self,
        editor: &oso_core::editor::Editor,
        state: &mut serde_json::Value,
    ) {
        let Some(buffers) = state["buffers"].as_array_mut() else {
            return;
        };
        for entry in buffers {
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            let Some((id, buffer)) = editor.buffers().find(|(each, _)| each.get() == id) else {
                continue;
            };
            if !buffer.is_image() || buffer.is_secret() || buffer.withheld_from_agents() {
                continue;
            }
            entry["kind"] = serde_json::json!("image");
            entry["mode"] = serde_json::json!(buffer.mode().name());
            if let Some((info, view)) = self.info(id) {
                let shown = view.picture.as_ref().and(view.shown());
                let animation = self.animations.of(id);
                entry["image"] = serde_json::json!({
                    "format": format_name(info.format),
                    "width": info.width,
                    "height": info.height,
                    "frames": info.frames,
                    "orientation": info.orientation,
                    "frame": animation.map_or(1, |animation| animation.frame + 1),
                    "playing": animation.is_some_and(super::animation::Animation::playing),
                    "speed": animation.map_or(1.0, |animation| animation.speed.factor()),
                    "shown": shown.map(|shown| serde_json::json!({
                        "width": shown.width,
                        "height": shown.height,
                        "rotation": u32::from(shown.turns) * 90,
                        "flipped": shown.flipped,
                        "scroll": { "x": shown.scroll.0, "y": shown.scroll.1 },
                    })),
                });
            }
        }
    }
}

impl App {
    /// Carries out what image-mode's keys asked since the last event, each on its window's view
    /// as the last frame laid the window out, and says why one could not be.
    pub(in crate::app) fn sync_images(&mut self) {
        let requests = self.take_view_requests();
        if requests.is_empty() {
            return;
        }
        let grid = self
            .view
            .as_ref()
            .map(|view| view.render_state.pixel_grid());
        use ImageChange::{Animate, Frame, FrameNumber, Speed};
        let now = Instant::now();
        for ImageRequest {
            window,
            buffer,
            change,
        } in requests
        {
            if let Animate | Frame(_) | FrameNumber(_) | Speed(_) = change {
                // Nothing changes before the file's header is read.
                if let Some((info, view)) = self.images.info(buffer) {
                    let key = (buffer, view.revision, info.frames);
                    if let Some(said) = self.images.animations.change(key, change, now) {
                        self.editor.message(said);
                    }
                }
                continue;
            }
            let regions = self
                .editor
                .frame()
                .windows()
                .iter()
                .find(|(id, _)| *id == window);
            let (Some(grid), Some((_, regions))) = (grid, regions) else {
                continue;
            };
            let Some(revision) = self.editor.buffer(buffer).map(|buffer| buffer.revision()) else {
                continue;
            };
            let rect = grid.rect(regions.text);
            let (origin, cell) = (grid.cell(0, 0), grid.cell(1, 1));
            let room = Room {
                area: (whole(rect.width), whole(rect.height)),
                cell: (whole(cell[0] - origin[0]), whole(cell[1] - origin[1])),
            };
            let view = self.images.view_for(window, buffer, revision);
            if let Err(why) = view.change(change, room) {
                self.editor.message(why);
            }
        }
        self.note_frames();
        self.request_redraw();
    }

    /// Says in each animated buffer's modeline which frame shows, where it changed.
    fn note_frames(&mut self) {
        for animation in self.images.animations.iter() {
            let note = animation.note();
            let buffer = self.editor.buffer(animation.buffer);
            if buffer.is_some_and(|buffer| buffer.mode_note() != note) {
                self.editor.set_mode_note(animation.buffer, note);
            }
        }
    }

    /// Before a frame: each tiled window that shows an image-mode buffer, and what it shows,
    /// into `out`, asking for what its views need.
    pub(in crate::app) fn image_draws(&mut self, grid: PixelGrid, out: &mut Vec<ImageDrawn>) {
        out.clear();
        let now = Instant::now();
        let behind = self.editor.preview_behind();
        let mut asks = Vec::new();
        for view in &mut self.images.views {
            view.seen = false;
        }
        for (window, regions) in self.editor.frame().windows() {
            let Some(own) = self.editor.windows().find(|shown| shown.id() == *window) else {
                continue;
            };
            let buffer_id = match behind {
                Some((previewed, buffer)) if previewed == *window => buffer,
                _ => own.buffer(),
            };
            let Some(buffer) = self.editor.buffer(buffer_id) else {
                continue;
            };
            if !buffer.is_image() {
                continue;
            }
            let shows = match (buffer.path(), buffer.loading()) {
                (Some(path), None) => {
                    let rect = grid.rect(regions.text);
                    let area = (whole(rect.width), whole(rect.height));
                    let frame = self.images.animations.frame(buffer_id, buffer.revision());
                    let view = self.images.view_for(*window, buffer_id, buffer.revision());
                    view.seen = true;
                    if let Some(ask) = view.next_ask(area, frame, now) {
                        asks.push((view.slot, path.to_path_buf(), ask));
                    }
                    view.shows()
                }
                _ => ImageShows::Line(String::new()),
            };
            out.push(ImageDrawn {
                window: *window,
                shows,
            });
        }
        self.images.forget_unseen(&self.editor);
        for (slot, path, ask) in asks {
            self.ask_image(slot, path, ask);
        }
    }

    /// Sends one view's request to the opener, or stops the view where none can be sent.
    fn ask_image(&mut self, slot: u64, path: PathBuf, ask: Ask) {
        #[cfg(target_os = "macos")]
        let line = (!self.images.send(Open { slot, path, ask }, &self.waker))
            .then_some("Pictures are not shown: no thread could open the file.");
        #[cfg(not(target_os = "macos"))]
        let line = {
            let _ = (path, ask);
            Some(NOT_HERE)
        };
        if let (Some(line), Some(view)) = (line, self.images.view_mut(slot)) {
            view.waiting = false;
            view.stopped = Some(line.into());
        }
    }

    /// Takes in the viewer's answers, and draws a frame for them.
    pub(in crate::app) fn viewed(&mut self) {
        let viewer = lock(&self.images.viewer).clone();
        let answers = viewer.map(|viewer| viewer.take()).unwrap_or_default();
        for (slot, answer) in answers {
            if let Some(view) = self.images.view_mut(slot) {
                view.answered(answer);
            }
        }
        self.frames_shown(Instant::now());
        self.request_redraw();
    }

    /// Lets each animation go on whose awaited frame a window shows, and says in each animated
    /// buffer's modeline which frame shows.
    fn frames_shown(&mut self, now: Instant) {
        for still in self.images.animate_shown(now) {
            self.editor.set_mode_note(still, String::new());
        }
        self.note_frames();
    }

    /// When an animation's next frame is due, the earliest.
    pub(in crate::app) fn image_frame_deadline(&self) -> Option<Instant> {
        self.images.animations.due()
    }

    /// Shows each animation's frame that is due, asking a frame for it.
    pub(in crate::app) fn image_frame_due(&mut self) {
        let now = Instant::now();
        if self.image_frame_deadline().is_none_or(|due| due > now) {
            return;
        }
        let (_, stopped) = self.images.animations.tick(now);
        if stopped {
            self.editor.message(TOO_BIG);
        }
        // A window may show the frame already, as the first one played does.
        self.frames_shown(now);
        self.request_redraw();
    }

    /// A request that never reached the helper.
    pub(in crate::app) fn not_viewed(&mut self, slot: u64, not_asked: NotAsked) {
        if let Some(view) = self.images.view_mut(slot) {
            view.waiting = false;
            view.stopped = Some(not_asked_line(not_asked).into());
        }
        self.request_redraw();
    }

    /// When a window whose size changed asks for its picture again.
    pub(in crate::app) fn image_refit_deadline(&self) -> Option<Instant> {
        self.images.refit_at()
    }

    /// Draws a frame once a window's new size has settled, for its picture to be asked again.
    pub(in crate::app) fn image_refit_due(&mut self) {
        if self
            .image_refit_deadline()
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            self.request_redraw();
        }
    }
}

impl Images {
    /// Makes an animation for each buffer a view read more than one frame of, and lets each
    /// animation that awaits a frame go on if a view of its buffer shows that frame. Returns the
    /// buffers whose animation it forgot, as their file has one frame now.
    fn animate_shown(&mut self, now: Instant) -> Vec<BufferId> {
        let mut stills = Vec::new();
        for view in &self.views {
            match view.info {
                Some(info) if info.frames > 1 => {
                    self.animations.get(view.buffer, view.revision, info.frames);
                }
                Some(_) if self.animations.forget(view.buffer) => stills.push(view.buffer),
                _ => {}
            }
        }
        let views = &self.views;
        self.animations.showed(now, |buffer, frame| {
            views
                .iter()
                .filter(|view| view.buffer == buffer && view.picture.is_some())
                .find_map(|view| view.frame.filter(|(shown, _)| *shown == frame))
                .map(|(_, delay_ms)| delay_ms)
        });
        stills
    }

    /// `window`'s view of `buffer`, made, or started again if the buffer loaded since.
    fn view_for(&mut self, window: WindowId, buffer: BufferId, revision: u64) -> &mut View {
        let at = self
            .views
            .iter()
            .position(|view| view.window == window && view.buffer == buffer);
        let slot = self.next_slot;
        match at {
            Some(at) if self.views[at].revision == revision => &mut self.views[at],
            Some(at) => {
                self.next_slot += 1;
                self.views[at] = View::new(window, buffer, slot, revision);
                &mut self.views[at]
            }
            None => {
                self.next_slot += 1;
                self.views.push(View::new(window, buffer, slot, revision));
                let last = self.views.len() - 1;
                &mut self.views[last]
            }
        }
    }

    /// Lets go of the pixels of views not shown, and drops those whose window or buffer is
    /// gone.
    fn forget_unseen(&mut self, editor: &oso_core::editor::Editor) {
        self.views.retain(|view| {
            editor.buffer(view.buffer).is_some()
                && editor.windows().any(|window| window.id() == view.window)
        });
        for view in self.views.iter_mut().filter(|view| !view.seen) {
            if view.picture.take().is_some() {
                view.asked = None;
            }
        }
        let views = &self.views;
        self.animations.keep(
            |buffer| editor.buffer(buffer).is_some(),
            |buffer| views.iter().any(|view| view.buffer == buffer && view.seen),
        );
    }
}

/// A length in device pixels, rounded, as a whole number of them.
fn whole(length: f32) -> u32 {
    let rounded = length.max(0.0).round();
    if rounded >= 4_294_967_295.0 {
        u32::MAX
    } else {
        // Checked above: whole, not negative and below `u32::MAX`.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let whole = rounded as u32;
        whole
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn the_helper_starts_with_no_arguments_and_the_default_bounds() {
        let (args, bounds) = super::launch();
        assert!(args.is_empty());
        assert_eq!(bounds, oso_view::client::Bounds::default());
    }
}
