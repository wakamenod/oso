//! Hint letters on a device (ADR 0357, step 5) on the UI thread: `f` has the helper search the
//! screen, the letters of what it found are drawn over the picture, and what they name is tapped.
//!
//! Must not depend on: a helper or a file: what goes to the device goes to the frames' thread.
//!
//! - While the screen is searched, and once a field is chosen, the device's buffer counts as one that
//!   has the person's keys: what is typed may be text for the field. Once it is tapped it has them.
//! - They end with their picture: another window or buffer, a prompt, a menu, the focus lost, a finger
//!   on the screen, a device that is turned or stops, and another helper. What comes later of their
//!   search is known by its number, and dropped.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::key::KeyPress;
use oso_device::message::{Finger, Place};

use super::keys::Goes;
use super::letters::{Letters, Next};
use super::live::{Press, Seen};
use super::touch::Sent;
use super::{App, Devices};

/// The letters there are, and the number of the last search.
#[derive(Default)]
pub(super) struct Hints {
    on: Option<On>,
    searches: u64,
}

struct On {
    goes: Goes,
    /// The shape of the picture they are on.
    shape: (u32, u32),
    letters: Letters,
}

impl Hints {
    /// Whether the screen of the device `buffer` shows is searched.
    pub(super) fn searches(&self, buffer: BufferId) -> bool {
        (self.on.as_ref()).is_some_and(|on| on.goes.buffer == buffer && on.letters.searches())
    }

    /// When the device has not answered.
    pub(super) fn wakes(&self) -> Option<Instant> {
        self.on.as_ref()?.letters.until()
    }

    /// The letters that show on the device `buffer` shows, and what they are on.
    pub(super) fn shown(&self, buffer: BufferId) -> impl Iterator<Item = (Place, &str)> {
        (self.on.iter())
            .filter(move |on| on.goes.buffer == buffer)
            .flat_map(|on| on.letters.shown())
    }
}

impl App {
    /// `f`: searches the screen of the device `buffer` shows, or says why not.
    pub(super) fn start_device_hints(&mut self, buffer: BufferId) {
        self.end_device_hints(None);
        let goes = match self.goes_to(buffer) {
            Ok(goes) => goes,
            Err(why) => {
                self.editor.take_device_keys_back();
                return self.editor.echo(why);
            }
        };
        self.forget_keys();
        self.lift_finger();
        let Some(shape) = self.devices.of_buffer(buffer).map(|shown| shown.shape()) else {
            return;
        };
        if !self.editor.hint_device(true) {
            return;
        }
        let Devices { hints, live, .. } = &mut self.devices;
        hints.searches += 1;
        live.search(goes.id.clone(), goes.run, hints.searches, Press::Find);
        hints.on = Some(On {
            goes,
            shape,
            letters: Letters::new(Instant::now()),
        });
        self.editor.set_reads_letters(true);
        self.editor.echo("");
        self.request_redraw();
    }

    /// `key` was typed at the device `buffer` shows: whether its letters took it.
    pub(super) fn key_to_hints(&mut self, buffer: BufferId, key: KeyPress) -> bool {
        let on = (self.devices.hints.on.as_mut()).filter(|on| on.goes.buffer == buffer);
        let Some(on) = on else {
            return false;
        };
        let next = on.letters.key(key, Instant::now());
        self.hints_go_on(next);
        true
    }

    /// Something came of the search of this number.
    pub(super) fn elements_came(&mut self, number: u64, seen: Seen, now: Instant) {
        // The person may have gone on since the event before.
        self.settle_device_hints();
        let Devices { hints, .. } = &mut self.devices;
        let current = hints.searches == number;
        let Some(id) = (hints.on.as_ref().filter(|_| current)).map(|on| on.goes.id.clone()) else {
            return;
        };
        let name = self.devices.name_of(&id);
        let Some(on) = &mut self.devices.hints.on else {
            return;
        };
        let next = match seen {
            Seen::Found(found) => on.letters.found(found, &name, now),
            Seen::Looked(there) => on.letters.looked(there, &name),
        };
        self.hints_go_on(next);
    }

    fn hints_go_on(&mut self, next: Next) {
        match next {
            Next::Wait => {}
            Next::Shows(said) => {
                self.editor.hint_device(false);
                self.editor.echo_as_tell(said);
            }
            Next::Narrows(said) => {
                self.editor.hint_device(false);
                self.editor.echo_as_withheld_tell(said);
            }
            Next::Looks(at, field) => {
                self.editor.hint_device(field);
                self.search_goes_on(Press::Look(at));
                if !field {
                    self.editor.echo("");
                }
            }
            Next::Taps(place, typed) => self.tap_by_letters(place, typed),
            Next::Ends(why) => self.end_device_hints(Some(why)),
        }
        self.request_redraw();
    }

    fn search_goes_on(&self, press: Press) {
        let Devices { hints, live, .. } = &self.devices;
        if let Some(on) = &hints.on {
            live.search(on.goes.id.clone(), on.goes.run, hints.searches, press);
        }
    }

    /// Taps the middle of `place`. A field gets the keys, `typed` first.
    fn tap_by_letters(&mut self, place: Place, typed: Vec<KeyPress>) {
        self.search_goes_on(Press::Leave);
        let Some(on) = self.devices.hints.on.take() else {
            return;
        };
        self.editor.set_reads_letters(false);
        self.lift_finger();
        self.person_touches(on.goes.buffer);
        for finger in [Finger::Down, Finger::Up] {
            self.devices.live.touch(Sent {
                id: on.goes.id.clone(),
                run: on.goes.run,
                finger,
                at: place.middle(),
            });
        }
        if place.is_field() {
            self.hand_keys_over(on.goes.buffer);
            for key in typed {
                self.key_to_device(on.goes.buffer, key);
            }
        } else {
            self.editor.take_device_keys_back();
            self.editor.echo(on.letters.dropped().unwrap_or_default());
        }
    }

    /// The letters go, or the search for them, and `why` is said. Nothing without them.
    pub(super) fn end_device_hints(&mut self, why: Option<String>) {
        self.search_goes_on(Press::Leave);
        if self.devices.hints.on.take().is_some() {
            self.editor.set_reads_letters(false);
            self.editor.take_device_keys_back();
            self.editor.echo(why.unwrap_or_default());
            self.request_redraw();
        }
    }

    /// The letters go if they may not stay. Whether there are any.
    pub(super) fn settle_device_hints(&mut self) -> bool {
        let Some(On { goes, shape, .. }) = &self.devices.hints.on else {
            return false;
        };
        let shown = (self.devices.shown.iter()).find(|shown| shown.buffer == goes.buffer);
        let stays = self.still_goes(goes)
            && shown.is_some_and(|shown| shown.shape() == *shape)
            && self.editor.device_hinted() == Some(goes.buffer)
            && self.device_seen(goes.buffer) == (true, true)
            && !self.watch.out_of_sight()
            && !self.oso_holds_input();
        if stays {
            // A page's hints may have ended since.
            self.editor.set_reads_letters(true);
        } else {
            self.end_device_hints(None);
        }
        stays
    }

    /// Before the event loop waits: a device that has not answered in time.
    pub(super) fn device_hints_due(&mut self, now: Instant) {
        if self.devices.hints.wakes().is_none_or(|until| now < until) {
            return;
        }
        let Some(id) = self.devices.hints.on.as_ref().map(|on| on.goes.id.clone()) else {
            return;
        };
        let name = self.devices.name_of(&id);
        if let Some(on) = &mut self.devices.hints.on {
            let next = on.letters.late(&name);
            self.hints_go_on(next);
        }
    }
}
