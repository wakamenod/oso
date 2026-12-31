//! A device's picture on its way to its window (ADR 0357, step 1): the view helper reads each
//! still's size, then its pixels at the size its frame has, and the frame's window draws them or
//! the device's words.
//!
//! Must not depend on: a decoder, `simctl` or the devices' thread; it reads the open file a still
//! came as, which has no name any more.

use std::fs::File;
use std::io::Seek;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::frame::PixelGrid;
use oso_device::message::{Place, Point};
use oso_render::{DeviceFrame, LiveImage, PaneImage, Picture as Drawn};
use oso_view::client::{Answer, Ask};

use super::Devices;
use super::hints::Hints;
use super::shown::{Shown, State, Watch};
use super::words::{Word, laid_out};
use crate::app::App;
use crate::app::draw::{DeviceDrawn, ImageDrawn, ImageShows};
use crate::app::images::{REFIT_AFTER, refused_line, whole};

/// The space a device's picture's id is of, beside the views' (`1 << 62`) and the thumbnails'
/// (`1 << 61`): their slots reach neither bit.
pub(super) const DEVICE_IDS: u64 = (1 << 62) | (1 << 61);
/// The cells left free at each side of the words on a screen.
const MARGIN: usize = 1;
/// Where a live picture's run is in its id, above every buffer's number: each run has a texture
/// of its own, as its frames are counted anew.
const RUN_AT: u32 = 40;

/// The id of the live picture `run` of `buffer`'s device.
pub(super) fn live_id(run: u64, buffer: BufferId) -> u64 {
    DEVICE_IDS | (run << RUN_AT) | buffer.get()
}

/// A device's picture, and what was asked of the view helper for it.
#[derive(Default)]
pub(super) struct Picture {
    /// The last still, open, whose name is gone.
    pub(super) file: Option<File>,
    /// Nothing was asked of it yet.
    pub(super) fresh: bool,
    /// Its size, as the view helper read it.
    pub(super) coming: Option<(u32, u32)>,
    /// The box its pixels were asked to fit.
    pub(super) asked: Option<(u32, u32)>,
    /// The box its window has now, and since when, if that is another.
    pub(super) resized: Option<((u32, u32), Instant)>,
    /// When its pixels are asked for again, to fit that.
    pub(super) refit: Option<Instant>,
    /// The request not answered yet.
    pub(super) waits: Option<u64>,
    pub(super) image: Option<PaneImage>,
    /// The last frame of a live picture, shown in place of `image` until a newer still's pixels
    /// come.
    pub(super) live: Option<LiveImage>,
    /// The size of the still `image` is of, or the last one there was.
    pub(super) size: Option<(u32, u32)>,
}

impl Picture {
    /// What to ask of the last still for a frame whose screen `fits` gives, by the picture's
    /// size; `None` while an answer is awaited or there is nothing new to ask.
    fn next_ask(
        &mut self,
        now: Instant,
        fits: impl Fn((u32, u32)) -> Option<(u32, u32)>,
    ) -> Option<Ask> {
        self.refit = None;
        if self.waits.is_some() || self.file.is_none() {
            return None;
        }
        if self.fresh {
            self.fresh = false;
            self.asked = None;
            return Some(Ask::Probe);
        }
        let fits = fits(self.coming?)?;
        match self.asked {
            Some(asked) if asked == fits => {
                self.resized = None;
                None
            }
            Some(_) => {
                // Another size: asked once it has kept it for a while.
                let since = match self.resized {
                    Some((size, since)) if size == fits => since,
                    _ => {
                        self.resized = Some((fits, now));
                        now
                    }
                };
                if now.duration_since(since) < REFIT_AFTER {
                    self.refit = Some(since + REFIT_AFTER);
                    return None;
                }
                Some(self.decode(fits))
            }
            None => Some(self.decode(fits)),
        }
    }

    fn decode(&mut self, fits: (u32, u32)) -> Ask {
        self.asked = Some(fits);
        self.resized = None;
        Ask::Decode {
            max_width: fits.0,
            max_height: fits.1,
            frame: 0,
        }
    }
}

