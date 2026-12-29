//! The hint letters on a device's screen (ADR 0357, step 5): which thing has which, what each key
//! typed at them does, and what is said.
//!
//! Must not depend on: the editor, a window, a thread or a helper: it is told what is typed and what
//! came, and says what to do next.
//!
//! - From `f` on every key comes here, and none runs a command.
//! - What is typed while the screen is searched may be text for a field, a password too. What is said
//!   then tells neither which keys nor how many, and none is ever logged.
//! - The letters typed once they show are said to the person alone: on a device's number pad they could
//!   tell an agent which numbers are pressed.
//! - Only a whole name presses something: the letters after a beginning that only one thing has
//!   belong to its name too, and never to a field.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};
use oso_core::keymap::is_cancel;
use oso_device::client::Found;
use oso_device::message::{NoElements, Place};

use super::keys::{MOST, typed as key_of};
use crate::dispatch::kept::oso_keeps;

/// The letters names are made of, a web page's hints' (ADR 0206, B4b).
const ALPHABET: &[u8] = b"sadfjklewcmpgh";
/// How long a search is waited for. The helper ends one after 4 s, and after 1.5 s unless the app was
/// slow to say its first word.
const SEARCH: Duration = Duration::from_millis(4500);
/// How long the look before a tap is waited for. The helper ends one after 0.5 s.
const LOOK: Duration = Duration::from_secs(1);

const ENDED: &str = "The search ended, and that key did nothing";
const GONE: &str = "The letters are gone, and that key did nothing";
const TOO_MUCH: &str = "Too much was typed: nothing was tapped, and all of it was dropped";
const DROPPED: &str = "What was typed after the letters was dropped";

/// What to do now.
/// It holds what was typed: only tests print it.
#[derive(PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub(super) enum Next {
    Wait,
    /// The letters show: this is said.
    Shows(String),
    /// Others of them show than before, by what is typed: this is said to the person alone.
    Narrows(String),
    /// The helper looks at the thing of this number, which takes text or not.
    Looks(u16, bool),
    /// The thing is tapped, and it is over. A field gets the keys, these first.
    Taps(Place, Vec<KeyPress>),
    /// It is over, with nothing tapped: this is said.
    Ends(String),
}

enum Now {
    /// The screen is searched. What is typed meanwhile.
    Searches(Vec<KeyPress>),
    /// The letters show. What is typed of them.
    Shows(String),
    /// The helper looks at the thing of this number. The keys kept for it, if it is a field, and
    /// whether any were dropped.
    Looks(u16, Vec<KeyPress>, bool),
}

/// The hint letters on one device, from `f` until they are gone.
pub(super) struct Letters {
    now: Now,
    until: Option<Instant>,
    found: Option<Arc<Found>>,
    names: Vec<String>,
}

impl Letters {
    /// The search began at `now`.
    pub(super) fn new(now: Instant) -> Self {
        Self {
            now: Now::Searches(Vec::new()),
            until: Some(now + SEARCH),
            found: None,
            names: Vec::new(),
        }
    }

    /// Whether the screen is searched.
    pub(super) fn searches(&self) -> bool {
        matches!(self.now, Now::Searches(_))
    }

    /// The things whose letters show now, and their letters.
    pub(super) fn shown(&self) -> impl Iterator<Item = (Place, &str)> {
        let begins = match &self.now {
            Now::Shows(typed) => Some(typed),
            _ => None,
        };
        let places = self.found.iter().flat_map(|found| &found.places);
        (places.copied().zip(self.names.iter().map(String::as_str)))
            .filter(move |(_, name)| begins.is_some_and(|begins| name.starts_with(begins.as_str())))
    }

    /// When the device has not answered.
    pub(super) fn until(&self) -> Option<Instant> {
        self.until
    }

