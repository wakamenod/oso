//! What an agent's act does to a device (ADR 0357, step 8; ADR 0380, step 7): its words for the log and the
//! answer, and which device has what it takes.
//!
//! Must not depend on: the app, or how an act is done.

use oso_device::message::Button;

use super::kept::Thing;
use crate::app::device::look::kind_said;
use crate::app::device::which::DeviceId;
use crate::channel::protocol::device::{Act, Way};

const NO_BUTTON: &str = "This device has no such button: only Android has Back and Recents";
const NO_ELEMENTS: &str = "oso knows no elements on an Android device yet: `home`, `back`, `recents` and `scroll` without an element work";

/// Why the device `id` cannot do `act`, whatever it shows.
pub(super) fn lacks(id: &DeviceId, act: &Act) -> Option<&'static str> {
    match (id, act) {
        (DeviceId::Simulator(_), Act::Back | Act::Recents) => Some(NO_BUTTON),
        (DeviceId::Emulator(_), Act::Tap(_) | Act::Type { .. } | Act::Scroll(_, Some(_))) => {
            Some(NO_ELEMENTS)
        }
        (DeviceId::Simulator(_) | DeviceId::Emulator(_), _) => None,
    }
}

/// What an act does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Doing {
    Tap(Thing),
    /// Its text is [`super::Acting::text`].
    Type(Thing),
    Scroll(Way, Option<Thing>),
    Press(Button),
}

impl Doing {
    pub(super) fn thing(self) -> Option<Thing> {
        match self {
            Self::Tap(thing) | Self::Type(thing) => Some(thing),
            Self::Scroll(_, thing) => thing,
            Self::Press(_) => None,
        }
    }

    /// As it is asked for.
    pub(super) fn asked(self) -> String {
        self.said(["tap", "type", "scroll", ""])
    }

    /// As it was done.
    pub(super) fn done(self) -> String {
        self.said(["tapped", "typed", "scrolled", "pressed "])
    }

    /// As the log and the answer have it, with `verbs` for each act.
    fn said(self, [tap, types, scroll, press]: [&str; 4]) -> String {
        let of = |thing: Thing| kind_said(thing.kind);
        match self {
            Self::Tap(thing) => format!("{tap}: {}", of(thing)),
            Self::Type(thing) => format!("{types}: {}", of(thing)),
            Self::Scroll(way, thing) => {
                format!("{scroll} {}: {}", said(way), thing.map_or("screen", of))
            }
            Self::Press(button) => format!("{press}{}", name(button)),
        }
    }

    /// Of the words for a scroll and for a text, those for this one.
    pub(super) fn cut(self, [scroll, text]: [&'static str; 2]) -> &'static str {
        match self {
            Self::Type(_) => text,
            _ => scroll,
        }
    }
}

fn name(button: Button) -> &'static str {
    match button {
        Button::Home => "home",
        Button::Lock => "lock",
        Button::Back => "back",
        Button::Recents => "recents",
    }
}

fn said(way: Way) -> &'static str {
    let its = Way::ALL.into_iter().find(|(_, its)| *its == way);
    its.map_or("", |(word, _)| word)
}
