//! The live pictures on the UI thread (ADR 0357, steps 2 and 3): which devices' run, by what the
//! windows show, and what becomes of each frame. It copies no pixel.
//!
//! Must not depend on: a helper or a file: the frames' thread starts the helpers and writes the
//! frames.

use std::time::Instant;

use oso_device::message::{Button, Typed};

use super::live::{Ask, AskKept, Came, Frames, Press, why};
use super::picture::live_id;
use super::shown::{Due, Shown, Watch};
use super::touch::Sent;
use super::which::DeviceId;
use super::worker::Told;
use super::{App, Done, UserEvent, clock};
use crate::app::Waker;

/// The frames' thread and what is asked of it.
#[derive(Default)]
pub(super) struct Live {
    /// Started at the first live picture.
    frames: Option<Frames>,
    /// How many pictures were started: the last one's number.
    runs: u64,
    /// How many frames oso had presented when one was asked for: until it presents another, that
    /// one is on its way and takes every device's newest picture.
    asked_at: Option<u64>,
}

impl Live {
    /// One whose thread is `frames`.
    #[cfg(test)]
    pub(super) fn of(frames: Frames) -> Self {
        Self {
            frames: Some(frames),
            ..Self::default()
        }
    }

    /// `shown`'s buffer is gone: its helper ends.
    pub(super) fn hides(&self, shown: &Shown) {
        if let (Watch::Runs(_), Some(frames)) = (shown.watch, &self.frames) {
            frames.hide(shown.id.clone());
        }
    }

    /// The picture `run` of the device shows within `size`.
    pub(super) fn fit(&self, id: DeviceId, run: u64, size: (u32, u32)) {
        if let Some(frames) = &self.frames {
            frames.fit(id, run, size);
        }
    }

    /// What a finger does goes to its device.
    pub(super) fn touch(&self, sent: Sent) {
        if let Some(frames) = &self.frames {
            frames.touch(sent);
        }
    }

    /// A press of `button` goes to the device whose picture is `run`.
    pub(super) fn press(&self, id: DeviceId, run: u64, button: Button) {
        if let Some(frames) = &self.frames {
            frames.press(id, run, button);
        }
    }

    /// `key`, the one of this number, goes to the device whose picture is `run`.
    pub(super) fn key(&self, id: DeviceId, run: u64, key: Typed, number: u64) {
        if let Some(frames) = &self.frames {
            frames.key(id, run, key, number);
        }
    }

    /// `press` is done for the search of this number on the device whose picture is `run`.
    pub(super) fn search(&self, id: DeviceId, run: u64, number: u64, press: Press) {
        if let Some(frames) = &self.frames {
            frames.search(id, run, number, press);
        }
    }

    /// An agent looks at a device, whether a window shows it or not. Whether the thread is there.
    pub(super) fn look_at(&mut self, ask: Ask, waker: &Waker) -> bool {
        let frames = self.frames(waker);
        if let Some(frames) = frames {
            frames.look_at(ask);
        }
        frames.is_some()
    }

    /// The look of this number is over.
    pub(super) fn leave_look(&self, number: u64) {
        if let Some(frames) = &self.frames {
            frames.leave_look(number);
        }
    }

    /// Something is asked of the look that the helper of a device keeps.
    pub(super) fn ask_kept(&self, ask: AskKept) {
        if let Some(frames) = &self.frames {
            frames.ask_kept(ask);
        }
    }

    /// Asks whether the touches sent before went on to the device whose picture is `run`, for the act of
    /// this number.
    pub(super) fn ask_handed(&self, id: DeviceId, run: u64, number: u64) {
        if let Some(frames) = &self.frames {
            frames.ask_handed(id, run, number);
        }
    }

    /// The thread, started at the first need of it.
    fn frames(&mut self, waker: &Waker) -> Option<&Frames> {
        if self.frames.is_none() {
            let (told, seen) = (waker.clone(), waker.clone());
            let started = Frames::start(
                move |id, run, came| {
                    let _ = told.send(UserEvent::Device(Done(Told::Live(id, run, came))));
                },
                move |id, number, saw| {
                    let _ = seen.send(UserEvent::Device(Done(Told::Looked(id, number, saw))));
                },
            );
            match started {
                Ok(frames) => self.frames = Some(frames),
                Err(e) => log::warn!("The live pictures' thread could not start: {e}"),
            }
        }
        self.frames.as_ref()
    }