    /// `key` was typed at `now`.
    pub(super) fn key(&mut self, key: KeyPress, now: Instant) -> Next {
        let plain = |named| key.modifiers == Modifiers::NONE && key.key == Key::Named(named);
        let (escape, back) = (plain(NamedKey::Escape), plain(NamedKey::Backspace));
        match &mut self.now {
            Now::Searches(_) if is_cancel(key) || escape => Next::Ends("Quit".into()),
            Now::Searches(typed) if back && !typed.is_empty() => {
                typed.pop();
                Next::Wait
            }
            Now::Searches(typed) => {
                let takes = if typed.is_empty() {
                    letter(key).is_some()
                } else {
                    kept(key)
                };
                if !takes {
                    return Next::Ends(ENDED.into());
                }
                if is_full(typed) {
                    return Next::Ends(TOO_MUCH.into());
                }
                typed.push(key);
                Next::Wait
            }
            Now::Shows(_) if is_cancel(key) || escape => Next::Ends("Quit".into()),
            Now::Shows(typed) if back => {
                typed.pop();
                Next::Narrows(says(typed))
            }
            Now::Shows(typed) => {
                let Some(letter) = letter(key) else {
                    return Next::Ends(GONE.into());
                };
                typed.push(letter);
                let typed = typed.clone();
                match self.named(&typed) {
                    Named::One(at) => self.looks(at, Vec::new(), now),
                    Named::Begins => Next::Narrows(says(&typed)),
                    Named::None => Next::Ends("No hint has those letters".into()),
                }
            }
            Now::Looks(..) if is_cancel(key) => Next::Ends("Quit: nothing was tapped".into()),
            Now::Looks(at, typed, _) => {
                let field = (self.found.as_ref())
                    .and_then(|found| found.places.get(usize::from(*at)))
                    .is_some_and(|place| place.is_field());
                if !field {
                    return Next::Ends("Nothing was tapped, and that key did nothing".into());
                }
                if !kept(key) {
                    return Next::Ends("Nothing was tapped, and what was typed was dropped".into());
                }
                if is_full(typed) {
                    return Next::Ends(TOO_MUCH.into());
                }
                typed.push(key);
                Next::Wait
            }
        }
    }

    /// The search of the device `name` came to an end at `now`: what it found, or why it found nothing.
    pub(super) fn found(
        &mut self,
        found: Result<Arc<Found>, NoElements>,
        name: &str,
        now: Instant,
    ) -> Next {
        let Now::Searches(typed) = &mut self.now else {
            return Next::Wait;
        };
        let typed = std::mem::take(typed);
        let ends = |why: String| Next::Ends(and_dropped(why, !typed.is_empty()));
        let found = match found {
            Ok(found) => found,
            Err(NoElements::Silent) => return ends(format!("{name} did not answer")),
            Err(NoElements::Missing) => {
                return ends("This Xcode or macOS does not say what can be pressed".into());
            }
            Err(NoElements::Busy) => {
                return ends(format!(
                    "{name} still owes the answer to a search before: close its window with q, and M-x device-open starts a new helper"
                ));
            }
        };
        let warns = if found.moved {
            Some("The screen moves: some letters may be missing")
        } else if found.whole {
            None
        } else {
            Some("Not the whole screen was searched")
        };
        if found.places.is_empty() {
            let nothing = "Nothing to press was found";
            return ends(
                warns.map_or_else(|| nothing.into(), |warns| format!("{nothing}. {warns}")),
            );
        }
        self.names = names(found.places.len());
        self.found = Some(found);
        self.until = None;
        // The letters at its beginning, as far as they name something.
        let mut begins = String::new();
        for (at, key) in typed.iter().enumerate() {
            let named = letter(*key).map(|letter| {
                begins.push(letter);
                self.named(&begins)
            });
            match named {
                Some(Named::One(thing)) => return self.looks(thing, typed[at + 1..].to_vec(), now),
                Some(Named::Begins) => {}
                Some(Named::None) | None => {
                    return Next::Ends(
                        "No hint has the letters typed: nothing was tapped, and what was typed was dropped"
                            .into(),
                    );
                }
            }
        }
        let next = if begins.is_empty() {
            Next::Shows(warns.map_or_else(
                || "Hint: type its letters (C-g quits)".into(),
                |warns| format!("Hint: type its letters. {warns}"),
            ))
        } else {
            Next::Narrows(says(&begins))
        };
        self.now = Now::Shows(begins);
        next
    }

