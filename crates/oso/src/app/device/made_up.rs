//! A made-up device whose picture moves (ADR 0357, step 2), for the benchmark that measures what
//! a live picture costs a key: frames as large as a real one's, made on a thread of their own and
//! drawn at every second refresh. Dev builds only; no simulator, no `simctl` and no process.
//!
//! Must not depend on: `simctl`'s calls, the devices' thread or the view helper.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::time::{Duration, Instant};

use oso_render::{LiveImage, NotWritten};
use serde_json::json;

use super::picture::DEVICE_IDS;
use super::shown::State;
use super::simctl::Udid;
use super::worker::Told;
use super::{App, Done, UserEvent};
use crate::app::other_window::{ACROSS, other_or_split};
use crate::dev;

/// Between two frames: a simulator's own pace.
const PACE: Duration = Duration::from_nanos(16_666_667);
/// The bytes a frame's row is padded to, as a surface of the system's is.
const ROW: u32 = 64;
/// How many rows the picture moves by a frame, as a list does under a finger.
const STEP: usize = 24;
/// The longest side, as the live picture's limit is.
const LONGEST: u32 = 4096;
const UDID: &str = "00000000-0000-0000-0000-000000000000";

/// The made-up device, while its buffer is there: its thread ends when this goes.
pub(super) struct MadeUp {
    _stop: Sender<()>,
    /// How many frames oso had presented when one was asked for: until it presents another, that
    /// one is on its way and takes the newest picture.
    asked_at: Option<u64>,
}

/// A frame on its way to the UI thread.
pub(in crate::app) struct Frame(LiveImage);

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl App {
    /// Shows a made-up device of `width` x `height` pixels in the other window, whose picture
    /// moves, or is one frame that stays.
    pub(in crate::app) fn dev_moving_picture(
        &mut self,
        (width, height): (u32, u32),
        moves: bool,
    ) -> dev::Reply {
        if ![width, height]
            .iter()
            .all(|side| (1..=LONGEST).contains(side))
        {
            return Err(format!("moving-picture's sides are from 1 to {LONGEST}"));
        }
        if self.devices.made_up.is_some() {
            return Err("moving-picture is shown already".into());
        }
        if self.view.is_none() {
            return Err("moving-picture needs oso's window, which is not there yet".into());
        }
        let udid = Udid::parse(UDID).ok_or("not a UDID")?;
        let window =
            other_or_split(&mut self.editor, Some(ACROSS)).map_err(|_| "no room for a window")?;
        let of = (udid.clone(), "Made up".into(), "a benchmark's".into());
        let buffer = self.add_shown("*device: Made up*", of);
        self.editor.show_in(window, buffer);
        if let Some(shown) = self.devices.of_buffer(buffer) {
            shown.becomes(State::On(None));
            shown.picture.size = Some((width, height));
        }
        let (stop, stopped) = channel();
        let waker = self.waker.clone();
        let id = DEVICE_IDS | buffer.get();
        // One message is enough to be remembered.
        let (say_freed, freed) = sync_channel(1);
        let view = self.view.as_ref().ok_or("no window")?;
        let mut frames = view.render_state.live_frames(id, move || {
            let _ = say_freed.try_send(());
        });
        let picture = Moving::new((width, height));
        std::thread::Builder::new()
            .name("made-up device".into())
            .spawn(move || {
                run(picture, moves, &stopped, |stride, rows| {
                    let mut write = || frames.write((width, height), stride, rows);
                    // Of a picture that moves the next frame comes soon. The one of a picture
                    // that stays must come.
                    let written = if moves {
                        write()
                    } else {
                        once_free(&freed, PACE, write)
                    };
                    match written {
                        Ok(image) => {
                            let told = Told::Frame(udid.clone(), Frame(image));
                            waker.send(UserEvent::Device(Done(told)))
                        }
                        Err(why) => {
                            log::debug!("a made-up frame is left out: {why:?}");
                            true
                        }
                    }
                });
            })
            .map_err(|e| e.to_string())?;
        self.devices.made_up = Some(MadeUp {
            _stop: stop,
            asked_at: None,
        });
        self.request_redraw();
        Ok(json!({ "buffer": buffer.get() }))
    }

    /// A frame came: the newest is kept, and drawn at the second refresh from the last frame, or
    /// with any frame before then (ADR 0258). Asked for once, as asking again would put it off.
    pub(super) fn device_frame(&mut self, udid: &Udid, Frame(image): Frame) {
        let Some(buffer) = self.devices.of_udid(udid).map(|shown| {
            shown.picture.live = Some(image);
            shown.buffer
        }) else {
            // Its buffer was killed.
            self.devices.made_up = None;
            return;
        };
        let seen = self.device_seen(buffer).0;
        if let (Some(view), Some(made_up)) = (&self.view, &mut self.devices.made_up)
            && seen
        {
            let presented = Some(view.render_state.presented_frames());
            if std::mem::replace(&mut made_up.asked_at, presented) != presented {
                view.window.motion_frame();
            }
        }
    }
}

