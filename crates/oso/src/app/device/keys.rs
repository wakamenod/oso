//! The person's keys on a device (ADR 0357, step 4) on the UI thread: which device has them, which
//! key of the device's a press is, and how many wait.
//!
//! Must not depend on: a helper: what goes to the device goes to the frames' thread. No key, code
//! or count is logged.
//!
//! - The editor knows who has the keys. What is here follows it, after every event: only a live
//!   device that takes touches has them, in the window they were given in, for that one picture.
//! - Each key sent has a number, which only rises. The frames' thread says up to which the helper is
//!   done, so an answer too many, a late one or a helper that was replaced can bring none back and
//!   miscount none that came later.
//! - Those that wait behind a paste count as waiting too.

use oso_core::buffer::BufferId;
use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};
use oso_core::window::WindowId;
use oso_device::message::{COMMAND, CONTROL, OPTION, SHIFT, Typed};

use super::App;
use super::hands::takes_no_touch;
use super::which::DeviceId;

/// The most keys that wait for a helper.
pub(super) const MOST: u64 = 64;

/// The picture of a device in a window, which keys and a paste go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Goes {
    pub(super) id: DeviceId,
    pub(super) run: u64,
    pub(super) window: WindowId,
    pub(super) buffer: BufferId,
}

/// Who has the keys, and the count of those sent.
#[derive(Default)]
pub(super) struct Keys {
    /// The device that has them.
    pub(super) to: Option<Goes>,
    /// The number of the last one sent.
    sent: u64,
    /// The helper is done with those up to this number, or they were dropped.
    done: u64,
    /// Those typed while a paste is under way.
    behind: Vec<Typed>,
}

impl Keys {
    /// How many wait.
    fn wait(&self) -> u64 {
        self.sent - self.done + self.behind.len() as u64
    }

    /// The number of a key that is sent now.
    pub(super) fn number(&mut self) -> u64 {
        self.sent += 1;
        self.sent
    }

    /// The helper is done with those up to `number`.
    pub(super) fn done(&mut self, number: u64) {
        self.done = self.done.max(number).min(self.sent);
    }

    /// Those that wait are dropped.
    fn forget(&mut self) {
        self.done = self.sent;
        self.drop_behind();
    }

    pub(super) fn drop_behind(&mut self) {
        self.behind.clear();
    }

    pub(super) fn take_behind(&mut self) -> Vec<Typed> {
        std::mem::take(&mut self.behind)
    }
}

impl App {
    /// Whether keys and a paste may still go where `goes` says.
    pub(super) fn still_goes(&self, goes: &Goes) -> bool {
        let shown = (self.devices.shown.iter()).find(|shown| shown.buffer == goes.buffer);
        let tiled = self.editor.tiled().0;
        shown.is_some_and(|shown| shown.id == goes.id && shown.touchable() == Some(goes.run))
            && (tiled.id(), tiled.buffer()) == (goes.window, goes.buffer)
    }

    /// Where keys and a paste for the device `buffer` shows go, or why they do not.
    pub(super) fn goes_to(&self, buffer: BufferId) -> Result<Goes, String> {
        let shown = (self.devices.shown.iter())
            .find(|shown| shown.buffer == buffer)
            .ok_or("There is no such device any more")?;
        let Some(run) = shown.touchable() else {
            return Err(if shown.refuses() {
                takes_no_touch(shown)
            } else {
                format!("{} is not live, so it takes no keys", shown.name)
            });
        };
        let window = self.editor.tiled().0;
        if window.buffer() != buffer {
            return Err(format!("{} is not in the selected window", shown.name));
        }
        Ok(Goes {
            id: shown.id.clone(),
            run,
            window: window.id(),
            buffer,
        })
    }

    /// Gives the device `buffer` shows the keys, or says why not.
    pub(super) fn hand_keys_over(&mut self, buffer: BufferId) {
        let goes = match self.goes_to(buffer) {
            Ok(goes) => goes,
            Err(why) => {
                self.editor.take_device_keys_back();
                return self.editor.echo(why);
            }
        };
        self.forget_keys();
        if self.editor.give_device_keys() {
            let name = self.devices.name_of(&goes.id);
            self.devices.keys.to = Some(goes);
            self.editor
                .echo(format!("Keys go to {name}. C-g takes them back"));
        }
    }

    /// The keys go back to oso if the device lost them, or may not keep them.
    pub(super) fn settle_device_keys(&mut self) {
        // The letters' keys are not the device's own yet.
        if self.settle_device_hints() {
            return;
        }
        let to = &self.devices.keys.to;
        let has = to.as_ref().is_some_and(|goes| self.still_goes(goes));
        if !has {
            self.editor.take_device_keys_back();
        }
        self.editor.settle_device_keys();
        if self.devices.keys.to.is_some() && self.editor.device_with_keys().is_none() {
            self.forget_keys();
            self.request_redraw();
        }
    }

    /// The device has the keys no more: those it has not begun are dropped.
    pub(super) fn forget_keys(&mut self) {
        let Some(goes) = self.devices.keys.to.take() else {
            return;
        };
        self.devices.keys.forget();
        self.devices.live.forget(goes.id, goes.run);
        self.paste_forgotten();
    }

