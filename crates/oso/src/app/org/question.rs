//! The one-time question (ADR 0228): `Tangle FILE into these N files?`, asked in the prompt,
//! with the targets it would write listed in `*Tangle targets*`, one path a row, in a window
//! popped up below the selected one as Emacs's `dired-mark-pop-up` lists the files marked, or
//! where Emacs lists them when there is no room, and gone with the question, the windows as
//! they were. When the set changed since the person's
//! last yes, each path new since is marked `+`. When only the part of the file asked for can
//! tangle, its first row says why the rest cannot, and that the yes is not remembered. When an
//! agent, or something outside oso, changed the file since, the question says so first.
//!
//! Must not depend on: the thread or the record; the caller gives the plan and the set the
//! person said yes to before.

use std::fmt::Write as _;
use std::path::PathBuf;

use oso_core::buffer::{BufferId, ChangedBy, Mode};
use oso_core::editor::{Editor, PopUp};
use oso_core::minibuffer::PromptId;

use super::work::{Planned, shown};
use crate::commands::org::CONFIRMED;

/// The list's name.
const NAME: &str = "*Tangle targets*";

/// A question open, the window listing its targets, and the plan it asks about.
pub(super) struct Asking {
    prompt: PromptId,
    list: BufferId,
    pop_up: PopUp,
    planned: Box<Planned>,
}

impl Asking {
    /// Whether its question is still open.
    pub(super) fn open(&self, editor: &Editor) -> bool {
        (editor.prompts().iter()).any(|prompt| prompt.id() == self.prompt)
    }
}

/// The question's text for `planned`, which says first who other than the person changed the
/// file since its last yes (ADR 0228, Q11).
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
    let name = &planned.name;
    match planned.changed_by {
        None => format!("Tangle {part}{name} into {into}?"),
        Some(ChangedBy::Agent) => format!("An agent changed {name}: tangle {part}it into {into}?"),
        Some(ChangedBy::Outside) => {
            format!("{name} changed outside oso: tangle {part}it into {into}?")
        }
    }
}

/// The list's text for `planned`: why the rest cannot tangle, if only a part can, then a row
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
/// What the echo area says when it cannot ask: another question or prompt is open, or no window
/// can list the targets, as the person must see what they say yes to.
pub(super) fn ask(
    editor: &mut Editor,
    planned: Box<Planned>,
    before: Option<&[PathBuf]>,
) -> Result<Asking, String> {
    if editor.prompt().is_some() {
        return Err("Not tangled: a question is open; C-c C-v t asks again".into());
    }
    let text = listing(&planned, before);
    let list = editor.add_internal_buffer(NAME, Mode::Fundamental);
    editor.set_internal_text(list, &text);
    // The person's paths, as a float's would be: no agent reads them.
    if let Some(shown) = editor.buffer_mut(list) {
        shown.withhold_from_agents();
    }
    // A long path wraps, as Emacs's list does, never cut at the window's edge.
    editor.set_wraps(list, true);
    let columns = (editor.regions(editor.window().id())).map_or(1, |regions| regions.text.columns);
    let pop_up = match editor.pop_up_below(list, rows(&text, columns)) {
        Ok(pop_up) => pop_up,
        Err(why) => {
            let _ = editor.remove_internal_buffer(list);
            return Err(format!(
                "Not tangled: no window can list the targets: {why}"
            ));
        }
    };
    match editor.ask(label(&planned), CONFIRMED) {
        Ok(prompt) => Ok(Asking {
            prompt,
            list,
            pop_up,
            planned,
        }),
        Err(why) => {
            take_list(editor, pop_up, list);
            Err(format!("Not tangled: {why}"))
        }
    }
}

/// The rows `text` takes wrapped at `columns`, each character past ASCII counted as two
/// columns, so that the window is never too short for the list.
fn rows(text: &str, columns: usize) -> usize {
    (text.lines())
        .map(|line| {
            let width: usize = line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            width.div_ceil(columns.max(1)).max(1)
        })
        .sum()
}

/// Takes `asking`'s window away, the windows as they were before it, and gives back its plan.
pub(super) fn close(editor: &mut Editor, asking: Option<Asking>) -> Option<Box<Planned>> {
    let asking = asking?;
    take_list(editor, asking.pop_up, asking.list);
    Some(asking.planned)
}

/// Closes `pop_up`, and removes its buffer, `list`.
fn take_list(editor: &mut Editor, pop_up: PopUp, list: BufferId) {
    editor.close_pop_up(pop_up);
    let _ = editor.remove_internal_buffer(list);
}
