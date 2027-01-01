//! A modeline's marker and name.
//!
//! Must not depend on: a window, or what the modeline's other parts say.

use super::super::devices::BEFORE;
use super::GAP;
use super::cut::keep_middle_from;
use crate::buffer::{Buffer, Mode};
use crate::minibuffer::cells_of;

/// `--`, or `**` once modified, with `%` in the first place for a read-only buffer, as Emacs
/// marks them.
pub(super) fn marker(buffer: &Buffer) -> &'static str {
    // A device's picture and a file's previews have no text to change, so no lock says so (ADR
    // 0357, ADR 0360).
    if super::super::devices::is_device(buffer) || super::super::previews::is_previews(buffer) {
        return "--";
    }
    match (buffer.read_only().is_some(), buffer.is_modified()) {
        (false, false) => "--",
        (false, true) => "**",
        (true, false) => "%%",
        (true, true) => "%*",
    }
}

/// Sets `out` to `buffer`'s `marker` and name, cut to `cells`, and a gap: nothing for the
/// spaces pane, whose note names it and says its keys (ADR 0140).
pub(super) fn push_name(
    out: &mut String,
    (buffer, label): (&Buffer, Option<(&str, &str)>),
    marker: &str,
    cells: usize,
) {
    out.clear();
    if buffer.mode() == Mode::Sessions && !buffer.mode_note().is_empty() {
        return;
    }
    out.push_str(marker);
    // A web page beside its site may give its name no cells, and the space before it then goes.
    if cells > 0 {
        out.push(' ');
        // Cut in its middle, keeping its extension (ADR 0300), with the space, which a mark at
        // the name's start joins, as the span is drawn.
        let mut start = marker.len();
        match label {
            Some((what, of)) => {
                // Too wide, a device lent to an agent or folded says that alone, and the cut takes only its name.
                let fits = cells_of(what) + 2 + cells_of(of) <= cells;
                let mut lent = BEFORE.into_iter();
                match lent.find(|lent| !fits && of.starts_with(lent)) {
                    Some(lent) if lent.len() < cells => {
                        out.push_str(of);
                        // From the space before the name on.
                        start += lent.len();
                    }
                    Some(lent) => {
                        // With no room for both, that it is lent, and not how it is folded.
                        let both = lent.trim_end();
                        let first = both.split("  ").next().unwrap_or(both);
                        out.push_str(if both.len() <= cells { both } else { first });
                    }
                    None => {
                        out.push_str(what);
                        out.push_str("  ");
                        out.push_str(of);
                    }
                }
            }
            None => out.push_str(buffer.name()),
        }
        keep_middle_from(out, start, 1 + cells - (start - marker.len()));
    }
    out.push_str(GAP);
}
