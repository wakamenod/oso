//! What the state reply says of a prompt's parts: a date prompt's calendar, a completion's rows
//! and previews, and what the window behind the float shows (ADR 0076, ADR 0193, ADR 0233).
//!
//! Must not depend on: the host's window, threads or I/O.

use oso_core::complete::Candidates;
use oso_core::editor::{Editor, Preview};
use serde_json::{Value, json};

/// While `consult-goto-line` reads (ADR 0233), the place its window behind shows; `None` for
/// another prompt, or while it shows the window's own. No other prompt without rows shows one.
pub(super) fn line_place(editor: &Editor) -> Option<usize> {
    editor.prompt()?.candidates().is_none().then_some(())?;
    editor.place_behind().map(|(_, _, at)| at)
}

/// A date prompt's selected day, today and default, as `YYYY-MM-DD`; `None` for another prompt.
pub(super) fn date_state(prompt: &oso_core::minibuffer::Prompt) -> Option<Value> {
    let oso_core::minibuffer::Kind::Date { default, today } = prompt.kind() else {
        return None;
    };
    Some(json!({
        "selected": prompt.date().map(|date| date.to_string()),
        "today": today.to_string(),
        "default": default.to_string(),
    }))
}

/// How many candidates match of how many, which is selected, the names of those in the rows
/// shown, as the float shows them (ADR 0076), whether what is typed is selected, and which
/// buffer the preview shows, by id and never its text, or `null` when it shows none or withholds
/// it (ADR 0088), and what kind of thing it shows: `buffer`, `excerpt`, `withheld`, `kill`,
/// `not-open` (ADR 0148) or `null` (ADR 0114); and `behind`, the buffer `C-x b` shows in the
/// window behind its float, by id, or `null` while that window shows its own (ADR 0232), and
/// `behind_kind`: `buffer`, `excerpt` (PR B), `place` at `behind_at` (ADR 0233), `insertion`,
/// `M-y`'s entry put in (PR F), or `null`.
pub(super) fn completion_state(editor: &Editor, candidates: &Candidates) -> Value {
    let behind_kind = match (editor.preview_behind(), editor.window_behind()) {
        (Some(_), _) if editor.place_behind().is_some() => Some("place"),
        (Some(_), _) => Some("buffer"),
        (None, Some(id)) if editor.drawn_insertion(id).is_some() => Some("insertion"),
        (None, Some(_)) => Some("excerpt"),
        (None, None) => None,
    };
    let rows = candidates
        .shown(editor.candidate_rows())
        .map(|(_, candidate)| candidate.text())
        .collect::<Vec<_>>();
    let shown = editor.preview();
    let preview = match shown {
        Some(Preview::Buffer { id, .. }) => Some(id.get()),
        Some(
            Preview::Withheld | Preview::NotOpen | Preview::Text { .. } | Preview::Excerpt { .. },
        )
        | None => None,
    };
    // What kind of thing it shows, for a flow to wait on; never what it shows (ADR 0114).
    let preview_kind = shown.map(|shown| match shown {
        Preview::Buffer { .. } => "buffer",
        Preview::Withheld => "withheld",
        Preview::NotOpen => "not-open",
        Preview::Text { .. } => "kill",
        Preview::Excerpt { .. } => "excerpt",
    });
    json!({
        "count": candidates.len(),
        "total": candidates.total(),
        "selected": candidates.selected(),
        "typed": candidates.on_input(),
        "rows": rows,
        "preview": preview,
        "preview_kind": preview_kind,
        "behind": editor.preview_behind().map(|(_, id)| id.get()),
        "behind_kind": behind_kind,
        "behind_at": editor.place_behind().map(|(_, _, at)| at),
        // A prompt that reads a path: the directory it starts from, and whether a listing is
        // on its way (ADR 0087).
        "directory": editor
            .file_directory()
            .map(|directory| oso_core::complete::typed_form(directory, true, editor.home())),
        "pending": editor.files_pending()
            || editor.completion_pending()
            || editor.directory_answer_waits(),
    })
}
