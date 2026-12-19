//! Text cut to a number of cells, for the modeline and the echo area: its start kept with
//! [`CUT`] after it, its end with [`CUT`] before it, or both ends with [`CUT`] between them, as a
//! buffer's name is cut (ADR 0300), a cluster whole.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use crate::display_map::text_clusters;
use crate::editor::messages::CUT;

/// Adds `name` to `out`, ended by [`CUT`] if it would take more than `cells` cells.
/// A cluster stays whole.
pub(super) fn push_cut(out: &mut String, name: &str, cells: usize) {
    push_cut_from(out, out.len(), name, cells);
}

/// Adds `name` to `out`, then cuts what `out` holds from the byte `start` on to `cells` cells,
/// as [`keep_start_from`] does.
pub(super) fn push_cut_from(out: &mut String, start: usize, name: &str, cells: usize) {
    out.push_str(name);
    keep_start_from(out, start, cells);
}

/// Cuts the end of what `out` holds from the byte `start` on and puts [`CUT`] there if it takes
/// more than `cells` cells, so that its start shows; a cluster stays whole. It is measured as one
/// span, as it is drawn: a mark at a text's start joins a space before it in the same span, and
/// what the mark's cluster then holds can take other cells than the text alone would.
pub(in crate::editor) fn keep_start_from(out: &mut String, start: usize, cells: usize) {
    let mut used = 0;
    let mut keep = 0;
    let cut = text_clusters(&out[start..], 0).find_map(|cluster| {
        used += cluster.cells;
        if used > cells {
            return Some(keep);
        }
        if used < cells {
            keep = cluster.offset + cluster.text.len();
        }
        None
    });
    if let Some(keep) = cut {
        out.truncate(start + keep);
        out.push(CUT);
    }
}

/// Cuts the middle of what `out` holds from the byte `start` on and puts [`CUT`] there if it takes
/// more than `cells` cells, as [`crate::minibuffer::cut_middle`] cuts it (ADR 0300).
pub(super) fn keep_middle_from(out: &mut String, start: usize, cells: usize) {
    let Some((head, tail)) = crate::minibuffer::cut_middle(&out[start..], cells) else {
        return;
    };
    let (head_end, tail_start) = (start + head.len(), out.len() - tail.len());
    let mark = if cells > 0 {
        crate::minibuffer::CUT
    } else {
        ""
    };
    out.replace_range(head_end..tail_start, mark);
}

/// Cuts the start of `out` and puts [`CUT`] there if it takes more than `cells` cells, so that
/// its end shows; a cluster stays whole.
pub(in crate::editor) fn keep_end(out: &mut String, cells: usize) {
    keep_end_from(out, 0, cells);
}

/// As [`keep_end`], for what `out` holds from the byte `start` on.
pub(in crate::editor) fn keep_end_from(out: &mut String, start: usize, cells: usize) {
    let all = text_cells(&out[start..]);
    if all <= cells {
        return;
    }
    // One cell is the mark's.
    let over = all + 1 - cells;
    let kept = text_clusters(&out[start..], 0)
        .find(|cluster| cluster.column >= over)
        .map_or(out.len() - start, |cluster| cluster.offset);
    out.replace_range(start..start + kept, "");
    if cells > 0 {
        out.insert(start, CUT);
    }
}

/// The cells `text` takes: its bytes when they are all printable ASCII, each a cell.
pub(super) fn text_cells(text: &str) -> usize {
    if text.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        return text.len();
    }
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}
