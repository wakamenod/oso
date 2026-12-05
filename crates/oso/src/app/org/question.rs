//! The one-time question (ADR 0228): `Tangle FILE into these N files?`, asked in the prompt,
//! with the targets it would write listed in a buffer float above, `*Tangle targets*`, one path
//! a row, scrolled when long. When the set changed since the person's last yes, each path new
//! since is marked `+`. When only the part of the file asked for can tangle, the float says why
//! the rest cannot, and that the yes is not remembered.
//!
//! Must not depend on: the thread or the record; the caller gives the plan and the set the
//! person said yes to before.

use std::fmt::Write as _;
use std::path::PathBuf;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::minibuffer::PromptId;

use super::work::{Planned, shown};
use crate::commands::org::CONFIRMED;

/// The float's name.
const NAME: &str = "*Tangle targets*";
/// The most rows the float takes.
const MOST_ROWS: usize = 20;

/// A question open, and the plan it asks about.
pub(super) struct Asking {
    prompt: PromptId,
    float: BufferId,
    planned: Box<Planned>,
}

impl Asking {
    /// Whether its question is still open.
    pub(super) fn open(&self, editor: &Editor) -> bool {
        (editor.prompts().iter()).any(|prompt| prompt.id() == self.prompt)
    }
}

/// The question's text for `planned`.
pub(super) fn label(planned: &Planned) -> String {
    let part = if planned.partial.is_some() {
        "part of "
    } else {
        ""
    };
    let into = match planned.set.len() {
        1 => "this file".to_owned(),
        n => format!("these {n} files"),
    };
    format!("Tangle {part}{} into {into}?", planned.name)
}

/// The float's text for `planned`: why the rest cannot tangle, if only a part can, then a row
/// a target, those new since the set the person said yes to, `before`, marked `+`.
pub(super) fn listing(planned: &Planned, before: Option<&[PathBuf]>) -> String {
    let mut text = String::new();
    if let Some(why) = &planned.partial {
        let _ = writeln!(
            text,
            "The rest of {} cannot tangle: {why}; this yes is not remembered",
            planned.name
        );
    }
    for path in planned.set.paths() {
        let new = before.is_some_and(|before| !before.contains(path));
        let mark = if new { "+ " } else { "  " };
        let _ = writeln!(text, "{mark}{}", shown(path, &planned.home));
    }
    text
}

/// Lists `planned`'s targets and asks; `before` is the set the person said yes to, if any.
///
/// # Errors
///
/// What the echo area says when it cannot ask: another question or prompt is open, or the float
/// could not open.
pub(super) fn ask(
    editor: &mut Editor,
    planned: Box<Planned>,
    before: Option<&[PathBuf]>,
) -> Result<Asking, String> {
    if editor.prompt().is_some() {
        return Err("Not tangled: a question is open; C-c C-v t asks again".into());
    }
    let text = listing(&planned, before);
    let float = editor.add_internal_buffer(NAME, Mode::Fundamental);
    editor.set_internal_text(float, &text);
    let rows = text.lines().count().clamp(1, MOST_ROWS);
    let place = FloatPlace::Top {
        columns: Bound {
            max: 100,
            share: Percent::new(80),
            least: 0,
        },
        rows: Bound {
            max: rows,
            share: Percent::new(50),
            least: 1,
        },
    };
    if let Err(why) = editor.open_buffer_float(float, place) {
        let _ = editor.remove_internal_buffer(float);
        return Err(format!(
            "Not tangled: the targets could not be listed: {why}"
        ));
    }
    match editor.ask(label(&planned), CONFIRMED) {
        Ok(prompt) => Ok(Asking {
            prompt,
            float,
            planned,
        }),
        Err(why) => {
            take_float(editor, float);
            Err(format!("Not tangled: {why}"))
        }
    }
}

/// Takes `asking`'s float away, and gives back its plan.
pub(super) fn close(editor: &mut Editor, asking: Option<Asking>) -> Option<Box<Planned>> {
    let asking = asking?;
    take_float(editor, asking.float);
    Some(asking.planned)
}

/// Closes the float on `float` if it shows, and removes its buffer.
fn take_float(editor: &mut Editor, float: BufferId) {
    if editor.buffer_float() == Some(float) {
        editor.close_buffer_float();
    }
    let _ = editor.remove_internal_buffer(float);
}
