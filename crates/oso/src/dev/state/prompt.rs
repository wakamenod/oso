//! What the state reply says of the open prompts and their parts: a date prompt's calendar, a
//! completion's rows and previews, what the window behind the float shows (ADR 0076, ADR 0193,
//! ADR 0233), and the default an empty answer takes (ADR 0315).
//!
//! Must not depend on: the host's window, threads or I/O.

use oso_core::complete::Candidates;
use oso_core::editor::{Editor, Preview};
use serde_json::{Value, json};

use super::{answer_text, region_state};

/// The open prompts, the outermost first: each one's depth, kind, label, answer so far, cursor
/// and message, its candidates for one that completes, a date prompt's selected day, today and
/// default (ADR 0193), and the innermost's region, which alone shows. While a buffer that may
/// hold secrets is shown, a passphrase's prompt among them, the label, the answer, the cursor,
/// the message, the candidates and the days are null, as a search string or a line number can
/// say something of the text, and which candidates match says what was typed (ADR 0076). So
/// they are for a prompt that was open around one, or opened then, once it is gone.
pub(super) fn prompts_state(editor: &Editor) -> Value {
    let showing = !editor.shows_secret();
    let layout = editor.prompt_layout();
    let count = editor.prompts().len();
    editor
        .prompts()
        .iter()
        .zip(editor.prompt_windows())
        .enumerate()
        .map(|(index, (prompt, window))| {
            let shown = showing && !prompt.around_secret();
            let kind = crate::channel::state::kind(prompt.kind());
            let buffer = editor.buffer(prompt.buffer()).filter(|_| shown);
            let cursor = shown.then(|| window.selections.primary().cursor);
            // Its size follows the label and the message, so it goes with them.
            let region = layout
                .filter(|_| shown && index + 1 == count)
                .map(|layout| region_state(layout.regions.outer));
            let line = line_place(editor).filter(|_| shown && index + 1 == count);
            json!({
                "depth": index + 1,
                "kind": kind,
                "prompt": shown.then(|| prompt.label()),
                "text": buffer.map(|buffer| answer_text(buffer.text())),
                "cursor": cursor,
                "message": prompt.message().filter(|_| shown && !prompt.message_withheld()),
                // What it shows dim while nothing is typed, which an empty answer takes, or
                // says it stands for (ADR 0315).
                "default": prompt.shown_default().filter(|_| shown),
                "region": region,
                // Only the innermost shows its rows and keeps them in view.
                // `M-y`'s rows are kills, also another app's copy, and past prompts what the
                // person sent: none of them (ADR 0091, ADR 0165).
                "completion": prompt
                    .candidates()
                    .filter(|_| shown && index + 1 == count && !editor.kill_list_open())
                    .map(|candidates| completion_state(editor, candidates)),
                // A date prompt's calendar: the day it selects, today and the default (ADR 0193).
                "date": date_state(prompt).filter(|_| shown),
                // `consult-goto-line`'s place behind it, as a completion's (ADR 0233).
                "behind_kind": line.map(|_| "place"),
                "behind_at": line,
            })
        })
        .collect()
}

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
