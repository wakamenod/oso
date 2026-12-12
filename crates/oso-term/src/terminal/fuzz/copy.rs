//! What the fuzz target checks of copy mode's reads (ADR 0203): within their bound, no trailing
//! space or blank line, and their places on lines of the text, each on a character's boundary;
//! and of the links a snapshot's rows and a copy carry: in order, apart, and on what they cover,
//! with a target as `snapshot::links` takes one (ADR 0120, "OSC 52 writes and links").
//!
//! Must not depend on: the thread or a PTY.

use crate::snapshot::{Copied, Row, links};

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
    let mut end = 0;
    for (range, target) in &copied.links {
        assert!(
            end <= range.start && range.start < range.end,
            "links in order"
        );
        assert!(range.end <= copied.text.len(), "a link within the copy");
        assert!(
            copied.text.is_char_boundary(range.start) && copied.text.is_char_boundary(range.end)
        );
        assert_eq!(links::target(target.as_bytes()), Some(&**target));
        end = range.end;
    }
}

/// Panics unless `row`'s links are in order, apart, on its cells, with targets as they must be.
pub(super) fn check_links(row: &Row) {
    let mut end = 0;
    for link in &row.links {
        let columns = &link.columns;
        assert!(
            end <= columns.start && columns.start < columns.end,
            "links in order"
        );
        assert!(
            usize::from(columns.end) <= row.cells.len(),
            "a link on the row"
        );
        assert_eq!(links::target(link.target.as_bytes()), Some(&*link.target));
        end = columns.end;
    }
}
