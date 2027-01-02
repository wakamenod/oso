//! A buffer whose file a program waits for (ADR 0394): which terminal the program runs in, as its
//! header names it, and how such a file is saved; and the terminal, whose header names the file.
//!
//! Must not depend on: who the program is, or how it hears of the end; the host keeps that.

use std::path::Path;

use super::Buffer;

/// Who waits for whom.
#[derive(Debug, Default)]
pub(super) struct Waited {
    /// The terminal of the program that waits for this buffer's file, if one does.
    by: Option<Box<str>>,
    /// The file that a program in this terminal waits for, if one does.
    awaits: Option<Box<str>>,
}

impl Buffer {
    /// Notes that a program in the terminal called `terminal` waits for the file, or with `None` that
    /// none does any more.
    pub fn set_waited_by(&mut self, terminal: Option<String>) {
        self.waited.by = terminal.map(String::into_boxed_str);
    }

    /// The terminal of the program that waits for the file, if one does.
    pub fn waited_by(&self) -> Option<&str> {
        self.waited.by.as_deref()
    }

    /// Notes that a program in this terminal waits for the person to edit the file called `file`, or
    /// with `None` that none does any more.
    pub fn set_waits_for(&mut self, file: Option<String>) {
        self.waited.awaits = file.map(String::into_boxed_str);
    }

    /// The file that a program in this terminal waits for, if one does.
    pub fn waits_for(&self) -> Option<&str> {
        self.waited.awaits.as_deref()
    }

    /// Whether a save leaves the text as it was typed, but for a final newline: what a program
    /// waits for is its own, and blanks at a line's end may be content, as in a diff's hunk. A
    /// write `to` another name is the person's own file.
    pub(crate) fn is_saved_as_typed(&self, to: Option<&Path>) -> bool {
        self.is_saved_as_is(to) || (to.is_none() && self.waited.by.is_some())
    }
}