/// The hint letters on the device `buffer` shows, each with its corner in this frame.
fn lettered(hints: &Hints, buffer: BufferId, frame: DeviceFrame) -> Vec<([u32; 2], String)> {
    let at = |place: Place| {
        let corner = place.corner();
        frame.place((corner.x, corner.y))
    };
    (hints.shown(buffer))
        .map(|(place, letters)| (at(place), letters.to_ascii_uppercase()))
        .collect()
}

impl App {
    /// Before a frame: each window that shows a device in its frame, into `out`, asking for the
    /// pixels it needs. A window with no room for the frame, or for its words, shows the buffer's
    /// text.
    pub(in crate::app) fn device_draws(&mut self, grid: PixelGrid, out: &mut Vec<ImageDrawn>) {
        if self.devices.shown.is_empty() {
            return;
        }
        let now = Instant::now();
        let (mut asks, mut sizes) = (Vec::new(), Vec::new());
        // The window whose device gets what is typed.
        let selected = self.editor.tiled().0;
        let hinted = self.editor.device_hinted().map(|_| selected.id());
        let ring = (self.keys_go_to_device(selected.buffer())).then(|| selected.id());
        let Devices {
            shown,
            touch,
            hints,
            acts,
            ..
        } = &mut self.devices;
        for shown in shown {
            if !shown.framed() {
                continue;
            }
            let mut largest: Option<(u32, u32)> = None;
            for (window, regions) in self.editor.frame().windows() {
                let own = self.editor.window_by_id(*window);
                if own.is_none_or(|own| own.buffer() != shown.buffer) {
                    continue;
                }
                let rect = grid.rect(regions.text);
                let area = (whole(rect.width), whole(rect.height));
                if largest.is_none_or(|before| before.0 < area.0) {
                    largest = Some(area);
                }
                let cells = (regions.text.rows, regions.text.columns);
                let held = touch.held(*window, shown.buffer);
                let ring = ring == Some(*window);
                if let Some(mut device) = drawn(shown, area, cells, (held, ring), now) {
                    if Some(*window) == hinted {
                        device.letters = lettered(hints, shown.buffer, device.frame);
                    }
                    device.agent = acts.marked(shown.buffer).map(|place| match place {
                        Some(place) => around(device.frame, place),
                        None => device.frame.screen,
                    });
                    out.push(ImageDrawn {
                        window: *window,
                        shows: ImageShows::Device(device),
                        float: false,
                    });
                }
            }
            let Some(area) = largest else {
                continue;
            };
            let fits = |size| screen_in(area, size);
            let size = live_size(shown, area, now);
            sizes.extend(size.map(|(run, size)| (shown.id.clone(), run, size)));
            if let Some(ask) = shown.picture.next_ask(now, fits) {
                asks.push((shown.buffer, ask));
            }
        }
        for (id, run, size) in sizes {
            self.devices.live.fit(id, run, size);
        }
        for (buffer, ask) in asks {
            let Some(shown) = self.devices.of_buffer(buffer) else {
                continue;
            };
            // From its start again: the copies of an open file share their place in it.
            let file = shown.picture.file.as_ref().map(|file| {
                let mut file = file.try_clone()?;
                file.rewind().map(|()| file)
            });
            let slot = match file {
                Some(Ok(file)) => self.images.ask_given(file, ask, &self.waker),
                _ => None,
            };
            match slot {
                Some(slot) => shown.picture.waits = Some(slot),
                None => shown.becomes(State::Failed("its picture could not be read".into())),
            }
        }
    }

