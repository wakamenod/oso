//! What the fuzz target checks of copy mode's reads (ADR 0203): within their bound, no trailing
//! space or blank line, and their places on lines of the text, each on a character's boundary.
//!
//! Must not depend on: the thread or a PTY.

use crate::snapshot::Copied;

/// The bound of copy mode's reads in the fuzz: small, so that reads leave out the oldest rows.
pub(super) const MAX: usize = 64 << 10;

/// Panics unless `copied` is as copy mode's read keeps it.
pub(super) fn check(copied: &Copied) {
    assert!(copied.text.len() <= MAX, "a copy past its bound");
    assert!(
        !copied.text.ends_with('\n'),
        "a copy ends with no blank line"
    );
    let lines: Vec<&str> = copied.text.split('\n').collect();
    for place in std::iter::once(copied.view_top).chain(copied.cursor) {
        let line = lines
            .get(place.line)
            .expect("a place on a line of the copy");
        assert!(
            line.is_char_boundary(place.byte),
            "a place inside a character"
        );
    }
    for line in &lines {
        assert!(
            !line.ends_with(' '),
            "a copied line keeps no trailing space"
        );
    }
}
