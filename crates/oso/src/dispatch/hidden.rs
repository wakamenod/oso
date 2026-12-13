//! The commands and menus the editor hides until their feature is set up (ADR 0191): their
//! default keys are unbound while they are hidden, and the names are what `M-x`, `where-is`,
//! `describe-key`, `open-menu`, the dev socket's `run-command` and the agent channel leave out.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! The host sets the names on the editor. The global keymap follows them at the next input,
//! built again from the default keys with those of hidden names left out, so a prefix that
//! binds only hidden keys, such as `C-c n`, is undefined. A key the user binds to a hidden
//! command or menu, or one pending when it was hidden, is taken as undefined, and nothing runs
//! a hidden command any other way either.

use std::sync::Arc;

use oso_core::command::{CommandError, CommandId, ExecuteError, Registry};
use oso_core::editor::Editor;
use oso_core::keymap::Keymap;
use oso_core::menu::MenuId;

use super::{Dispatcher, Effects};

/// The names the global keymap was last built for, and the default keys it is built from.
#[derive(Default)]
pub(super) struct HiddenKeys {
    names: Arc<[&'static str]>,
    /// The global keymap the dispatcher was made with, once a name was first hidden.
    defaults: Option<Keymap>,
}

impl Dispatcher {
    /// Builds the global keymap again if the names `editor` hides have changed since it was
    /// last built: the default keys, without those of a hidden command or menu.
    pub(super) fn follow_hidden(&mut self, editor: &Editor) {
        let names = editor.hidden_commands();
        let kept = &self.hidden.names;
        if Arc::ptr_eq(names, kept) || names[..] == kept[..] {
            return;
        }
        self.hidden.names = Arc::clone(names);
        if names.is_empty() {
            if let Some(defaults) = self.hidden.defaults.take() {
                self.keymaps.global = defaults;
            }
            return;
        }
        let commands: Vec<CommandId> = names
            .iter()
            .filter_map(|n| self.registry.lookup(n))
            .collect();
        let in_force = self.menus_in_force();
        let menus: Vec<MenuId> = names.iter().filter_map(|n| in_force.lookup(n)).collect();
        let defaults =
            (self.hidden.defaults).get_or_insert_with(|| std::mem::take(&mut self.keymaps.global));
        self.keymaps.global = without(defaults, &commands, &menus);
    }

    /// Says that keys which came to a hidden command are undefined, as a key to a menu no
    /// longer defined says: the user's own, or ones pending as it was hidden.
    pub(super) fn hidden_key(&mut self, editor: &mut Editor) -> Effects {
        log::debug!("a key came to a hidden command");
        editor.echo_error("That key is undefined");
        self.note_undefined_and_forget(editor);
        Effects::default()
    }

    /// Why the command `id` does not run now, if it does not: nothing runs one `editor` hides,
    /// from a menu's head or a macro either; else as [`Dispatcher::answer_refused`] says.
    pub(super) fn refused(&self, editor: &Editor, id: CommandId) -> Option<ExecuteError> {
        (self.hidden_refused(editor, id)).or_else(|| self.answer_refused(editor, id))
    }

    /// The names hidden as the global keymap was last built, for what has no editor at hand.
    pub(super) fn hidden_now(&self) -> &[&'static str] {
        &self.hidden.names
    }

    /// Whether `editor` hides the command `id`.
    pub(super) fn hides(&self, editor: &Editor, id: CommandId) -> bool {
        hides(&self.registry, editor, id)
    }

    /// Why the command `id` does not run, if `editor` hides it.
    fn hidden_refused(&self, editor: &Editor, id: CommandId) -> Option<ExecuteError> {
        let command = self.registry.get(id).filter(|_| self.hides(editor, id))?;
        Some(ExecuteError::Failed {
            command: command.name,
            error: CommandError::new("not set up"),
        })
    }

    /// Whether `editor` hides the menu `id` of those in force.
    pub(super) fn hides_menu(&self, editor: &Editor, id: MenuId) -> bool {
        let hidden = editor.hidden_commands();
        !hidden.is_empty()
            && (self.menus_in_force().get(id)).is_some_and(|menu| hidden.contains(&menu.name()))
    }
}

/// Whether `editor` hides the command `id` of `registry`.
pub(super) fn hides(registry: &Registry, editor: &Editor, id: CommandId) -> bool {
    let hidden = editor.hidden_commands();
    !hidden.is_empty() && (registry.get(id)).is_some_and(|command| hidden.contains(&command.name))
}

/// `defaults` without the keys of the commands and menus given. The default keymap binds keys
/// and leaves none undefined, so its bindings and its text command are all there is to copy.
fn without(defaults: &Keymap, commands: &[CommandId], menus: &[MenuId]) -> Keymap {
    let mut keymap = Keymap::new();
    defaults.bindings(|keys, id| {
        if !commands.contains(&id)
            && let Err(e) = keymap.bind(keys, id)
        {
            log::error!("a default key did not bind again: {e:?}");
        }
    });
    defaults.menu_bindings(|keys, id| {
        if !menus.contains(&id)
            && let Err(e) = keymap.bind_menu(keys, id)
        {
            log::error!("a default menu key did not bind again: {e:?}");
        }
    });
    if let Some(text) = defaults.text_command() {
        keymap.set_text_command(text);
    }
    keymap
}
