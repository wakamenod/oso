//! The floating terminal's copy in the float (ADR 0268, step 1): the copy shows in the float,
//! at its place and size, in the terminal's place; leaving shows the terminal there again, and
//! the float going, as `` C-` ``, a press outside it or a command that leaves it close it,
//! drops the copy. The window beneath is not touched.
//!
//! Must not depend on: how a frame is drawn.

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;

use super::super::super::App;

impl App {
    /// Shows the floating terminal's copy `copy` in the float, in its terminal's place.
    pub(super) fn show_copy_in_float(&mut self, copy: BufferId) {
        let place = self.terminals.float_at.place();
        if let Err(refused) = self.editor.show_in_terminal_float(copy, place) {
            self.editor.message(refused.to_string());
        }
    }

    /// Shows the floating terminal `terminal` in the float's window `window` again, in its
    /// copy `copy`'s place, if it is still a floating terminal and the float shows that copy.
    pub(super) fn show_float_again(
        &mut self,
        terminal: BufferId,
        copy: BufferId,
        window: WindowId,
    ) {
        if !self.terminals.map.is_float(terminal) || self.editor.buffer_float() != Some(copy) {
            return;
        }
        let place = self.terminals.float_at.place();
        match self.editor.show_in_terminal_float(terminal, place) {
            // It owns its PTY's size again, the float's, which did not change.
            Ok(()) => self.terminals.map.selected(terminal, window),
            Err(refused) => self.editor.message(refused.to_string()),
        }
    }

    /// A floating terminal's copy and the float's window, while the float shows it, hidden
    /// or not.
    pub(in crate::app) fn float_copy_shown(&self) -> Option<(BufferId, WindowId)> {
        let shown = self.editor.buffer_float()?;
        (self.terminals.copies.by_terminal.values())
            .find(|copying| copying.float && copying.buffer == Some(shown))
            .map(|copying| (shown, copying.window))
    }

    /// The terminal whose copy the float shows, while it shows one.
    pub(in crate::app) fn float_copy_terminal(&self) -> Option<BufferId> {
        let (shown, _) = self.float_copy_shown()?;
        (self.terminals.copies.by_terminal.iter())
            .find(|(_, copying)| copying.float && copying.buffer == Some(shown))
            .map(|(terminal, _)| *terminal)
    }

    /// Drops the floating terminal's copy once the float no longer shows it: `` C-` ``, a press
    /// outside it, or a command that left it closed the float.
    pub(super) fn drop_hidden_float_copy(&mut self) {
        let hidden: Vec<(BufferId, BufferId)> = (self.terminals.copies.by_terminal.iter())
            .filter(|(_, copying)| copying.float)
            .filter_map(|(terminal, copying)| Some((*terminal, copying.buffer?)))
            .filter(|(_, copy)| self.editor.buffer_float() != Some(*copy))
            .collect();
        for (terminal, copy) in hidden {
            self.terminals.copies.by_terminal.remove(&terminal);
            self.drop_copy(terminal, copy);
        }
    }
}