/// What `write` gives once a buffer is free: it is called again when `freed` says so, also if that
/// was said before it returned, and at the latest after `wait`.
fn once_free<T>(
    freed: &Receiver<()>,
    wait: Duration,
    mut write: impl FnMut() -> Result<T, NotWritten>,
) -> Result<T, NotWritten> {
    loop {
        match write() {
            Err(NotWritten::NoneFree) => {
                let _ = freed.recv_timeout(wait);
            }
            written => return written,
        }
    }
}

/// Gives `tell` a frame at each [`PACE`], the bytes of a row and all rows, or one alone if the
/// picture does not move, until the other end of `stopped` goes or `tell` says that nobody hears.
fn run(
    mut picture: Moving,
    moves: bool,
    stopped: &Receiver<()>,
    mut tell: impl FnMut(u32, &[u8]) -> bool,
) {
    let mut due = Instant::now();
    loop {
        let stride = picture.stride;
        if !tell(stride, picture.next()) {
            return;
        }
        due = (due + PACE).max(Instant::now());
        let ended = if moves {
            let wait = due.saturating_duration_since(Instant::now());
            !matches!(stopped.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
        } else {
            let _ = stopped.recv();
            true
        };
        if ended {
            return;
        }
    }
}

/// A picture that moves up by [`STEP`] rows a frame.
struct Moving {
    /// How many frames were made.
    made: usize,
    height: usize,
    stride: u32,
    /// Its rows, twice over, so that a frame is one part of them.
    rows: Vec<u8>,
}

impl Moving {
    fn new((width, height): (u32, u32)) -> Self {
        let stride = (width * 4).next_multiple_of(ROW);
        let length = stride as usize * height as usize;
        let mut rows = vec![255; length * 2];
        for (at, pixel) in rows.chunks_exact_mut(4).enumerate() {
            let (row, column) = (at * 4 / stride as usize, at * 4 % stride as usize / 4);
            let row = row % height as usize;
            // Rows of a list: bands of colour, with something in them that is not even.
            let colour = (row / 96 * 0x35_1f_47 + (row ^ column) % 64).to_le_bytes();
            pixel[..3].copy_from_slice(&colour[..3]);
        }
        Self {
            made: 0,
            height: height as usize,
            stride,
            rows,
        }
    }

    /// The next frame's rows.
    fn next(&mut self) -> &[u8] {
        self.made += 1;
        let from = self.made * STEP % self.height * self.stride as usize;
        &self.rows[from..from + self.rows.len() / 2]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{channel, sync_channel};
    use std::time::{Duration, Instant};

    use oso_render::NotWritten;

    use super::{Moving, STEP, once_free, run};

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_buffer_freed_before_none_free_is_returned_is_not_missed() {
        let (say, freed) = sync_channel(1);
        let mut wrote = 0;
        let started = Instant::now();
        let written = once_free(&freed, LONG, || {
            wrote += 1;
            if wrote == 1 {
                // It looked and found none. One is freed now, twice, before it returns.
                let _ = say.try_send(());
                let _ = say.try_send(());
                return Err(NotWritten::NoneFree);
            }
            Ok(wrote)
        });
        assert_eq!(written, Ok(2));
        assert!(started.elapsed() < LONG, "it did not wait");
    }

    #[test]
    fn a_frame_is_written_again_with_nothing_said_and_a_refusal_ends_it() {
        let (_say, freed) = sync_channel(1);
        let mut wrote = 0;
        let written = once_free(&freed, Duration::from_millis(1), || {
            wrote += 1;
            if wrote < 3 {
                return Err(NotWritten::NoneFree);
            }
            Err::<(), _>(NotWritten::Gone)
        });
        assert_eq!((written, wrote), (Err(NotWritten::Gone), 3));
    }

    #[test]
    fn each_frame_is_moved_by_some_rows() {
        let mut picture = Moving::new((3, 200));
        let (first, second) = (picture.next().to_vec(), picture.next().to_vec());
        assert_eq!((picture.stride, first.len()), (64, 64 * 200));
        let moved = STEP * 64;
        assert_eq!(first[moved..], second[..64 * 200 - moved]);
        assert_ne!(first, second);
    }

    #[test]
    fn a_picture_that_stays_is_one_frame_and_a_thread_with_no_device_ends() {
        let (stop, stopped) = channel();
        drop(stop);
        for moves in [false, true] {
            let mut told = 0;
            run(Moving::new((2, 2)), moves, &stopped, |_, _| {
                told += 1;
                true
            });
            assert_eq!(told, 1);
        }
    }
}
