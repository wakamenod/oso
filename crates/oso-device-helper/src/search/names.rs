//! What is on a device's screen, with its names, for an agent the device is lent to (ADR 0357,
//! step 7): the ways of a search, down and point by point, with all that has a name; and whether a thing
//! of it is still there as it was, before the agent's act on it (step 8).
//!
//! Must not depend on: how the device is asked, who looks, or how the answer goes to oso.
//!
//! - **No value of a field is ever given.** An ordinary field is asked for its value too, only to
//!   leave out each name on, in or around it that holds the value or a part of it: an app may merge
//!   both, and may shorten the value then. The values are gone when the look ends, and go nowhere else.
//! - Of a password field only the kind and the place are known here: even a hidden value would tell
//!   how long it is. So what holds one has no name either, and what lies in one is left out.
//! - A text of nothing but the signs that stand for hidden letters is told nowhere: the field it is in
//!   may never have been seen, where another process draws it.
//! - The keys of the device's own keyboard are left out, as they are in a search.
//! - What a look found is kept without its names: of each there is a number made with a key of that look,
//!   which tells whether another name is the same and nothing else. A password field has none, nor has
//!   what holds one, so of those the kind and the place alone say that they are the same.
//! - What a look that was cut short did not get to is left out, as is what is covered.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

use oso_device::message::{Kind, MAX_NAME, MAX_PLACES, Name, Named};

use super::{
    Element, Fault, Found, Frame, Id, LOOKS, Look, Service, Thing, Wait, Wants, first_word,
    look_again, points, traits, walk,
};

/// How long the whole may take once the app in front said a first word. The way down and the points
/// have half of it.
const WHOLE: Duration = Duration::from_secs(3);

/// What the service says of an element in words.
#[derive(Default, PartialEq, Eq)]
pub struct Says {
    pub name: String,
    /// Its value, in each way it is told; none if it was not asked for.
    pub values: Vec<String>,
    /// The value goes on where it was not read any more.
    pub cut: bool,
}

/// What a look found.
pub struct Names {
    /// From the top to the bottom.
    pub all: Vec<Named>,
    /// The whole screen was looked at in the time there was.
    pub whole: bool,
    /// Something moved, and is not among them.
    pub moved: bool,
    pub kept: Kept,
}

/// What [`still_named`] needs of a look.
#[derive(Default)]
pub struct Kept {
    found: Found,
    /// Each thing told, in the same order, and its name's number if it was asked for one.
    things: Vec<(Thing, Option<u64>)>,
    key: RandomState,
}

impl Kept {
    /// The thing `at` of what the look told, if it takes text, and whether it is a password field.
    pub(super) fn field(&self, at: u16) -> Option<(Id, bool)> {
        let (thing, _) = self.things.get(usize::from(at))?;
        (thing.kind.is_field()).then_some((thing.id, thing.kind == Kind::PasswordField))
    }
}

/// A field, and what must be in no name.
struct Field {
    frame: Frame,
    /// What it holds; `None` for a password field, which is not asked.
    says: Option<Says>,
}

const WANTS: Wants = Wants {
    kind: |element| {
        let key = element.traits & traits::KEYBOARD_KEY != 0;
        (!element.remote && !key).then(|| element.kind())
    },
    one_a_place: false,
};

/// Finds what is on the screen, with its names, until `stopped`.
///
/// # Errors
///
/// If the service did not answer before anything was found for sure, or it was stopped.
pub fn names(service: &mut dyn Service, stopped: &dyn Fn() -> bool) -> Result<Names, Fault> {
    let last = first_word(service, stopped)?;
    let start = service.now();
    let until = last.min(start + WHOLE);
    let (finds, wait) = (start + (until - start) / 2, Wait { until, stopped });
    let mut found = Found::default();
    let down = walk(service, &mut found, WANTS, finds, wait)?;
    found.whole = down && points(service, &mut found, WANTS, finds, wait)?;
    // Past that many, there are some nobody noted.
    let all = found.things.len() < MAX_PLACES;
    let things = without_what_fields_hold(found.take_sorted());
    // What was not gone into may hold a field nobody knows of.
    let known = |thing: &Thing| found.whole || thing.kind != Kind::Other;
    let things: Vec<_> = things.into_iter().filter(known).collect();
    let fields = fields(service, &things, wait)?;
    let mut names = Names {
        all: Vec::new(),
        whole: found.whole,
        moved: false,
        kept: Kept::default(),
    };
    let mut there: Vec<Frame> = Vec::new();
    for thing in things {
        if service.now() >= until {
            names.whole = false;
            break;
        }
        let (named, said) = match named(service, &thing, &fields, wait) {
            Ok(named) => named,
            Err(Fault::Silent) if !there.is_empty() => {
                names.whole = false;
                break;
            }
            Err(fault) => return Err(fault),
        };
        let plain = !presses(thing.kind);
        let again = plain && there.iter().any(|its| its.is_near(thing.shown, 0.5));
        let says_nothing = matches!(thing.kind, Kind::Text | Kind::Other);
        if again || (says_nothing && named.name.as_str().is_empty()) {
            continue;
        }
        match look_again(service, &found, &thing, wait) {
            Ok(Look::There) => {
                there.push(thing.shown);
                names.all.push(named);
                let said = said.map(|name| names.kept.key.hash_one(name));
                names.kept.things.push((thing, said));
            }
            Ok(Look::Moved) => names.moved = true,
            Ok(Look::Covered) => {}
            Err(Fault::Silent) if !there.is_empty() => {
                names.whole = false;
                break;
            }
            Err(fault) => return Err(fault),
        }
    }
    names.whole &= all;
    names.kept.found = found;
    Ok(names)
}

