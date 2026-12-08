//! Which lines of a PDF's outline show (ADR 0231, step 5d-2), as Emacs's `outline-mode` hides
//! and shows them in pdf-tools' outline, where every line is a heading one level below the line
//! of two fewer spaces of indent: each line's depth, from 0, and whether it shows.
//!
//! Must not depend on: the editor or the buffer; this works on depths and flags only.
//!
//! - A line's subtree is the lines after it deeper than it, up to the next as shallow.
//! - A top-level line always shows: no change hides one.

/// What `u` says on a top-level entry.
pub(super) const AT_TOP: &str = "Already at top level of the outline";

/// What `f` says past the last sibling.
pub(super) const NO_NEXT: &str = "No following same-level heading";

/// What `b` says before the first sibling.
pub(super) const NO_PREVIOUS: &str = "No previous same-level heading";

/// What `Q` says asked to keep no level.
pub(super) const NO_LEVEL: &str = "Must keep at least one level of headers";

/// The end of `line`'s subtree: the first line after it no deeper than it.
fn subtree_end(depths: &[u8], line: usize) -> usize {
    let depth = depths[line];
    (line + 1..depths.len())
        .find(|&at| depths[at] <= depth)
        .unwrap_or(depths.len())
}

/// The line `line` is under, if it is not at the top.
pub(super) fn parent(depths: &[u8], line: usize) -> Option<usize> {
    let depth = depths[line];
    (0..line).rev().find(|&at| depths[at] < depth)
}

/// `TAB`: hides `line`'s subtree if the line after it shows, else shows its children.
pub(super) fn toggle_children(depths: &[u8], shown: &mut [bool], line: usize) {
    if line + 1 < subtree_end(depths, line) && shown[line + 1] {
        hide_subtree(depths, shown, line);
    } else {
        show_children(depths, shown, line);
    }
}

/// `d`: hides every line of `line`'s subtree.
pub(super) fn hide_subtree(depths: &[u8], shown: &mut [bool], line: usize) {
    let end = subtree_end(depths, line);
    shown[line + 1..end].fill(false);
}

/// `s`: shows every line of `line`'s subtree.
pub(super) fn show_subtree(depths: &[u8], shown: &mut [bool], line: usize) {
    let end = subtree_end(depths, line);
    shown[line..end].fill(true);
}

/// Shows `line` and the lines of its subtree one level below it; the deeper ones stay as they
/// are.
pub(super) fn show_children(depths: &[u8], shown: &mut [bool], line: usize) {
    let below = depths[line].saturating_add(1);
    shown[line] = true;
    for at in line + 1..subtree_end(depths, line) {
        if depths[at] <= below {
            shown[at] = true;
        }
    }
}

/// `Q`: shows the lines of the top `levels` levels, and hides every other.
pub(super) fn hide_sublevels(depths: &[u8], shown: &mut [bool], levels: usize) {
    for (shows, &depth) in shown.iter_mut().zip(depths) {
        *shows = usize::from(depth) < levels;
    }
}

/// Shows `line`, as pdf-tools' `.` does before it goes there: for each line above it that was
/// hidden, from `line` up to the first that showed, the children of the line above that one.
#[cfg(any(unix, windows))]
pub(super) fn open_path(depths: &[u8], shown: &mut [bool], line: usize) {
    let was = shown.to_vec();
    let mut at = line;
    while !was[at] {
        let Some(up) = parent(depths, at) else {
            shown[at] = true;
            return;
        };
        show_children(depths, shown, up);
        at = up;
    }
}

/// `u`: the line `count` levels above `line`, or the top-level one if there are fewer; an error
/// if `line` is at the top already.
pub(super) fn up_heading(depths: &[u8], line: usize, count: isize) -> Result<usize, &'static str> {
    if depths[line] == 0 {
        return Err(AT_TOP);
    }
    let mut at = line;
    for _ in 0..count.max(0) {
        match parent(depths, at) {
            Some(up) => at = up,
            None => break,
        }
    }
    Ok(at)
}

/// `f` or `b`: the line `count` siblings after `line`, or before it if not `forward`, and an
/// error if there are fewer, with the line it got to.
pub(super) fn same_level(
    depths: &[u8],
    line: usize,
    count: isize,
    forward: bool,
) -> (usize, Option<&'static str>) {
    let mut at = line;
    for _ in 0..count.max(0) {
        match sibling(depths, at, forward) {
            Some(next) => at = next,
            None => return (at, Some(if forward { NO_NEXT } else { NO_PREVIOUS })),
        }
    }
    (at, None)
}

/// The next or previous line as deep as `line` under the same one.
fn sibling(depths: &[u8], line: usize, forward: bool) -> Option<usize> {
    let depth = depths[line];
    let found = if forward {
        (line + 1..depths.len()).find(|&at| depths[at] <= depth)
    } else {
        (0..line).rev().find(|&at| depths[at] <= depth)
    };
    found.filter(|&at| depths[at] == depth)
}

/// The runs of hidden lines, each the lines it holds.
pub(super) fn hidden_runs(shown: &[bool]) -> Vec<std::ops::Range<usize>> {
    let mut runs = Vec::new();
    let mut at = 0;
    while at < shown.len() {
        if shown[at] {
            at += 1;
            continue;
        }
        let start = at;
        while at < shown.len() && !shown[at] {
            at += 1;
        }
        runs.push(start..at);
    }
    runs
}

#[cfg(test)]
mod tests;
