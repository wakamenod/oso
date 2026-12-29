//! Keys for a device that has them (ADR 0357, step 4): before any keymap, a key oso does not keep
//! goes to the device the selected window shows, through the host.
//!
//! Must not depend on: `app` or the device's helper. What goes to the device waits with the
//! commands' requests, in order, each key with the buffer it was meant for, until the host takes
//! them after the event.
//!
//! - While a device's hint letters read the keys (step 5), each goes to the host the same way, also one
//!   oso keeps: none runs a command.
//! - While a prompt, a menu, a search or a key sequence of oso's reads the keys, the device gets
//!   none. It has them again afterwards.
//! - No key for a device is recorded into a keyboard macro, kept for `view-lossage` as itself, or
//!   said anywhere.
//! - A key held for something else, as for a look at the clipboard, is one for the device: if that
//!   lost the keys meanwhile, it is dropped, and never runs a command of oso's.

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{Args, Effects, Invocation};
use oso_core::editor::{DeviceRequest, Editor, TypedKey};
use oso_core::key::{Key, KeyPress, Modifiers};
use oso_core::keymap::is_cancel;

use super::Dispatcher;
use super::hold_all;
use super::kept::oso_keeps;
use super::paste_guard::pastes;
use crate::commands::device_keys::TAKE_BACK;

impl Dispatcher {
    /// Whether what is typed now goes to the device, and so its header says it: it has the keys and
    /// nothing of oso's reads them.
    pub(crate) fn device_has_keys(&self, editor: &Editor) -> bool {
        (editor.device_reads_keys().is_some() && editor.device_hinted().is_none())
            && !self.reads_a_sequence(editor)
            && !self.describing()
    }

    /// The device `key` goes to, if one gets it now or once what holds it lets it go.
    pub(crate) fn device_for(&self, editor: &Editor, key: KeyPress) -> Option<BufferId> {
        // The hint letters read every key, as a web page's do, and say what each of oso's own does.
        let quoted = editor.device_key_quoted() || editor.device_hinted().is_some();
        let kept = (oso_keeps(key) || pastes(key)) && !quoted;
        let id = editor.device_reads_keys().filter(|_| !kept)?;
        (!self.reads_a_sequence(editor)).then_some(id)
    }

    /// Sends `key` to the device that has the keys, or takes them back at `C-g`. `None` when the
    /// key is oso's, for the keymaps to resolve.
    pub(super) fn route_to_device(
        &mut self,
        editor: &mut Editor,
        key: KeyPress,
    ) -> Option<Effects> {
        if let Some(id) = self.device_for(editor, key) {
            editor.quote_device_key(false);
            send(editor, id, key);
            return Some(Effects::default());
        }
        if !is_cancel(key) || !self.device_has_keys(editor) {
            return None;
        }
        let command = self.registry.lookup(TAKE_BACK)?;
        Some(self.as_input(editor, |this, editor| {
            this.run_or_read(editor, command, Args::NONE, Invocation::default())
                .0
        }))
    }

    /// Sends `text`, a key's several characters, to the device that has the keys, a key for each.
    /// Whether it went there.
    pub(super) fn text_to_device(&mut self, editor: &mut Editor, text: &str) -> bool {
        let Some(id) = editor
            .device_reads_keys()
            .filter(|_| !self.reads_a_sequence(editor))
        else {
            return false;
        };
        editor.quote_device_key(false);
        typed(text).for_each(|key| send(editor, id, key));
        true
    }

    /// `key` as input held while `!` or a large undo goes on.
    pub(super) fn for_all(&self, editor: &Editor, key: KeyPress) -> hold_all::Held {
        match self.device_for(editor, key) {
            Some(id) => hold_all::Held::Device(key, self.from_socket, id),
            None => hold_all::Held::Key(key, self.from_socket),
        }
    }

    /// Handles `key`, held until now for the device `id` shows, which gets it if it has the keys
    /// still.
    pub(super) fn held_for_device(
        &mut self,
        editor: &mut Editor,
        key: KeyPress,
        id: BufferId,
    ) -> Effects {
        if editor.device_typed_at() != Some(id) {
            return Effects::default();
        }
        self.as_held(editor, |this, editor| this.handle_key(editor, key))
    }
}

fn send(editor: &mut Editor, buffer: BufferId, key: KeyPress) {
    editor.request_device(DeviceRequest::Key {
        buffer,
        key: TypedKey(key),
    });
}

/// The keys that type `text`, a character each.
pub(super) fn typed(text: &str) -> impl Iterator<Item = KeyPress> + '_ {
    text.chars().map(|c| KeyPress {
        modifiers: Modifiers::NONE,
        key: Key::Char(c),
    })
}

/// Whether a key typed now may be a password's meant for a device, whoever has the keys: the
/// selected buffer is one, with no prompt over it.
pub(super) fn over_a_device(editor: &Editor) -> bool {
    let buffer = editor.current().1;
    buffer.is_internal() && buffer.mode() == Mode::Device
}

// The commands that hand the keys over are there on macOS alone.
#[cfg(all(test, target_os = "macos"))]
mod tests;
