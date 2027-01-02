//! The indentation a person sets for one buffer (`set-indentation`, ADR 0392): over what
//! EditorConfig, its file's text and the configuration say, while the buffer is open.
//!
//! Must not depend on: `command` or `keymap`; the command calls this, and says how it went.

use std::fmt;

use crate::buffer::{Buffer, BufferId, Mode};
use crate::editor::Editor;
use crate::indent::{Origins, Settings, Style};

/// What a person sets for a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentByHand {
    /// This many spaces a level, from 1 to [`Settings::MAX`].
    Spaces(u32),
    /// A tab a level, as wide as it is shown.
    Tabs,
    /// Nothing: as the other sources say.
    Unset,
}

/// Why a buffer's indentation was not set. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentNotSet {
    /// The buffer is not the person's to indent.
    Internal,
    /// Its mode's files have one width only.
    OneWidth,
    /// Its mode's files cannot be indented with tabs.
    NoTabs,
    /// The size is none from 1 to [`Settings::MAX`].
    Size,
}

impl fmt::Display for IndentNotSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Internal => f.write_str("This buffer's indentation cannot be set"),
            Self::OneWidth => f.write_str("dune files are indented by one column"),
            Self::NoTabs => f.write_str("Files of this mode are indented with spaces"),
            Self::Size => write!(
                f,
                "An indentation is a number from 1 to {}, tab or auto",
                Settings::MAX
            ),
        }
    }
}

/// What the person set for `buffer`, unless its mode, set since, cannot have it.
pub(super) fn allowed(buffer: &Buffer) -> Option<Settings> {
    let may = |given: &Settings| match given.style() {
        Style::Tabs => !buffer.mode().spaces_only(),
        Style::Spaces => buffer.mode() != Mode::Dune,
    };
    buffer.indent_by_hand().filter(may)
}

impl Editor {
    /// Sets how `id` is indented, over every other source while it is open, or takes that back.
    /// It moves no line.
    ///
    /// # Errors
    ///
    /// Why it was not set. Nothing changes.
    pub fn set_indent_by_hand(
        &mut self,
        id: BufferId,
        given: IndentByHand,
    ) -> Result<(), IndentNotSet> {
        let buffer = self
            .buffer(id)
            .filter(|buffer| !buffer.is_internal())
            .ok_or(IndentNotSet::Internal)?;
        let width = buffer.tab_width().get();
        let set = match given {
            _ if buffer.mode() == Mode::Dune => return Err(IndentNotSet::OneWidth),
            IndentByHand::Tabs if buffer.mode().spaces_only() => return Err(IndentNotSet::NoTabs),
            IndentByHand::Spaces(size) => {
                Some(Settings::new(size, Style::Spaces, width).ok_or(IndentNotSet::Size)?)
            }
            IndentByHand::Tabs => Settings::new(width, Style::Tabs, width),
            IndentByHand::Unset => None,
        };
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_indent_by_hand(set);
        }
        self.give_mode_indent(id);
        Ok(())
    }

    /// How `id` would be indented with nothing set by hand, with where each property came from.
    pub fn indent_not_by_hand(&self, id: BufferId) -> Option<(Settings, Origins)> {
        let buffer = self.buffer(id).filter(|buffer| !buffer.is_internal())?;
        Some(self.indent_of(buffer, buffer.indent_in_text()))
    }
}

#[cfg(test)]
mod tests;
