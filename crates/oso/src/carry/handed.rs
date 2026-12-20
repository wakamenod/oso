//! How each buffer a restart carries is handed over (ADR 0023, ADR 0047): by its path, with
//! its text, or not at all, and why one cannot be, naming it and quoting none of its text.
//!
//! Must not depend on: the app or the file system; it looks at a buffer.

use oso_core::buffer::{Buffer, BufferId, Mode, Verdict};
use oso_core::editor::{Editor, SCRATCH};

use super::pieces::MAX_CARRIED;

/// How a buffer is handed over.
pub(super) enum Handed<'a> {
    /// An empty `*scratch*`, which needs nothing.
    Nothing,
    /// By the path a new instance reads it from.
    Path(&'a str),
    /// With its text, and the path it visits, if any.
    Carried(Option<&'a str>),
    /// A native session's composer that holds a draft, whose text goes in the state's
    /// `native_drafts` (ADR 0165, "Drafts across `oso-restart`, as amended").
    Draft,
}

/// Whether an entry for `buffer` is its own: of a file, or of `*scratch*`. Any other's, such as
/// a composer's, only stands for `*scratch*`.
pub(super) fn comes_back(buffer: &Buffer) -> bool {
    buffer.path().is_some() || buffer.name() == SCRATCH
}

/// How `buffer` is handed over, or an error naming it and quoting none of its text if the
/// new instance would not end up with the same text. With `draft`, the buffer is a native
/// session's composer whose draft the state carries.
pub(super) fn handed(buffer: &Buffer, draft: bool) -> Result<Handed<'_>, String> {
    // An ended terminal holds no text; a running one holds the restart in `held`. A web page's
    // text is oso's of the moment (ADR 0206).
    if buffer.is_terminal() || buffer.is_page() {
        return Ok(Handed::Nothing);
    }
    // A native session's composer is made again with its session, empty. What one holds goes as
    // its session's draft, unless the new instance does not take drafts, or a yank turned it
    // secret, as any unsaved text that may hold secrets: the restart is then refused, which
    // would lose it (ADR 0165, step 2, and "Drafts across `oso-restart`, as amended").
    if buffer.mode() == Mode::Composer {
        if buffer.text().is_empty() {
            return Ok(Handed::Nothing);
        }
        if buffer.is_secret() {
            return Err(format!(
                "cannot hand over {}: it holds secret text not sent; C-x k drops it",
                buffer.name()
            ));
        }
        if draft {
            return Ok(Handed::Draft);
        }
        return Err(format!(
            "cannot hand over {}: it holds a message not sent; send or clear it",
            buffer.name()
        ));
    }
    // A question's answer input goes with its question, which a restart waits for, and keeps its
    // text in memory only: it is never carried (ADR 0182).
    if buffer.mode() == Mode::Answer {
        return Ok(Handed::Nothing);
    }
    // A plan's edit goes with its call, which a restart denies: one the person changed refuses
    // the restart, which would lose it (ADR 0165, part 3d).
    if buffer.mode() == Mode::Plan {
        if !buffer.is_modified() {
            return Ok(Handed::Nothing);
        }
        return Err(format!(
            "cannot hand over {}: it holds an edit of a plan not approved; C-c C-k there gives it up",
            buffer.name()
        ));
    }
    let path = buffer.path().map(|path| {
        path.to_str().ok_or_else(|| {
            format!(
                "cannot hand over a path that is not UTF-8: {}",
                path.display()
            )
        })
    });
    let scratch = path.is_none() && comes_back(buffer);
    // An emptied `*scratch*` holds nothing to carry, though it counts as modified.
    let carried = if scratch {
        !buffer.text().is_empty()
    } else {
        buffer.is_modified()
    };
    match path {
        // The disk may end up holding what this buffer no longer does.
        Some(_) if buffer.is_saving() => Err(format!(
            "cannot hand over {}: it is being saved",
            buffer.name()
        )),
        // A file not judged yet counts too, until it is.
        _ if carried && buffer.is_secret() => Err(format!(
            "cannot hand over {}: it has unsaved edits and may hold secrets",
            buffer.name()
        )),
        _ if carried && buffer.recovery_stands() => Err(format!(
            "cannot hand over {}: it holds an emergency copy not saved yet",
            buffer.name()
        )),
        Some(path) if carried => Ok(Handed::Carried(Some(path?))),
        None if carried && scratch => Ok(Handed::Carried(None)),
        // Read again by its path, it would be judged by its name alone (ADR 0074).
        Some(_) if buffer.verdict() == Verdict::Yanked => Err(format!(
            "cannot hand over {}: it holds a secret kill yanked into it",
            buffer.name()
        )),
        Some(path) => Ok(Handed::Path(path?)),
        None if scratch => Ok(Handed::Nothing),
        None => Err(format!(
            "cannot hand over {}: it has no file to read again",
            buffer.name()
        )),
    }
}

/// The bytes of text a handover carries apart from kills, or an error naming the largest
/// buffer if it is more than a restart carries, or naming a buffer that cannot be handed
/// over.
pub(super) fn carried_bytes(
    editor: &Editor,
    draft: impl Fn(BufferId) -> bool,
) -> Result<usize, String> {
    let mut total: usize = editor
        .histories()
        .flat_map(|(_, answers)| answers.map(str::len))
        .sum();
    let mut largest: Option<&Buffer> = None;
    for (id, buffer) in editor.buffers() {
        if let Handed::Carried(_) | Handed::Draft = handed(buffer, draft(id))? {
            total += buffer.text().len();
            if largest.is_none_or(|largest| largest.text().len() < buffer.text().len()) {
                largest = Some(buffer);
            }
        }
    }
    match largest {
        Some(largest) if total > MAX_CARRIED => Err(format!(
            "cannot hand over: the unsaved text takes {} MiB, more than the {} MiB a restart \
             carries; save {}",
            total.div_ceil(1 << 20),
            MAX_CARRIED >> 20,
            largest.name()
        )),
        _ => Ok(total),
    }
}