    /// `key` was typed at the device `buffer` shows: it is the hint letters' if there are any, or else
    /// goes to the device.
    pub(super) fn typed_at_device(&mut self, buffer: BufferId, key: KeyPress) {
        if !self.key_to_hints(buffer, key) {
            self.key_to_device(buffer, key);
        }
    }

    /// `key` goes to the device `buffer` shows, if that has the keys; behind a paste under way.
    pub(super) fn key_to_device(&mut self, buffer: BufferId, key: KeyPress) {
        let Some(goes) = (self.devices.keys.to.clone()).filter(|goes| goes.buffer == buffer) else {
            return;
        };
        let name = || self.devices.name_of(&goes.id);
        let Some(key) = typed(key) else {
            let said = format!("{} has no key for that character: M-v can paste it", name());
            return self.editor.echo(said);
        };
        if self.devices.keys.wait() >= MOST {
            let said = format!(
                "{} is slow to take the keys: the newest was dropped",
                name()
            );
            return self.editor.echo(said);
        }
        if self.devices.pastes() {
            self.devices.keys.behind.push(key);
        } else {
            self.press_key(&goes, key);
        }
    }

    /// Presses `key` on the device, and gives its number.
    pub(super) fn press_key(&mut self, goes: &Goes, key: Typed) -> u64 {
        let number = self.devices.keys.number();
        self.devices
            .live
            .key(goes.id.clone(), goes.run, key, number);
        number
    }

    /// The helper of `run` is done with the keys up to `number`.
    pub(super) fn keys_done(&mut self, number: u64) {
        self.devices.keys.done(number);
        self.paste_pressed(number);
    }
}

/// The key of a US keyboard that gives what `key` does, with what is held; `None` if there is none.
pub(super) fn typed(key: KeyPress) -> Option<Typed> {
    let (code, shift) = match key.key {
        Key::Char(c) => of_character(c)?,
        Key::Named(named) => (of_named(named)?, false),
    };
    let held = [
        (key.modifiers.contains(Modifiers::CONTROL), CONTROL),
        (shift || key.modifiers.contains(Modifiers::SHIFT), SHIFT),
        (key.modifiers.contains(Modifiers::SUPER), OPTION),
        (key.modifiers.contains(Modifiers::META), COMMAND),
    ];
    let held = (held.iter().filter(|(holds, _)| *holds)).fold(0, |all, (_, bit)| all | bit);
    Typed::new(code, held)
}

/// Command-V, and on an Android emulator Control-V.
pub(super) fn paste_key(id: &DeviceId) -> Option<Typed> {
    typed(KeyPress {
        modifiers: if id.is_emulator() {
            Modifiers::CONTROL
        } else {
            Modifiers::META
        },
        key: Key::Char('v'),
    })
}

/// The signs of a US keyboard from the code 45 on, but for the one no such keyboard has, each
/// without and with Shift.
const SIGNS: [(u8, char, char); 11] = [
    (45, '-', '_'),
    (46, '=', '+'),
    (47, '[', '{'),
    (48, ']', '}'),
    (49, '\\', '|'),
    (51, ';', ':'),
    (52, '\'', '"'),
    (53, '`', '~'),
    (54, ',', '<'),
    (55, '.', '>'),
    (56, '/', '?'),
];
/// The digits' signs with Shift, from 1 to 0.
const OVER_DIGITS: &str = "!@#$%^&*()";

/// The code of the key that types `c`, and whether Shift is held.
fn of_character(c: char) -> Option<(u8, bool)> {
    let after = |first: u8, at: usize| u8::try_from(at).ok().map(|at| first + at);
    match c {
        'a'..='z' => Some((4 + (c as u8 - b'a'), false)),
        'A'..='Z' => Some((4 + (c as u8 - b'A'), true)),
        '1'..='9' => Some((30 + (c as u8 - b'1'), false)),
        '0' => Some((39, false)),
        ' ' => Some((44, false)),
        _ => match OVER_DIGITS.find(c) {
            Some(at) => Some((after(30, at)?, true)),
            None => SIGNS.iter().find_map(|&(code, plain, shifted)| {
                (c == plain || c == shifted).then_some((code, c == shifted))
            }),
        },
    }
}

fn of_named(key: NamedKey) -> Option<u8> {
    Some(match key {
        NamedKey::Return => 40,
        NamedKey::Escape => 41,
        NamedKey::Backspace => 42,
        NamedKey::Tab => 43,
        NamedKey::Insert => 73,
        NamedKey::Home => 74,
        NamedKey::PageUp => 75,
        NamedKey::Delete => 76,
        NamedKey::End => 77,
        NamedKey::PageDown => 78,
        NamedKey::Right => 79,
        NamedKey::Left => 80,
        NamedKey::Down => 81,
        NamedKey::Up => 82,
        NamedKey::F(n @ 1..=12) => 57 + n,
        NamedKey::F(n @ 13..=24) => 91 + n,
        NamedKey::F(_) => return None,
    })
}

#[cfg(test)]
mod tests;
