//! Keys typed in a menu that is for the file's project before that is known (ADR 0117, "Live content",
//! as amended): the review menu, and those of runs and of the debugger (ADR 0361). A file just opened is in no
//! project until the host's thread has looked, so they are held, in order, and go on once it answered, as input behind a yank that waits for the
//! clipboard does (ADR 0074). They wait for the record of trusted projects too, which oso reads as it
//! starts. So does a command given otherwise that needs a trusted project (`commands::needs_trust`), itself and
//! the keys after it.
//!
//! Must not depend on: `app` or winit; the host asks for the held keys to run before each wait.
//!
//! What was held runs one input at a time, and the host does what each asked before the next, as with keys typed
//! one by one: a command may only ask for its window, which the key after it is for.
//!
//! `C-g` drops what is held and leaves the menu open, as it does one thing at a time. If the
//! window, its buffer, the prompts or the menu changed meanwhile, as a click changes them, what is
//! held is dropped, as it would go somewhere else. Where one of the keys asks something, as `T`
//! asks to trust the project, those after it are dropped: nothing typed before a question shows
//! answers it.

use std::collections::VecDeque;

use oso_core::command::{Args, CommandId, Effects, Invocation};
use oso_core::editor::Editor;
use oso_core::key::KeyPress;
use oso_core::keymap::is_cancel;

use super::Dispatcher;
use super::clipboard::{Held, Place};
use super::macros::asking;

/// The menus whose keys are for the file's project.
const MENUS: [&str; 3] = [REVIEW, "run", "debug"];
const REVIEW: &str = "review";
/// As `oso_core` says it of a run that waited.
const WENT_ON: &str = "Not run, as you went on; ask again";

/// What waits with the keys behind it.
#[derive(Clone, Copy)]
enum What {
    /// The open menu of this name, whose first key waits.
    Menu(&'static str),
    Command(CommandId, Args),
    /// Nothing more: the input held behind what waited runs now.
    Over,
}

/// Input held until the project of the file that `what` is for is known, and whether it is trusted.
pub(super) struct ProjectWait {
    what: What,
    place: Place,
    pub(super) held: VecDeque<Held>,
}

impl Dispatcher {
    /// The open menu that waits for its file's project, if it does.
    pub(super) fn menu_waits(&self, editor: &Editor) -> Option<&'static str> {
        let name = self.menu_name()?;
        let menu = MENUS.into_iter().find(|menu| *menu == name)?;
        let waits = match menu {
            REVIEW if crate::commands::review::project_looked_for(editor) => true,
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
            what: What::Menu(menu),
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

    /// Holds the command `id`, and the keys typed after it, if it needs a trusted project and it is not known yet
    /// whether the file's is one. Whether it does.
    pub(super) fn hold_command(&mut self, editor: &mut Editor, id: CommandId, args: Args) -> bool {
        let name = self.registry.get(id).map(|command| command.name);
        if self.project_wait.is_some()
            || !name.is_some_and(|name| crate::commands::needs_trust::waits(editor, name))
        {
            return false;
        }
        self.project_wait = Some(ProjectWait {
            what: What::Command(id, args),
            place: Place::of(editor),
            held: VecDeque::new(),
        });
        editor.echo("Finding the file's project\u{2026}");
        true
    }

    /// Whether what `what` needs is not known yet.
    fn still_waits(&self, editor: &Editor, what: What) -> bool {
        match what {
            What::Menu(_) => self.menu_waits(editor).is_some(),
            What::Command(..) => editor.run_place_looked_for(editor.tiled().0.buffer()),
            What::Over => false,
        }
    }

    /// Whether keys are held until a project is known.
    pub fn holds_for_project(&self) -> bool {
        self.project_wait.is_some()
    }

    /// Runs the next of what is held once the project is known, or known to be none: the command, or one input.
    /// Returns what the host should do before it asks for the next, or `None` if nothing may run now.
    pub fn run_held_for_project(&mut self, editor: &mut Editor) -> Option<Effects> {
        let wait = self.project_wait.as_ref()?;
        let what = wait.what;
        let same = wait.place == Place::of(editor);
        let dropped = match what {
            What::Menu(menu) if !same || self.menu_name() != Some(menu) => Some(format!(
                "The {menu} menu's keys were dropped: the window changed"
            )),
            What::Command(..) if !same => Some(WENT_ON.to_owned()),
            _ => None,
        };
        if dropped.is_none() && self.still_waits(editor, what) {
            return None;
        }
        let mut wait = self.project_wait.take()?;
        if let Some(said) = dropped {
            editor.message(said);
            return Some(Effects {
                redraw: true,
                ..Effects::default()
            });
        }
        let effects = if let What::Command(id, args) = what {
            self.as_input(editor, |this, editor| {
                let ran = this.run_or_read(editor, id, args, Invocation::default()).0;
                ran.union(this.after_prompts(editor))
            })
        } else {
            let input = wait.held.pop_front()?;
            if asking(editor) {
                editor.prompt_says("what was typed before this question was dropped");
                return Some(Effects {
                    redraw: true,
                    ..Effects::default()
                });
            }
            self.replay_held(editor, VecDeque::from([input]), Effects::default())
        };
        if !effects.exit {
            self.keep_held(wait);
        }
        Some(effects)
    }

    /// Keeps the input of `wait` that did not run yet: behind what waits now, if what ran does, else for the next
    /// call.
    fn keep_held(&mut self, mut wait: ProjectWait) {
        if wait.held.is_empty() {
            return;
        }
        if let Some(again) = self.held_queue() {
            again.append(&mut wait.held);
        } else {
            wait.what = What::Over;
            self.project_wait = Some(wait);
        }
    }
}
