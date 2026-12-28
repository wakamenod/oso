//! Keys typed in the review menu before the file's repository is known (ADR 0117, "Live content",
//! as amended): a file just opened is in no project until the host's thread has looked, so they
//! are held, in order, and go on once it answered, as input behind a yank that waits for the
//! clipboard does (ADR 0074).
//!
//! Must not depend on: `app` or winit; the host asks for the held keys to run before each wait.
//!
//! `C-g` drops what is held and leaves the menu open, as it does one thing at a time. If the
//! window, its buffer, the prompts or the menu changed meanwhile, as a click changes them, what is
//! held is dropped, as it would go somewhere else. Where one of the keys asks something, as `T`
//! asks to trust the project, those after it are dropped: nothing typed before a question shows
//! answers it.

use std::collections::VecDeque;

use oso_core::command::Effects;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;
use oso_core::keymap::is_cancel;

use super::Dispatcher;
use super::clipboard::{Held, Place};
use super::macros::asking;
use crate::commands::review::project_looked_for;

/// Input held until the repository of the file the review menu is for is known.
pub(super) struct ProjectWait {
    place: Place,
    pub(super) held: VecDeque<Held>,
}

impl Dispatcher {
    /// Whether the review menu is open and its file's repository is still being found.
    pub(super) fn review_menu_waits(&self, editor: &Editor) -> bool {
        self.menu_name() == Some("review") && project_looked_for(editor)
    }

    /// Holds `key` if the review menu waits for its file's repository, unless it closes the
    /// menu; once one is held, `C-g` drops them all. Returns what the host should do, if it took
    /// the key.
    pub(super) fn hold_for_project(
        &mut self,
        editor: &mut Editor,
        key: KeyPress,
    ) -> Option<Effects> {
        if self.waiting.is_some() || self.describing() {
            return None;
        }
        let redraw = Effects {
            redraw: true,
            ..Effects::default()
        };
        if self.project_wait.is_some() {
            if is_cancel(key) {
                self.project_wait = None;
                editor.echo_done("Quit");
                return Some(redraw);
            }
            self.hold_key(editor, key);
            return Some(Effects::default());
        }
        if !self.review_menu_waits(editor) || is_cancel(key) || self.menu_quits_on(key) {
            return None;
        }
        self.project_wait = Some(ProjectWait {
            place: Place::of(editor),
            held: VecDeque::new(),
        });
        self.hold_key(editor, key);
        editor.echo("Finding the file's repository\u{2026}");
        Some(redraw)
    }

    /// Whether keys are held until a repository is known.
    pub fn holds_for_project(&self) -> bool {
        self.project_wait.is_some()
    }

    /// Runs the keys held once the repository is known, or known to be none. Returns what the
    /// host should do.
    pub fn run_held_for_project(&mut self, editor: &mut Editor) -> Effects {
        let here = match &self.project_wait {
            Some(wait) => wait.place == Place::of(editor) && self.menu_name() == Some("review"),
            None => return Effects::default(),
        };
        if here && self.review_menu_waits(editor) {
            return Effects::default();
        }
        let Some(wait) = self.project_wait.take() else {
            return Effects::default();
        };
        if !here {
            editor.message("The review menu's keys were dropped: the window changed");
            return Effects {
                redraw: true,
                ..Effects::default()
            };
        }
        let mut effects = Effects::default();
        for input in wait.held {
            if asking(editor) {
                editor.prompt_says("what was typed before this question was dropped");
                break;
            }
            effects = self.replay_held(editor, VecDeque::from([input]), effects);
        }
        effects
    }
}
