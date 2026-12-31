//! The lines of an item's text as they go in (ADR 0379): those after the first take the indentation
//! of the line the item goes in at, then what the server gave them, a tab as one level of the
//! buffer's.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O; this is a pure
//! function over the text.
//!
//! A blank line gets none, unless a stop is on it that the cursor's coming does not indent. A line
//! that is all a stop's text, right after a `{` and with no indentation of its own, is a block's body
//! and goes one level in.

use std::ops::Range;

use crate::indent::Settings;

/// The most bytes an item's text may have once its lines are indented; past it, they go in as they
/// are. A server's text of many short lines could take much more at a deep line.
pub(super) const INDENTED_BYTES_MAX: usize = 256 << 10;

/// A snippet's stops, each its places in the text.
pub(super) type Places = Vec<Vec<Range<usize>>>;

/// `text` with its lines after the first indented past `column`, in `settings`' style, and `stops`
/// moved with it. If `later`, a blank line with a stop is left empty, as the cursor's coming there
/// indents it, and a body's text gets its level here. `None` with one line, or past
/// [`INDENTED_BYTES_MAX`].
pub(super) fn indented(
    text: &str,
    stops: &[Vec<Range<usize>>],
    (column, settings, later): (usize, Settings, bool),
) -> Option<(String, Places)> {
    if !text.contains('\n') {
        return None;
    }
    let mut ends: Vec<usize> = (stops.iter().flatten())
        .flat_map(|place| [place.start, place.end])
        .collect();
    ends.sort_unstable();
    let mut out = String::with_capacity(text.len());
    // Where the text after each line's own indentation starts, before and after.
    let mut starts = Vec::new();
    let mut from = 0;
    let mut opened = false;
    for line in text.split_inclusive('\n') {
        let rest = line.trim_start_matches([' ', '\t']);
        let lead = &line[..line.len() - rest.len()];
        let at = from + lead.len();
        if from == 0 {
            out.push_str(lead);
        } else if !rest.trim_end().is_empty()
            || (!later && holds_one(&ends, from..from + line.len()))
        {
            let tabs = lead.bytes().filter(|&byte| byte == b'\t').count();
            let own = tabs * settings.indent_size() + (lead.len() - tabs);
            let body = later && opened && lead.is_empty() && {
                let all = at..at + rest.trim_end().len();
                stops.iter().flatten().any(|place| *place == all)
            };
            let level = if body { settings.indent_size() } else { 0 };
            out.push_str(&settings.indentation(column + own + level));
        }
        starts.push((from, at, out.len()));
        out.push_str(rest);
        if out.len() > INDENTED_BYTES_MAX {
            return None;
        }
        from += line.len();
        opened = rest.trim_end().ends_with('{');
    }
    // The empty line a text that ends with a break ends in.
    if text.ends_with('\n') {
        if !later && holds_one(&ends, from..from + 1) {
            out.push_str(&settings.indentation(column));
        }
        starts.push((from, from, out.len()));
    }
    let moved = |offset: usize| {
        let line = starts.partition_point(|&(from, ..)| from <= offset);
        (starts.get(line.saturating_sub(1)))
            .map_or(offset, |&(_, at, now)| now + offset.saturating_sub(at))
    };
    let stops = (stops.iter())
        .map(|places| {
            (places.iter())
                .map(|place| moved(place.start)..moved(place.end))
                .collect()
        })
        .collect();
    (out.len() <= INDENTED_BYTES_MAX).then_some((out, stops))
}

/// Whether one of `ends`, sorted, is in `line`.
fn holds_one(ends: &[usize], line: Range<usize>) -> bool {
    let first = ends.partition_point(|&end| end < line.start);
    ends.get(first).is_some_and(|&end| end < line.end)
}

#[cfg(test)]
mod tests;