    /// The view helper answered for stills.
    pub(in crate::app) fn device_viewed(&mut self) {
        for (slot, answer) in self.images.take_given() {
            let waits = |shown: &&mut Shown| shown.picture.waits == Some(slot);
            // One whose picture went meanwhile awaits nothing.
            let Some(shown) = self.devices.shown.iter_mut().find(waits) else {
                continue;
            };
            shown.picture.waits = None;
            match answer {
                Ok(Answer::Info { width, height, .. }) => {
                    shown.picture.coming = Some((width, height));
                }
                Ok(Answer::Pixels {
                    width,
                    height,
                    rgba,
                    ..
                }) => {
                    shown.picture.size = shown.picture.coming;
                    // It is newer than the last frame of a live picture that ended.
                    shown.picture.live = None;
                    shown.picture.image = Some(PaneImage {
                        id: DEVICE_IDS | shown.buffer.get(),
                        version: self.images.new_version(),
                        // What a device shows may be private: its texture goes with its window.
                        keep: false,
                        width,
                        height,
                        pixels: rgba,
                    });
                }
                Ok(answer) => shown.becomes(State::Failed(refused_line(&answer))),
                Err(why) => shown.becomes(State::Failed(why)),
            }
        }
        self.request_redraw();
    }
}

/// The screen's size in a window of `area` pixels, for a picture of this size.
fn screen_in(area: (u32, u32), size: (u32, u32)) -> Option<(u32, u32)> {
    let [_, _, width, height] = DeviceFrame::fitted(area, size)?.screen;
    Some((width, height))
}

/// The run of `shown`'s live picture and the size to ask of it now, for a window of `area` pixels. Only an
/// emulator's comes in another size than its own.
fn live_size(shown: &mut Shown, area: (u32, u32), now: Instant) -> Option<(u64, (u32, u32))> {
    let Watch::Runs(run) = shown.watch else {
        return None;
    };
    let shape = shown.shape();
    let size = screen_in(area, shape).filter(|_| shown.id.is_emulator())?;
    shown.fit.due(area, shape, now).then_some((run, size))
}

/// `shown` in a window of `area` pixels and `cells`, its rows and columns, with the button's
/// finger `held` there, and the `ring` while what is typed goes to it.
fn drawn(
    shown: &Shown,
    area: (u32, u32),
    cells: (usize, usize),
    (held, ring): (Option<Point>, bool),
    now: Instant,
) -> Option<DeviceDrawn> {
    let frame = DeviceFrame::fitted(area, shown.shape())?;
    let live = shown.picture.live.clone().map(Drawn::Live);
    let image = live.or_else(|| shown.picture.image.clone().map(Drawn::Still));
    let rows = match image {
        Some(_) => Vec::new(),
        None => {
            let screen = on_screen(frame, area, cells)?;
            placed(&laid_out(&shown.says(now), (screen[2], screen[3]))?, screen)
        }
    };
    Some(DeviceDrawn {
        frame,
        near_square: shown.id.is_emulator(),
        image,
        finger: held.map(|at| frame.place((at.x, at.y))),
        ring,
        rows,
        letters: Vec::new(),
        agent: None,
    })
}

/// Where `place` is in `frame`: its left, top, width and height, in pixels from the pane's top left.
fn around(frame: DeviceFrame, place: Place) -> [u32; 4] {
    let (from, to) = (place.corner(), place.far_corner());
    let [left, top] = frame.place((from.x, from.y));
    let [right, bottom] = frame.place((to.x, to.y));
    [
        left,
        top,
        right.saturating_sub(left),
        bottom.saturating_sub(top),
    ]
}

/// The whole cells within `frame`'s screen, a margin at its sides left free: the first row and
/// column, and how many rows and columns.
fn on_screen(
    frame: DeviceFrame,
    area: (u32, u32),
    (rows, columns): (usize, usize),
) -> Option<[usize; 4]> {
    if rows == 0 || columns == 0 {
        return None;
    }
    let [left, top, width, height] = frame.screen;
    // Along one side: the first cell that begins in the screen, and how many end in it.
    let along = |start: u32, length: u32, area: u32, cells: usize| {
        let (start, length, area) = (start as usize, length as usize, area.max(1) as usize);
        let first = (start * cells).div_ceil(area);
        let end = (start + length) * cells / area;
        (first, end.saturating_sub(first))
    };
    let (row, rows) = along(top, height, area.1, rows);
    let (column, columns) = along(left, width, area.0, columns);
    Some([
        row,
        column + MARGIN,
        rows,
        columns.saturating_sub(2 * MARGIN),
    ])
}