/// Whether the thing `at` of what a look told is there as it was: in its place with nothing over it,
/// to be used, of the same kind and with the same name.
///
/// # Errors
///
/// If the service did not answer in [`LOOKS`], or it was stopped.
pub fn still_named(
    service: &mut dyn Service,
    kept: &Kept,
    at: u16,
    stopped: &dyn Fn() -> bool,
) -> Result<bool, Fault> {
    let Some((thing, said)) = kept.things.get(usize::from(at)) else {
        return Ok(false);
    };
    let until = service.now() + LOOKS;
    let wait = Wait { until, stopped };
    let Some(now) = service.element(thing.id, wait)? else {
        return Ok(false);
    };
    if now.is_disabled() || now.kind() != thing.kind {
        return Ok(false);
    }
    if let Some(said) = said {
        let name = service.says(thing.id, false, wait)?.name;
        if kept.key.hash_one(&name) != *said {
            return Ok(false);
        }
    }
    // The place last, as it is what is touched.
    Ok(look_again(service, &kept.found, thing, wait)? == Look::There)
}

/// Whether a thing of this kind is there to be pressed or typed in.
fn presses(kind: Kind) -> bool {
    !matches!(kind, Kind::Text | Kind::Picture | Kind::Other)
}

/// `things` without the text in a field, which is its value, and without what a password field is in
/// or holds that says it is a field too.
fn without_what_fields_hold(things: Vec<Thing>) -> Vec<Thing> {
    let fields: Vec<_> = (things.iter())
        .filter(|thing| thing.kind.is_field())
        .map(|thing| (thing.id, thing.frame, thing.kind))
        .collect();
    let stays = |thing: &Thing| {
        !fields.iter().any(|&(id, frame, kind)| {
            let held = frame.holds(thing.frame);
            id != thing.id
                && match thing.kind {
                    Kind::Field => {
                        kind == Kind::PasswordField && (held || thing.frame.holds(frame))
                    }
                    other => held && !presses(other),
                }
        })
    };
    things.into_iter().filter(stays).collect()
}

/// The fields among `things`, with what the ordinary ones say.
fn fields(
    service: &mut dyn Service,
    things: &[Thing],
    wait: Wait<'_>,
) -> Result<HashMap<Id, Field>, Fault> {
    let mut fields = HashMap::new();
    for thing in things.iter().filter(|thing| thing.kind.is_field()) {
        let says = match thing.kind {
            Kind::PasswordField => None,
            _ => Some(service.says(thing.id, true, wait)?),
        };
        let frame = thing.frame;
        fields.insert(thing.id, Field { frame, says });
    }
    Ok(fields)
}

/// The thing as it is told, with a name only if that holds nothing of a field's, and all of its name
/// as the service says it, if it was asked.
fn named(
    service: &mut dyn Service,
    thing: &Thing,
    fields: &HashMap<Id, Field>,
    wait: Wait<'_>,
) -> Result<(Named, Option<String>), Fault> {
    let its_own = fields.get(&thing.id);
    let around = |field: &&Field| field.says.is_none() && thing.frame.holds(field.frame);
    let (mut name, mut on, mut asked) = (String::new(), None, true);
    if let Some(field) = its_own {
        match &field.says {
            Some(says) => name.clone_from(&says.name),
            None => asked = false,
        }
    } else if !fields.values().any(|field| around(&field)) {
        let switch = thing.kind == Kind::Switch;
        let says = service.says(thing.id, switch, wait)?;
        name = says.name;
        on = says.values.iter().find_map(|value| match value.trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        });
    } else {
        asked = false;
    }
    let said = asked.then(|| name.clone());
    let told = (fields.values())
        .filter(|field| field.frame.meets(thing.frame))
        .filter_map(|field| field.says.as_ref())
        .any(|says| says.cut || says.values.iter().any(|value| has(&name, value)));
    if told || is_mask(&name) {
        name.clear();
    }
    let named = Named {
        place: thing.place,
        kind: thing.kind,
        name: Name::new(&name),
        on,
        chosen: thing.chosen,
        disabled: thing.disabled,
    };
    Ok((named, said))
}

