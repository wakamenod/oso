//! An agent's text for a field of the device lent to it (ADR 0357, step 8), on the UI thread: its keys, the
//! way to the helper, which types it, and what came of that.
//!
//! Must not depend on: a helper's process, or how the text is typed.
//!
//! - The text is here only until it goes to the helper, and is in no log, answer or echo.
//! - The device's buffer counts as one that may hold secrets while the helper types.
//! - One that the person's use ends leaves the device's keyboard as it is. After any other end the helper
//!   puts back the one before.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};
use oso_device::message::{Kind, TextOver};

use super::kept::Thing;
use super::{App, CUT_SHORT, Doing, Stage};
use crate::app::device::keys::typed;
use crate::app::device::live::{Does, Text};
use crate::channel::protocol::device::Act;

/// How long the helper may take: it ends by itself a little before.
const TYPES: Duration = Duration::from_secs(50);

const NO_FIELD: &str = "Only a field or a password field takes a text";
const NO_FOCUS: &str = "The field did not take the keys";
const NO_ENGLISH: &str = "The device has no English keyboard that oso can switch to";
pub(super) const PARTLY: &str = "Not all was typed: look again";

/// The keys of the text `act` types, if it does. The channel took only characters there are keys for.
pub(super) fn text_of(act: &Act) -> Option<Text> {
    let Act::Type { text, enter, .. } = act else {
        return None;
    };
    let key = |key| {
        typed(KeyPress {
            modifiers: Modifiers::NONE,
            key,
        })
    };
    let enter = enter.then_some(Key::Named(NamedKey::Return));
    let keys = text.as_str().chars().map(Key::Char).chain(enter);
    Some(Text(keys.filter_map(key).collect()))
}

/// `thing`, if it takes a text.
pub(super) fn field(thing: Thing) -> Result<Thing, &'static str> {
    match thing.kind {
        Kind::Field | Kind::PasswordField => Ok(thing),
        _ => Err(NO_FIELD),
    }
}

impl App {
    /// The field `thing` was just tapped: the helper types the text of the act of this number into it.
    pub(super) fn types_into(&mut self, number: u64, thing: Thing, now: Instant) {
        let mut open = self.devices.acts.open.iter_mut();
        let Some(acting) = open.find(|its| its.number == number) else {
            return;
        };
        let (buffer, until) = (acting.buffer, now + TYPES);
        acting.stage = Stage::Types(until);
        let text = acting.text.take().unwrap_or(Text(Vec::new()));
        self.devices.lending.types(buffer, Some(until));
        self.editor.set_device_typed_by_agent(buffer, true);
        let at = thing.at;
        let does = Does::Type { number, at, text };
        (self.devices).ask_kept(buffer, (thing.run, thing.look), does);
    }

    /// The text of the act of this number is over.
    pub(in crate::app::device) fn act_typed(&mut self, number: u64, how: TextOver, now: Instant) {
        let its = (self.devices.acts.open.iter())
            .find(|its| its.number == number && matches!(its.stage, Stage::Types(_)));
        let Some((buffer, doing)) = its.map(|its| (its.buffer, its.doing)) else {
            return;
        };
        let how = match how {
            TextOver::All => Ok(()),
            TextOver::Partly if self.person_uses(buffer, now) => Err(doing.cut(CUT_SHORT)),
            TextOver::Partly => Err(PARTLY),
            TextOver::NoFocus => Err(NO_FOCUS),
            TextOver::NoEnglish => Err(NO_ENGLISH),
        };
        self.act_ends(number, how);
    }

    /// The text that `doing` types is over for the device `buffer` shows, also one the helper still types.
    pub(super) fn typing_ends(&mut self, buffer: BufferId, doing: Doing) {
        self.devices.lending.types(buffer, None);
        self.editor.set_device_typed_by_agent(buffer, false);
        if let Some(thing) = doing.thing() {
            let person = self.person_uses(buffer, Instant::now());
            let does = Does::Stop { person };
            (self.devices).ask_kept(buffer, (thing.run, thing.look), does);
        }
    }
}
