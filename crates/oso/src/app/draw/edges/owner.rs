//! Which float takes the keys the person types, and the keys its edge names (ADR 0315).
//!
//! Must not depend on: the keymaps or how an edge is drawn; it reads the editor and `says`.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::FloatFamily;
use oso_core::minibuffer::{Kind, PromptId};

use super::asked::questions;
use super::says::{
    AGENT_QUESTION, ANSWER, DATE, DRAFT, LIST, LISTS, PICK, PICTURE, PULLS, QUESTION, QUESTIONS,
    REPLACE, Says, TERMINAL, USAGE, VIEW,
};

/// The float whose keys the words name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Owner {
    #[default]
    None,
    Prompt(PromptId),
    Float(BufferId),
    /// No float: a query-replace, whose keys are beside its line ([`super::replace_keys`]).
    Replace,
}

/// The float that takes the keys, and the keys its edge names.
pub(super) fn owner(editor: &Editor) -> (Owner, &'static [Says]) {
    if let Some(prompt) = editor.prompt() {
        let says = match prompt.kind() {
            Kind::Question { .. } if prompt.from_agent() => AGENT_QUESTION,
            Kind::Question { .. } | Kind::Keyed { .. } => QUESTION,
            Kind::Draft => DRAFT,
            Kind::Date { .. } => DATE,
            Kind::Complete { history } if history == crate::commands::agent_sessions::PICK => PICK,
            _ if prompt.candidates().is_some() => LIST,
            _ => ANSWER,
        };
        return (Owner::Prompt(prompt.id()), says);
    }
    if editor.replace().is_some() {
        return (Owner::Replace, REPLACE);
    }
    match editor.buffer_float() {
        Some(id) if editor.buffer(id).is_some_and(|buffer| buffer.is_terminal()) => {
            (Owner::Float(id), TERMINAL)
        }
        Some(id) if questions(editor, id) => (Owner::Float(id), QUESTIONS),
        Some(id)
            if editor
                .buffer(id)
                .is_some_and(|b| b.mode() == Mode::SpacePulls) =>
        {
            (Owner::Float(id), PULLS)
        }
        Some(id) if editor.buffer(id).is_some_and(|b| b.mode() == Mode::Usage) => {
            (Owner::Float(id), USAGE)
        }
        Some(id) if editor.buffer_float_family() == FloatFamily::Picture => {
            (Owner::Float(id), PICTURE)
        }
        Some(id) => (Owner::Float(id), list(editor, id).unwrap_or(VIEW)),
        None => (Owner::None, &[]),
    }
}

/// The keys of buffer `id`'s list, if it is one of [`LISTS`].
fn list(editor: &Editor, id: BufferId) -> Option<&'static [Says]> {
    let buffer = editor.buffer(id).filter(|b| b.mode() == Mode::PageList)?;
    (LISTS.iter())
        .find(|(name, _)| *name == buffer.name())
        .map(|(_, says)| *says)
}