    /// The helper looked: whether the thing is still there, `None` if the device `name` did not answer.
    pub(super) fn looked(&mut self, there: Option<bool>, name: &str) -> Next {
        let Now::Looks(at, typed, dropped) = &mut self.now else {
            return Next::Wait;
        };
        let place = (self.found.as_ref())
            .and_then(|found| found.places.get(usize::from(*at)).copied())
            .filter(|_| there == Some(true));
        let typed = std::mem::take(typed);
        match place {
            Some(place) => Next::Taps(place, typed),
            None => {
                let why = match there {
                    None => format!("{name} did not answer: nothing was tapped"),
                    Some(_) => "It moved: nothing was tapped".into(),
                };
                Next::Ends(and_dropped(why, *dropped || !typed.is_empty()))
            }
        }
    }

    /// What is said after a tap: that some of what was typed is dropped.
    pub(super) fn dropped(&self) -> Option<&'static str> {
        matches!(self.now, Now::Looks(_, _, true)).then_some(DROPPED)
    }

    /// The device `name` has not answered by [`Self::until`].
    pub(super) fn late(&mut self, name: &str) -> Next {
        match &self.now {
            Now::Searches(typed) => {
                let why = format!("{name} did not answer");
                Next::Ends(and_dropped(why, !typed.is_empty()))
            }
            Now::Shows(_) => Next::Wait,
            Now::Looks(..) => self.looked(None, name),
        }
    }

    /// The thing of number `at` is looked at before its tap, with `typed` after its letters.
    fn looks(&mut self, at: usize, typed: Vec<KeyPress>, now: Instant) -> Next {
        let field = (self.found.as_ref())
            .and_then(|found| found.places.get(at))
            .is_some_and(|place| place.is_field());
        let Ok(at) = u16::try_from(at) else {
            return Next::Wait;
        };
        self.until = Some(now + LOOK);
        self.now = if field {
            Now::Looks(at, typed, false)
        } else {
            Now::Looks(at, Vec::new(), !typed.is_empty())
        };
        Next::Looks(at, field)
    }

    fn named(&self, typed: &str) -> Named {
        if let Some(at) = self.names.iter().position(|name| name == typed) {
            Named::One(at)
        } else if self.names.iter().any(|name| name.starts_with(typed)) {
            Named::Begins
        } else {
            Named::None
        }
    }
}

/// What letters name.
enum Named {
    One(usize),
    Begins,
    None,
}

/// Whether no more keys are kept after `typed`. Dropping the newest alone would give a field a part of
/// what was meant for it.
fn is_full(typed: &[KeyPress]) -> bool {
    u64::try_from(typed.len()).is_ok_and(|typed| typed >= MOST)
}

/// Whether `key`, typed after the letters, is kept as text for a field: a key that goes to a device.
fn kept(key: KeyPress) -> bool {
    let pastes = key.modifiers == Modifiers::META && key.key == Key::Char('v');
    !pastes && !oso_keeps(key) && key_of(key).is_some()
}

/// The letter of a name that `key` types, small.
fn letter(key: KeyPress) -> Option<char> {
    let Key::Char(c) = key.key else {
        return None;
    };
    let c = c.to_ascii_lowercase();
    (key.modifiers == Modifiers::NONE && u8::try_from(c).is_ok_and(|c| ALPHABET.contains(&c)))
        .then_some(c)
}

/// Names for `count` things, all of one length, so that none begins another.
fn names(count: usize) -> Vec<String> {
    let mut length = 1;
    while ALPHABET.len().pow(length) < count {
        length += 1;
    }
    (0..count)
        .map(|n| {
            (0..length)
                .rev()
                .map(|at| char::from(ALPHABET[n / ALPHABET.len().pow(at) % ALPHABET.len()]))
                .collect()
        })
        .collect()
}

fn says(typed: &str) -> String {
    format!("Hint: {}", typed.to_ascii_uppercase())
}

fn and_dropped(why: String, dropped: bool) -> String {
    if dropped {
        format!("{why}, and what was typed was dropped")
    } else {
        why
    }
}

#[cfg(test)]
mod tests;
