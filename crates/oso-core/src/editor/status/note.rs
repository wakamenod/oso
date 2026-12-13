//! A native session's note in its modeline (ADR 0165, part 3a): its run's state and its status
//! line, parts joined by ` · `, which a narrow modeline drops whole from the right before the
//! buffer's name would go under its least, the first part never: the names of the space and the
//! project, then the position and the mode before it, go first, as it may say that the session may be
//! connected to claude.ai (ADR 0181).
//!
//! Must not depend on: the host's window, threads or I/O; plain text the host notes.
//!
//! - The host joins the parts by [`SEPARATOR`], and lets no part hold a dot like it: a part
//!   that held one could pass for two, and keep a mode that is no more in view.

use std::ops::Range;

use super::{MIN_NAME_CELLS, Status, text_cells};
use crate::buffer::Buffer;
use crate::diagnostic::Severity;

/// The cells a native session's note takes at most.
pub(super) const NATIVE_NOTE_CELLS: usize = 96;
/// What a native session's note joins its parts with.
const SEPARATOR: &str = " · ";

/// The cells of the buffer's name that give way last to what a native session's note starts
/// with, and that a web page's name keeps when no site shows.
pub(super) const LEAST_NAME_CELLS: usize = 8;

/// The cells the buffer's name takes, where the modeline's other parts take `others` of `columns`:
/// its least at the least, once the parts of a native session's note, at `note`, were fitted, and
/// less for the note's first part alone.
pub(super) fn name_cells(
    status: &mut Status,
    note: Option<Range<usize>>,
    others: usize,
    columns: usize,
) -> usize {
    let least = match note {
        Some(_) => LEAST_NAME_CELLS,
        None => MIN_NAME_CELLS,
    };
    let others = fit(status, note, others, columns);
    columns.saturating_sub(others).max(least)
}

/// The cells the modeline's parts other than the name take, `others`, once the parts of a native
/// session's note at `note` in `status`' state that the name's least leaves no room for in
/// `columns` are dropped from it, and then the space, the project, and what is before the note.
fn fit(status: &mut Status, note: Option<Range<usize>>, others: usize, columns: usize) -> usize {
    let over = (others + MIN_NAME_CELLS).saturating_sub(columns);
    let Some(note) = note.filter(|_| over > 0) else {
        return others;
    };
    let start = note.start;
    let before = text_cells(&status.state);
    let bytes = status.state.len();
    let end = note.end;
    drop_parts(&mut status.state, note, over);
    // The toned part stays toned while it is shown: parts are dropped whole.
    let end = end - (bytes - status.state.len());
    status.state_tone = (status.state_tone.take()).filter(|(toned, _)| toned.end <= end);
    // Counted again whole, as a cluster may straddle a part's start.
    let others = others - (before - text_cells(&status.state)).min(others);
    let mut others = drop_names(status, others, MIN_NAME_CELLS, columns);
    if others + MIN_NAME_CELLS > columns {
        let before = text_cells(&status.state);
        status.state.replace_range(..start, "");
        // The mode went with what was before the note.
        status.state_at = super::state::StateAt::default();
        if let Some((toned, _)) = &mut status.state_tone {
            *toned = toned.start - start..toned.end - start;
        }
        others -= (before - text_cells(&status.state)).min(others);
    }
    others
}

/// The cells the modeline's other parts take, `others`, once the space's name, then the
/// project's, are dropped while `kept` more cells would not fit in `columns`.
pub(super) fn drop_names(
    status: &mut Status,
    mut others: usize,
    kept: usize,
    columns: usize,
) -> usize {
    for place in [&mut status.space, &mut status.project] {
        if others + kept > columns {
            others -= text_cells(place).min(others);
            place.clear();
        }
    }
    others
}

/// Drops the parts of the note at `note` in `state` from the right, each whole with the
/// separator before it, until `state` is `over` cells shorter, or one part is left.
fn drop_parts(state: &mut String, note: Range<usize>, over: usize) {
    let mut end = note.end;
    let mut dropped = 0;
    while dropped < over {
        let Some(at) = state[note.start..end].rfind(SEPARATOR) else {
            break;
        };
        let at = note.start + at;
        dropped += text_cells(&state[at..end]);
        end = at;
    }
    state.replace_range(end..note.end, "");
}

/// Where in `state` the part of a native session's note at `note` that `buffer` tones is, with
/// its severity: only while the note there ends as `buffer`'s mode's note does, which the one
/// beside its footer ends as too, so that a note cut to fit tones nothing.
pub(super) fn tone(
    state: &str,
    note: Option<Range<usize>>,
    buffer: &Buffer,
) -> Option<(Range<usize>, Severity)> {
    let (back, severity) = buffer.mode_note_tone()?;
    let note = note?;
    let whole = buffer.mode_note();
    let tail = whole.get(whole.len().checked_sub(back.end)?..)?;
    let shown = state.get(note.clone())?;
    (back.start < back.end && shown.ends_with(tail))
        .then(|| (note.end - back.end..note.end - back.start, severity))
}
