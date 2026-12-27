//! When the person enters `*Spaces*` (ADR 0140, as amended on 2026-12-27): by its key, a click,
//! `windmove-*` or any other way that selects it, all found in one place, by its window being
//! selected after an act of theirs and not before it. What selects it otherwise, as an agent's
//! call or a restart, is noted and reads nothing.
//!
//! Must not depend on: key presses or how a frame is drawn.

use crate::app::App;

/// Whether the pane was selected when last looked at; `None` before the first look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app::sessions::watch) struct Entered(Option<bool>);

impl Entered {
    /// Takes in whether it is selected now: true if it was not when last looked at.
    fn now(&mut self, selected: bool) -> bool {
        self.0.replace(selected) == Some(false) && selected
    }
}

impl App {
    /// After an event of the window, or a key held for a list, which are the person's: if it
    /// selected the pane, the pull requests that are due are read (ADR 0243).
    pub(in crate::app) fn person_may_have_entered(&mut self) {
        let selected = self.pane_selected();
        if self.watch.view.entered.now(selected) {
            self.pane_entered();
        }
    }

    /// Once an event is handled: a selection that no act of the person's made reads nothing,
    /// now or at their next act.
    pub(in crate::app) fn note_pane_selected(&mut self) {
        let selected = self.pane_selected();
        self.watch.view.entered.now(selected);
    }

    /// Whether the pane is shown and selected, a prompt over it or not.
    fn pane_selected(&self) -> bool {
        self.editor.side_window() == Some(self.editor.tiled().0.id()) && self.sessions_list_shown()
    }
}

#[cfg(test)]
mod tests {
    use super::Entered;

    #[test]
    fn it_is_entered_once_as_it_becomes_selected() {
        let mut entered = Entered::default();
        assert!(!entered.now(false));
        assert!(entered.now(true));
        assert!(!entered.now(true), "it was in it");
        assert!(!entered.now(false));
        assert!(entered.now(true), "entered again");
    }

    /// As after a restart that brings the selection back.
    #[test]
    fn selected_at_the_first_look_it_is_not_entered() {
        let mut entered = Entered::default();
        assert!(!entered.now(true));
        assert!(!entered.now(true));
    }
}
