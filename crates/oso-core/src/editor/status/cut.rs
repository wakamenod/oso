//! Text cut to a number of cells, for the modeline and the echo area: its start kept with
//! [`CUT`] after it, or its end with [`CUT`] before it, a cluster whole.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use crate::display_map::text_clusters;
use crate::editor::messages::CUT;

/// Adds `name` to `out`, ended by [`CUT`] if it would take more than `cells` cells.
/// A cluster stays whole.
pub(super) fn push_cut(out: &mut String, name: &str, cells: usize) {
    let mut used = 0;
    let mut keep = 0;
    for cluster in text_clusters(name, 0) {
        used += cluster.cells;
        if used > cells {
            out.push_str(&name[..keep]);
            out.push(CUT);
            return;
        }
        if used < cells {
            keep = cluster.offset + cluster.text.len();
        }
    }
    out.push_str(name);
}

/// Cuts the start of `out` and puts [`CUT`] there if it takes more than `cells` cells, so that
/// its end shows; a cluster stays whole.
pub(in crate::editor) fn keep_end(out: &mut String, cells: usize) {
    keep_end_from(out, 0, cells);
}

/// As [`keep_end`], for what `out` holds from the byte `start` on.
pub(super) fn keep_end_from(out: &mut String, start: usize, cells: usize) {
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