    /// The keys that device has not begun are dropped.
    pub(super) fn forget(&self, id: DeviceId, run: u64) {
        if let Some(frames) = &self.frames {
            frames.forget(id, run);
        }
    }

    /// No buffer shows a device: the thread ends.
    pub(super) fn rests(&mut self) {
        self.frames = None;
    }
}

impl App {
    /// Starts and stops the live pictures, as the windows show their devices now. A window that
    /// others cover shows nothing.
    pub(super) fn watch_devices(&mut self, now: Instant) {
        #[cfg(feature = "dev")]
        if self.devices.made_up.is_some() {
            return;
        }
        let covered = self.watch.out_of_sight();
        for at in 0..self.devices.shown.len() {
            let seen = !covered && self.device_seen(self.devices.shown[at].buffer).0;
            match self.devices.shown[at].watch_due(seen) {
                Some(Due::Start) => self.start_live(at, now),
                Some(Due::Stop) => {
                    let time = self.editor.utc_offset().and_then(clock);
                    let shown = &mut self.devices.shown[at];
                    self.devices.live.hides(shown);
                    shown.unwatched(time, now);
                }
                None => {}
            }
        }
    }

    fn start_live(&mut self, at: usize, now: Instant) {
        // With no window there is nothing to draw with yet.
        let Some(view) = &self.view else {
            return;
        };
        let (live, shown) = (&mut self.devices.live, &mut self.devices.shown[at]);
        live.runs += 1;
        let run = live.runs;
        let Some(frames) = live.frames(&self.waker) else {
            shown.watch = Watch::Ended;
            return;
        };
        let freed = frames.freed();
        let id = live_id(run, shown.buffer);
        let buffers = view.render_state.live_frames(id, move || freed.say());
        frames.show(shown.id.clone(), run, buffers);
        shown.watched(run, now);
    }

    /// Something came of the device's live picture `run`. Whether what the editor knows changed.
    pub(super) fn device_live(
        &mut self,
        id: &DeviceId,
        run: u64,
        came: Came,
        now: Instant,
    ) -> bool {
        let time = self.editor.utc_offset().and_then(clock);
        let Some(shown) = self.devices.of_id(id) else {
            // Its buffer was killed.
            #[cfg(feature = "dev")]
            {
                self.devices.made_up = None;
            }
            return false;
        };
        match came {
            Came::Frame(image) => {
                let buffer = shown.buffer;
                let Some(changed) = shown.frame(run, image) else {
                    return false;
                };
                if self.device_seen(buffer).0 {
                    self.ask_for_a_device_frame();
                }
                changed
            }
            Came::Hands(hands) => shown.told_hands(run, hands),
            Came::Keys(number) => {
                // Those of another picture were dropped with it.
                if shown.touchable() == Some(run) {
                    self.keys_done(number);
                    self.request_redraw();
                }
                false
            }
            Came::Elements(number, seen) => {
                self.elements_came(number, seen, now);
                false
            }
            Came::Still(number, there) => {
                self.act_looked(number, there, now);
                false
            }
            Came::Typed(number, how) => {
                self.act_typed(number, how, now);
                false
            }
            Came::Handed(number, on) => {
                self.act_handed(number, on);
                false
            }
            Came::Stopped => {
                shown.stopped(run, time, now);
                true
            }
            Came::Ended(ended) => {
                let wanted = shown.live_ended(run, &ended, time, now);
                if let Some(why) = why(&ended).filter(|_| wanted) {
                    self.editor.echo(why);
                }
                wanted
            }
        }
    }

    /// The newest frames are drawn at the second refresh from the last frame, or with any frame
    /// before then (ADR 0258). Asked for once, as asking again would put it off.
    fn ask_for_a_device_frame(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let presented = Some(view.render_state.presented_frames());
        if std::mem::replace(&mut self.devices.live.asked_at, presented) != presented {
            view.window.motion_frame();
        }
    }
}
