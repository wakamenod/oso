//! A paste into a device (ADR 0357, step 4) on the UI thread: the devices' thread puts the text on
//! the device's pasteboard, then the helper presses Command-V, then the keys typed meanwhile go.
//!
//! Must not depend on: processes. It never says the text, how long it is, or what `simctl` said.
//!
//! - One paste at a time. A second is refused while the first is under way.
//! - If its window is left, or the device lost, before the text is there, Command-V is not pressed.
//!   The text gets there all the same, which is said.
//! - oso says only what it knows. iOS may ask the person before it pastes, and oso sees neither the
//!   question nor the answer, so it never says that a text was pasted.

use oso_core::buffer::BufferId;
use oso_core::editor::Paste;

use super::keys::{Goes, paste_key};
use super::simctl::Udid;
use super::worker::Job;
use super::{App, Devices};

/// A paste under way.
pub(super) struct Pasting {
    goes: Goes,
    secret: bool,
    step: Step,
}

/// How far a paste is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The text is on its way to the pasteboard.
    Copying,
    /// The same, and Command-V will not follow.
    Left,
    /// Command-V is this key.
    Pressed(u64),
}

impl Devices {
    /// Whether the text of a paste is still on its way, so that keys wait behind it.
    pub(super) fn pastes(&self) -> bool {
        matches!(&self.pasting, Some(pasting) if pasting.step == Step::Copying)
    }

    /// Whether a paste into the device `buffer` shows is under way.
    pub(super) fn pastes_to(&self, buffer: BufferId) -> bool {
        (self.pasting.as_ref()).is_some_and(|pasting| pasting.goes.buffer == buffer)
    }
}

impl App {
    /// Pastes into the device `buffer` shows, or says why not.
    pub(super) fn paste_to_device(&mut self, buffer: BufferId, paste: Paste) {
        let goes = match self.goes_to(buffer) {
            Ok(goes) => goes,
            Err(why) => return self.editor.echo(why),
        };
        if self.devices.pasting.is_some() {
            return self
                .editor
                .echo("Not pasted: the last paste is still under way");
        }
        let Paste { text, secret } = paste;
        let job = Job::Paste(goes.udid.clone(), text.into());
        if self.send_device(job).is_some() {
            self.devices.pasting = Some(Pasting {
                goes,
                secret,
                step: Step::Copying,
            });
        }
    }

    /// The text is on `udid`'s pasteboard, or why it is not, in oso's words.
    pub(super) fn device_pasted(&mut self, udid: &Udid, copied: Result<(), &'static str>) {
        self.settle_paste();
        let Some(mut pasting) = self.devices.pasting.take() else {
            return;
        };
        if let Err(why) = copied {
            self.devices.keys.drop_behind();
            let name = self.devices.name_of(udid);
            return self.editor.echo(format!("Not pasted into {name}: {why}"));
        }
        let key = paste_key().filter(|_| pasting.step == Step::Copying);
        let Some(key) = key else {
            return self.say_not_pasted(&pasting.goes);
        };
        let number = self.press_key(&pasting.goes, key);
        for key in self.devices.keys.take_behind() {
            self.press_key(&pasting.goes, key);
        }
        pasting.step = Step::Pressed(number);
        self.devices.pasting = Some(pasting);
    }

    /// A paste whose window was left, or whose device is lost, goes no further.
    pub(super) fn settle_paste(&mut self) {
        let goes = match &self.devices.pasting {
            Some(pasting) if pasting.step != Step::Left => &pasting.goes,
            _ => return,
        };
        if self.still_goes(goes) {
            return;
        }
        self.devices.keys.drop_behind();
        if self.devices.pastes() {
            if let Some(pasting) = &mut self.devices.pasting {
                pasting.step = Step::Left;
            }
        } else {
            self.paste_forgotten();
        }
    }

    /// The keys that wait were dropped, a Command-V that waited among them.
    pub(super) fn paste_forgotten(&mut self) {
        let pressed = |pasting: &mut Pasting| matches!(pasting.step, Step::Pressed(_));
        if let Some(pasting) = self.devices.pasting.take_if(pressed) {
            self.devices
                .live
                .forget(pasting.goes.udid.clone(), pasting.goes.run);
            // The helper may have pressed it just before it was told to drop it.
            let name = self.devices.name_of(&pasting.goes.udid);
            let said = format!("The text is on {name}'s pasteboard. It may not have been pasted");
            self.editor.echo(said);
            self.request_redraw();
        }
    }

    /// The helper is done with the keys up to `number`.
    pub(super) fn paste_pressed(&mut self, number: u64) {
        let pressed =
            |pasting: &mut Pasting| matches!(pasting.step, Step::Pressed(at) if at <= number);
        if let Some(pasting) = self.devices.pasting.take_if(pressed) {
            let name = self.devices.name_of(&pasting.goes.udid);
            let secret = if pasting.secret {
                " The secret stays on its pasteboard."
            } else {
                ""
            };
            let said = format!("Sent to {name}.{secret} If it asks, allow the paste there");
            self.editor.echo(said);
        }
    }

    fn say_not_pasted(&mut self, goes: &Goes) {
        let name = self.devices.name_of(&goes.udid);
        let said = format!("Not pasted, but the text is on {name}'s pasteboard");
        self.editor.echo(said);
        self.request_redraw();
    }
}
