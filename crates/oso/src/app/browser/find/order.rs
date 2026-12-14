//! The order of a find's matches over a page's frames (ADR 0313, "Find in frames"): each frame's
//! script counts its own, and says how many come before the element of each child frame it
//! holds; a child frame's matches go there, in document order. This puts them in one row, picks
//! the first, and steps through it, round its ends.
//!
//! Must not depend on: CEF or the page; this only orders what the scripts said.

/// What one frame's script last said, for the order: frame 0 is the main frame, and a child
/// frame's `parent` and `key` say whose element holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Counted {
    /// The frame whose document holds this one's element, `None` for the main frame.
    pub(super) parent: Option<usize>,
    /// How many matches it has.
    pub(super) count: u64,
    /// For each child frame's element in its text, in document order: that frame's index, how
    /// many of its matches come before it, and whether it is at or after where the find began.
    pub(super) slots: Vec<(usize, u64, bool)>,
    /// The main frame's first match at or after where the find began, or backward the last
    /// before, from 1, none that way 0.
    pub(super) chosen: u64,
}

/// A match: its frame and its index there, from 0.
pub(super) type At = (usize, u64);

/// Every match, in document order. A frame whose element no slot names comes after its
/// parent's own; a frame that cannot be reached from the main frame is left out.
pub(super) fn row(frames: &[Counted]) -> Vec<At> {
    let mut out = Vec::new();
    if !frames.is_empty() {
        put(frames, 0, &mut out, 0);
    }
    out
}

/// How deep frames nest at most, past which their matches are left out.
const MOST_DEPTH: usize = 8;

fn put(frames: &[Counted], frame: usize, out: &mut Vec<At>, depth: usize) {
    if depth > MOST_DEPTH {
        return;
    }
    let counted = &frames[frame];
    let mut from = 0;
    let mut placed = Vec::new();
    for &(child, before, _) in &counted.slots {
        let child_of_this = frames.get(child).is_some_and(|c| c.parent == Some(frame));
        if !child_of_this || placed.contains(&child) {
            continue;
        }
        let before = before.clamp(from, counted.count);
        out.extend((from..before).map(|at| (frame, at)));
        from = before;
        placed.push(child);
        put(frames, child, out, depth + 1);
    }
    out.extend((from..counted.count).map(|at| (frame, at)));
    for (child, _) in frames
        .iter()
        .enumerate()
        .filter(|(_, c)| c.parent == Some(frame))
    {
        if !placed.contains(&child) {
            put(frames, child, out, depth + 1);
        }
    }
}

/// Whether `frame` is in an element of the main frame at or after where the main frame's find
/// began (`after`), or before it (`!after`): what decides is the element of its ancestor that
/// the main frame holds, as a child frame's own find begins at its own top. The main frame is
/// neither.
fn side(frames: &[Counted], frame: usize, after: bool) -> bool {
    let mut at = frame;
    for _ in 0..=MOST_DEPTH {
        match frames.get(at).and_then(|counted| counted.parent) {
            None => return false,
            Some(0) => {
                let slot = frames[0].slots.iter().find(|(child, _, _)| *child == at);
                return slot.is_some_and(|&(_, _, is_after)| is_after == after);
            }
            Some(parent) => at = parent,
        }
    }
    false
}

/// The match a find begins at, as one frame's does: forward, the first at or after where it
/// began; backward, the last before; round the end if none is that way.
pub(super) fn first(frames: &[Counted], row: &[At], backward: bool) -> Option<usize> {
    let chosen = frames.first().map_or(0, |main| main.chosen);
    let fits = |&(frame, at): &At| {
        if frame == 0 {
            chosen > 0
                && if backward {
                    at < chosen
                } else {
                    at + 1 >= chosen
                }
        } else {
            side(frames, frame, !backward)
        }
    };
    if backward {
        row.iter().rposition(fits).or(row.len().checked_sub(1))
    } else {
        row.iter().position(fits).or((!row.is_empty()).then_some(0))
    }
}

/// The match after `current` in `row`, or with `backward` the one before, round its ends.
pub(super) fn next(row: &[At], current: usize, backward: bool) -> Option<usize> {
    let len = row.len();
    (len > 0).then(|| {
        if backward {
            (current + len - 1) % len
        } else {
            (current + 1) % len
        }
    })
}

#[cfg(test)]
mod tests;