/// `laid` as rows from the window's first, in the middle of the `screen`'s cells.
fn placed(laid: &[(usize, Vec<Word>)], screen: [usize; 4]) -> Vec<Vec<(String, bool)>> {
    let [row, column, rows, _] = screen;
    let above = row + rows.saturating_sub(laid.len()) / 2;
    let words = laid.iter().map(|(before, words)| {
        let mut pieces = vec![(" ".repeat(column + before), false)];
        for (at, word) in words.iter().enumerate() {
            if at > 0 {
                pieces.push((" ".into(), false));
            }
            pieces.push((word.text.clone(), word.key));
        }
        pieces
    });
    (std::iter::repeat_with(Vec::new).take(above))
        .chain(words)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use oso_view::client::Ask;

    use oso_core::editor::Editor;

    use super::{DeviceFrame, Picture, Shown, drawn, on_screen, placed};
    use crate::app::device::which::{AvdId, DeviceId, Udid};
    use crate::app::device::words::{Sentence, laid_out, words};
    use crate::app::images::REFIT_AFTER;

    fn with_file() -> Picture {
        Picture {
            file: Some(std::fs::File::open("/dev/null").unwrap()),
            fresh: true,
            ..Picture::default()
        }
    }

    #[test]
    fn an_emulators_corners_are_almost_square_and_a_simulators_are_not() {
        let udid = Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap();
        let avd = AvdId::parse("Pixel_9").unwrap();
        for (id, near_square) in [
            (DeviceId::Simulator(udid), false),
            (DeviceId::Emulator(avd), true),
        ] {
            let buffer = Editor::default().window().buffer();
            let shown = Shown::new((id, "It".into(), "1".into()), buffer);
            let now = Instant::now();
            let drawn = drawn(&shown, (900, 1800), (90, 90), (None, false), now).unwrap();
            assert_eq!(drawn.near_square, near_square);
        }
    }

    #[test]
    fn a_still_is_read_for_its_size_then_for_its_pixels_once() {
        let now = Instant::now();
        let fits = |size: (u32, u32)| Some((size.0 / 2, size.1 / 2));
        let mut picture = with_file();
        assert_eq!(picture.next_ask(now, fits), Some(Ask::Probe));
        picture.waits = Some(1);
        assert_eq!(picture.next_ask(now, fits), None, "one at a time");
        picture.waits = None;
        picture.coming = Some((400, 800));
        let decode = |max_width, max_height| Ask::Decode {
            max_width,
            max_height,
            frame: 0,
        };
        assert_eq!(picture.next_ask(now, fits), Some(decode(200, 400)));
        assert_eq!(picture.next_ask(now, fits), None);
        // A new window's size is asked for once it has settled.
        let narrow = |size: (u32, u32)| Some((size.0 / 4, size.1 / 4));
        assert_eq!(picture.next_ask(now, narrow), None);
        assert_eq!(picture.refit, Some(now + REFIT_AFTER));
        let settled = picture.next_ask(now + REFIT_AFTER, narrow);
        assert_eq!(settled, Some(decode(100, 200)));
        assert_eq!(picture.refit, None);
    }

    #[test]
    fn the_words_are_in_the_middle_of_the_screens_cells() {
        let frame = DeviceFrame {
            screen: [100, 40, 200, 160],
        };
        // Cells of 10 by 20 pixels.
        let screen = on_screen(frame, (400, 240), (12, 40)).unwrap();
        assert_eq!(screen, [2, 11, 8, 18]);
        let laid = laid_out(&[Sentence::new(words("off"))], (8, 18)).unwrap();
        let rows = placed(&laid, screen);
        assert_eq!(rows.len(), 6, "five above it");
        assert!(rows[..5].iter().all(Vec::is_empty));
        assert_eq!(
            rows[5],
            [(" ".repeat(11 + 7), false), ("off".to_owned(), false)]
        );
    }
}
