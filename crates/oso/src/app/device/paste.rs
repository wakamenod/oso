//! A paste into a device (ADR 0357, step 4; ADR 0380, step 5) on the UI thread: the devices' thread puts the
//! text on the device's pasteboard, or clipboard as Android has it, then the helper presses Command-V, or
//! Control-V there, then the keys typed meanwhile go.
//!
//! Must not depend on: processes. It never says the text, how long it is, or what `simctl` said; only that a
//! field of an Android device may take less of a long one, or that the device takes none so long.
//!
//! - One paste at a time. A second is refused while the first is under way.
//! - If its window is left, or the device lost, before the text is there, Command-V is not pressed.
//!   The text gets there all the same, which is said.
//! - oso says only what it knows. iOS may ask the person before it pastes, and oso sees neither the
//!   question nor the answer, so it never says that a text was pasted.

use oso_core::buffer::BufferId;
use oso_core::editor::Paste;

use super::keys::{Goes, paste_key};
use super::which::DeviceId;
use super::worker::Job;
use super::{App, Devices};

/// From so many characters on oso says that a field of an Android device may take less: one that was tried
/// held 5,000 (ADR 0380).
const LONG: usize = 5000;

/// The most bytes that go to an Android device. In a trial 100,000 characters of a byte each came, and of
/// 300,000 none: Android kept the text it had, said nothing, and Control-V pasted that one (ADR 0380).
const MOST_FOR_ANDROID: usize = 100_000;

/// A paste under way.
pub(super) struct Pasting {
    goes: Goes,
    secret: bool,
    /// Of [`LONG`] characters or more.
    long: bool,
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

/// Whether the device might not take `text`, and paste an older one in its place.
fn too_long(id: &DeviceId, text: &str) -> bool {
    id.is_emulator() && text.len() > MOST_FOR_ANDROID
}

/// What the device calls the place of a text to paste.
fn place(id: &DeviceId) -> &'static str {
    if id.is_emulator() {
        "clipboard"
    } else {
        "pasteboard"
    }
}

impl Pasting {
    /// What oso says once the paste's key is pressed on the device of this `name`.
    fn said(&self, name: &str) -> String {
        let id = &self.goes.id;
        let mut said = vec![format!("Sent to {name}")];
        if self.secret {
            said.push(format!("The secret stays on its {}", place(id)));
        }
        if !id.is_emulator() {
            said.push("If it asks, allow the paste there".into());
        } else if self.long {
            said.push("A field may take less of so long a text".into());
        }
        said.join(". ")
    }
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
        if too_long(&goes.id, &text) {
            let name = self.devices.name_of(&goes.id);
            let said = format!("Not pasted: {name} may not take more than 100,000 bytes of text");
            return self.editor.echo(said);
        }
        let long = text.chars().nth(LONG - 1).is_some();
        let job = Job::Paste(goes.id.clone(), text.into());
        if self.send_device(job).is_some() {
            self.devices.pasting = Some(Pasting {
                goes,
                secret,
                long,
                step: Step::Copying,
            });
        }
    }

    /// The text is on `id`'s pasteboard, or why it is not, in oso's words.
    pub(super) fn device_pasted(&mut self, id: &DeviceId, copied: Result<(), &'static str>) {
        self.settle_paste();
        let Some(mut pasting) = self.devices.pasting.take() else {
            return;
        };
        if let Err(why) = copied {
            self.devices.keys.drop_behind();
            let name = self.devices.name_of(id);
            return self.editor.echo(format!("Not pasted into {name}: {why}"));
        }
        let key = paste_key(id).filter(|_| pasting.step == Step::Copying);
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
                .forget(pasting.goes.id.clone(), pasting.goes.run);
            // The helper may have pressed it just before it was told to drop it.
            let name = self.devices.name_of(&pasting.goes.id);
            let place = place(&pasting.goes.id);
            let said = format!("The text is on {name}'s {place}. It may not have been pasted");
            self.editor.echo(said);
            self.request_redraw();
        }
    }

    /// The helper is done with the keys up to `number`.
    pub(super) fn paste_pressed(&mut self, number: u64) {
        let pressed =
            |pasting: &mut Pasting| matches!(pasting.step, Step::Pressed(at) if at <= number);
        if let Some(pasting) = self.devices.pasting.take_if(pressed) {
            let name = self.devices.name_of(&pasting.goes.id);
            self.editor.echo(pasting.said(&name));
        }
    }

    fn say_not_pasted(&mut self, goes: &Goes) {
        let name = self.devices.name_of(&goes.id);
        let place = place(&goes.id);
        let said = format!("Not pasted, but the text is on {name}'s {place}");
        self.editor.echo(said);
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests;
