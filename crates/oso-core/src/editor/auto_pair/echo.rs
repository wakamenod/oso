//! What typing does at the ends of an empty echo in a Blade template (ADR 0372, step 5): `SPC` between
//! `{{` and `}}` puts a space on both sides, `DEL` takes them back, and the closer typed over what oso
//! brought gives just what was typed.
//!
//! Must not depend on: `command` or `keymap`; it reads the text around one cursor.
//!
//! - Only the text next to the cursor counts, so a comment's `{{--` is none, and an echo that Blade
//!   leaves as text is one here too.
//! - At `{!!|}`, which is what typing `{!!` leaves, `SPC` brings the `!!` too.
//! - A `!` typed always goes in, as `!$x` and `!==` are PHP. Only the `}` after a typed `!!` closes: `!!}`
//!   is never PHP.

use std::ops::Range;

use crate::rope::Rope;

/// The most bytes read on one side of the cursor.
const REACH: usize = 4;

/// What a key does at one cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// `SPC`: goes in with the text it brings after it, the cursor between, before closing braces.
    Open(&'static str),
    /// `}`: takes what was brought before it, this many bytes, and steps over the brace after that.
    Close(usize),
}

/// The text before and after `offset`, [`REACH`] bytes of each or a little more.
fn around(rope: &Rope, offset: usize) -> (String, String) {
    (
        (rope.chunks_in_range(offset.saturating_sub(REACH)..offset)).collect(),
        (rope.chunks_in_range(offset..offset.saturating_add(REACH))).collect(),
    )
}

/// What `typed` does at `offset`, if anything but going in. `brought` says whether typing brought the
/// character at a place.
pub(super) fn change(
    typed: char,
    rope: &Rope,
    offset: usize,
    brought: impl Fn(usize) -> bool,
) -> Option<Change> {
    if !matches!(typed, ' ' | '}') {
        return None;
    }
    let (before, after) = around(rope, offset);
    if typed == ' ' {
        let both = before.ends_with("{{") && after.starts_with("}}")
            || before.ends_with("{!!") && after.starts_with("!!}");
        let raw = before.ends_with("{!!") && after.starts_with('}');
        return (both.then_some(Change::Open(" "))).or(raw.then_some(Change::Open(" !!")));
    }
    if !brought(offset) {
        return None;
    }
    if after.starts_with(" }}") {
        Some(Change::Close(1))
    } else if before.ends_with("!!") && after.starts_with(" !!}") {
        Some(Change::Close(3))
    } else {
        None
    }
}

/// What `DEL` at `offset` deletes between the two spaces of an empty echo: both, and the `!!` after them
/// if typing brought it.
pub(super) fn emptied(
    rope: &Rope,
    offset: usize,
    brought: impl Fn(usize) -> bool,
) -> Option<Range<usize>> {
    let (before, after) = around(rope, offset);
    let raw = before.ends_with("{!! ") && after.starts_with(" !!}");
    if raw && (offset..offset + 3).all(brought) {
        return Some(offset - 1..offset + 3);
    }
    let both = raw || before.ends_with("{{ ") && after.starts_with(" }}");
    both.then(|| offset - 1..offset + 1)
}