/// Whether `name` is made of nothing but signs that stand for hidden letters, and spaces.
fn is_mask(name: &str) -> bool {
    let name = plain(name);
    let sign = |c| {
        matches!(
            c,
            // Bullets, circles and dots in the middle of a line, large and small, and asterisks.
            '*' | '\u{b7}'
                | '\u{2022}'
                | '\u{2024}'
                | '\u{2027}'
                | '\u{2219}'
                | '\u{22c5}'
                | '\u{25a0}'
                | '\u{25aa}'
                | '\u{25cb}'
                | '\u{25cf}'
                | '\u{25e6}'
                | '\u{25fc}'
                | '\u{25fe}'
                | '\u{2b24}'
                | '\u{26ab}'
                | '\u{2217}'
                | '\u{2731}'
                | '\u{204e}'
                | '\u{fe61}'
                | '\u{ff0a}'
                | '\u{30fb}'
                | '\u{ff65}'
                | '\u{fffc}'
                | ' '
        )
    };
    !name.is_empty() && name.chars().all(sign)
}

/// How many characters in a row of a longer value make a name one that holds it.
const RUN: usize = 8;

/// Whether `name` holds `value`: of a long one any [`RUN`] characters in a row, as an app may show a
/// part of it, and one of a letter or two only as a word, as any name has its letters.
fn has(name: &str, value: &str) -> bool {
    let (name, value) = (plain(name), plain(value));
    if value.chars().nth(2).is_some() {
        if value.chars().nth(RUN).is_none() {
            return name.contains(&value);
        }
        // What is past what is told of a name needs no look, but for a run that begins before.
        let name: Vec<_> = name.chars().take(MAX_NAME + RUN).collect();
        return (name.windows(RUN)).any(|run| value.contains(&run.iter().collect::<String>()));
    }
    let edges = |at: usize| {
        let before = name[..at].chars().next_back();
        let after = name[at + value.len()..].chars().next();
        before.into_iter().chain(after)
    };
    !value.is_empty()
        && (name.match_indices(&value)).any(|(at, _)| !edges(at).any(char::is_alphanumeric))
}

/// `text` as it is compared: small letters, one space for all that is between words, and none of the
/// characters that show nothing.
fn plain(text: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let text: String = (text.chars().filter(|&c| !hidden(c)))
        .map(|c| if c.is_control() { ' ' } else { c })
        .flat_map(char::to_lowercase)
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Frame {
    /// Whether `other` lies in it, or is as large.
    fn holds(self, other: Self) -> bool {
        self.x <= other.x + 0.5
            && self.y <= other.y + 0.5
            && self.x + self.width >= other.x + other.width - 0.5
            && self.y + self.height >= other.y + other.height - 0.5
    }

    /// Whether they have a part of the screen in common.
    fn meets(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

impl Element {
    /// It cannot be used now.
    pub(super) fn is_disabled(&self) -> bool {
        !self.enabled || self.traits & traits::NOT_ENABLED != 0
    }

    /// What it is.
    pub(super) fn kind(&self) -> Kind {
        use super::{role, subrole};
        let has = |bits: u64| self.traits & bits != 0;
        match (self.role, self.subrole) {
            (_, subrole::SECURE_TEXT_FIELD) => Kind::PasswordField,
            (role::TEXT_FIELD | role::TEXT_AREA, _) | (_, subrole::SEARCH_FIELD) => Kind::Field,
            (_, subrole::SWITCH) | (role::CHECK_BOX, _) => Kind::Switch,
            (_, subrole::TAB_BUTTON) => Kind::Tab,
            (role::LINK, _) => Kind::Link,
            (role::BUTTON | role::RADIO_BUTTON | role::POP_UP_BUTTON, _) => Kind::Button,
            _ if has(traits::LINK) => Kind::Link,
            _ if has(traits::BUTTON) => Kind::Button,
            _ if has(traits::PICTURE) => Kind::Picture,
            _ if has(traits::TEXT) => Kind::Text,
            _ => Kind::Other,
        }
    }
}
