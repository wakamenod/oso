//! The text of an AppKit key event, read with AppKit: the key and its base key as oso takes
//! them (ADR 0033), which `keys` then routes and names with no AppKit call.
//!
//! Must not depend on: the view's state, the run loop or the delegates.

use objc2::rc::{AutoreleasePool, Retained};
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_foundation::{NSString, ns_string};

use super::keys;
use crate::window::{Held, KeyInput, SystemKey};

/// The key `event` is, by the names oso uses, borrowed for as long as `pool`, which must be
/// the innermost autorelease pool.
pub(super) fn key_input<'p>(event: &NSEvent, pool: AutoreleasePool<'p>) -> KeyInput<'p> {
    // A named key needs neither text.
    let (key, base) = match keys::named(event.keyCode()) {
        Some(named) => (SystemKey::Named(named), SystemKey::Named(named)),
        None => {
            let (key, base) = key_texts(event, pool);
            (system_key(key), system_key(base))
        }
    };
    KeyInput {
        key,
        base,
        repeat: event.isARepeat(),
    }
}

/// The text of the key `event` is, and of its base key, borrowed for as long as `pool`
/// (ADR 0033). With Control or Command held, the key is what Shift alone types, or the
/// layout's other reading ([`keys::chosen_key`]). The base key is the key with no modifiers
/// with Control or Option held, and the key itself otherwise. Each reading is asked for once,
/// and the other only when it is needed.
pub(super) fn key_texts<'p>(
    event: &NSEvent,
    pool: AutoreleasePool<'p>,
) -> (Option<&'p str>, Option<&'p str>) {
    let flags = event.modifierFlags();
    let held = keys::held(flags);
    let shift = flags & NSEventModifierFlags::Shift;
    let needs_base = held.contains(Held::CONTROL) || held.contains(Held::ALT);
    let bare = || {
        text_in(
            event.charactersByApplyingModifiers(NSEventModifierFlags::empty()),
            pool,
        )
    };
    if !keys::shift_only(held) {
        let key = text_in(event.characters(), pool);
        return (key, if needs_base { bare() } else { key });
    }
    // With no Shift held, the key Shift alone types is the bare one.
    let unshifted = if needs_base || shift.is_empty() {
        bare()
    } else {
        None
    };
    let shifted = if shift.is_empty() {
        unshifted
    } else {
        text_in(event.charactersByApplyingModifiers(shift), pool)
    };
    let key = keys::chosen_key(shifted, || {
        let other = if held.contains(Held::LOGO) {
            event.charactersByApplyingModifiers(shift | NSEventModifierFlags::Command)
        } else {
            event.characters()
        };
        text_in(other, pool)
    });
    (key, if needs_base { unshifted } else { key })
}

/// `string`'s text, kept until `pool` ends.
fn text_in<'p>(string: Option<Retained<NSString>>, pool: AutoreleasePool<'p>) -> Option<&'p str> {
    let string = string?;
    // SAFETY: `pool` is the innermost autorelease pool here, as the callers of `key_input` make
    // it, which both calls need; `string` is kept in it, NSString's text does not change while
    // it is borrowed, and the key that borrows it lives inside the pool.
    Some(unsafe { Retained::autorelease(string, pool).to_str(pool) })
}

/// A key by the text it types.
pub(super) fn system_key(text: Option<&str>) -> SystemKey<'_> {
    match text {
        Some("") => SystemKey::Dead,
        Some(text) => SystemKey::Character(text),
        None => SystemKey::Unidentified,
    }
}

/// Whether the key is `g` on the layout, whatever is held.
pub(super) fn is_g(event: &NSEvent) -> bool {
    event
        .charactersByApplyingModifiers(NSEventModifierFlags::empty())
        .is_some_and(|text| text.isEqualToString(ns_string!("g")))
}
