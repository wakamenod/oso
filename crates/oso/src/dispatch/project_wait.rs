//! Keys typed in a menu that is for the file's project before that is known (ADR 0117, "Live content",
//! as amended): the review menu, and those of runs and of the debugger (ADR 0361). A file just opened is in no
//! project until the host's thread has looked, so they are held, in order, and go on once it answered, as input behind a yank that waits for the
//! clipboard does (ADR 0074). Those of runs and of the debugger wait for the record of trusted projects too.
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

/// The menus whose keys are for the file's project.
const MENUS: [&str; 3] = [REVIEW, "run", "debug"];
const REVIEW: &str = "review";

/// Input held until the project of the file that the menu `menu` is for is known.
pub(super) struct ProjectWait {
    menu: &'static str,
    place: Place,
    pub(super) held: VecDeque<Held>,
}

impl Dispatcher {
    /// The open menu that waits for its file's project, if it does.
    pub(super) fn menu_waits(&self, editor: &Editor) -> Option<&'static str> {
        let name = self.menu_name()?;
        let menu = MENUS.into_iter().find(|menu| *menu == name)?;
        let waits = match menu {
            REVIEW => crate::commands::review::project_looked_for(editor),
            _ => editor.run_place_looked_for(editor.tiled().0.buffer()),
        };
        waits.then_some(menu)
    }

    /// Holds `key` if the open menu waits for its file's project, unless it closes the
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
        let menu = self.menu_waits(editor)?;
        if is_cancel(key) || self.menu_quits_on(key) {
            return None;
        }
        self.project_wait = Some(ProjectWait {
            menu,
            place: Place::of(editor),
            held: VecDeque::new(),
        });
        self.hold_key(editor, key);
        editor.echo(if menu == REVIEW {
            "Finding the file's repository\u{2026}"
        } else {
            "Finding the file's project\u{2026}"
        });
        Some(redraw)
    }

    /// Whether keys are held until a project is known.
    pub fn holds_for_project(&self) -> bool {
        self.project_wait.is_some()
    }

    /// Runs the keys held once the project is known, or known to be none. Returns what the
    /// host should do.
    pub fn run_held_for_project(&mut self, editor: &mut Editor) -> Effects {
        let Some(wait) = &self.project_wait else {
            return Effects::default();
        };
        let here = wait.place == Place::of(editor) && self.menu_name() == Some(wait.menu);
        if here && self.menu_waits(editor).is_some() {
            return Effects::default();
        }
        let Some(wait) = self.project_wait.take() else {
            return Effects::default();
        };
        if !here {
            let menu = wait.menu;
            editor.message(format!(
                "The {menu} menu's keys were dropped: the window changed"
            ));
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
