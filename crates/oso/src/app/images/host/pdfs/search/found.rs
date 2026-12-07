//! Where a PDF search's matches are on a page (ADR 0231, step 6b): each match of the search's
//! regex in the page's text, as the parts of the page its characters are drawn in, one a line;
//! and which match is the first at or after a point, or the last at or before it.
//!
//! Must not depend on: the host, the viewer, the editor or the frame; it reads a page's text and
//! a regex.
//!
//! - Matches are ordered by where they start, top to bottom, then left to right, as pdf-tools
//!   sorts them.
//! - A match's area on a line is the union of its characters' boxes there: a character whose
//!   box shares no height with the area before starts a new one. Characters drawn nowhere, such
//!   as the line breaks PDFKit adds, add nothing, and a match of only those is left out.
//! - Areas are fractions of the page as its pixels are, before a view turns it: left, top,
//!   right and bottom.
//! - The occur list (step 6c) takes each match with where it is in the text, for its line.

use std::ops::Range;

use oso_view::message::{CharBox, PageText};
use regex::Regex;

/// One match: the parts of the page it covers, one a line, never none.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app::images) struct Found {
    pub(in crate::app::images) areas: Vec<[f32; 4]>,
}

impl Found {
    /// Its first area, where it starts.
    pub(super) fn start(&self) -> [f32; 4] {
        self.areas[0]
    }
}

/// Every match of `regex` in `page`, from the top, then the left.
pub(super) fn matches(regex: &Regex, page: &PageText) -> Vec<Found> {
    each_match(regex, page, usize::MAX)
        .into_iter()
        .map(|(_, found)| found)
        .collect()
}

/// The first `most` matches of `regex` in `page`, each with where it is in the page's text, in
/// bytes, from the top, then the left.
pub(super) fn each_match(
    regex: &Regex,
    page: &PageText,
    most: usize,
) -> Vec<(Range<usize>, Found)> {
    // Where each character starts, in bytes, for a match's characters.
    let starts: Vec<usize> = page.text.char_indices().map(|(at, _)| at).collect();
    let index = |byte: usize| starts.partition_point(|&at| at < byte);
    let mut found: Vec<(Range<usize>, Found)> = regex
        .find_iter(&page.text)
        .filter_map(|found| {
            let boxes = page.boxes.get(index(found.start())..index(found.end()))?;
            let areas = areas(boxes);
            (!areas.is_empty()).then_some((found.range(), Found { areas }))
        })
        .take(most)
        .collect();
    found.sort_by(|(_, a), (_, b)| {
        let (a, b) = (a.start(), b.start());
        (a[1].total_cmp(&b[1])).then(a[0].total_cmp(&b[0]))
    });
    found
}

/// The areas `boxes` cover, one a line.
fn areas(boxes: &[CharBox]) -> Vec<[f32; 4]> {
    let mut areas: Vec<[f32; 4]> = Vec::new();
    for char_box in boxes.iter().filter(|char_box| !char_box.is_empty()) {
        let [left, top, right, bottom] = fractions(*char_box);
        match areas.last_mut() {
            Some(area) if top < area[3] && bottom > area[1] => {
                *area = [
                    area[0].min(left),
                    area[1].min(top),
                    area[2].max(right),
                    area[3].max(bottom),
                ];
            }
            _ => areas.push([left, top, right, bottom]),
        }
    }
    areas
}

/// `char_box`'s sides as fractions of the page.
fn fractions(char_box: CharBox) -> [f32; 4] {
    let unit = f32::from(CharBox::UNIT);
    [
        f32::from(char_box.left) / unit,
        f32::from(char_box.top) / unit,
        f32::from(char_box.right) / unit,
        f32::from(char_box.bottom) / unit,
    ]
}

/// The first match that starts at or after `(x, y)`, a point of the page as a fraction of it,
/// below it or on its line and right of it; or if `backward`, the last that starts at or before
/// it, above it or on its line and left of it.
pub(super) fn nearest(found: &[Found], (x, y): (f32, f32), backward: bool) -> Option<usize> {
    if backward {
        found.iter().rposition(|found| {
            let [left, top, _, bottom] = found.start();
            bottom < y || (top < y && left <= x)
        })
    } else {
        found.iter().position(|found| {
            let [left, top, _, bottom] = found.start();
            top > y || (bottom > y && left >= x)
        })
    }
}

/// Where a search goes on from `found`, the match it is on: forward from its start, or back
/// from its start's bottom left, so that the same match is the nearest either way.
pub(super) fn from_match(found: &Found, backward: bool) -> (f32, f32) {
    let [left, top, _, bottom] = found.start();
    (left, if backward { bottom } else { top })
}

#[cfg(test)]
mod tests;
