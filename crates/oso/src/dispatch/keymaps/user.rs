//! The user's keymap from the configuration and their `[keys.session]`, which wait for a
//! pending prefix key to go in, and the keymaps they replace, for the caller to drop elsewhere
//! (ADR 0108, ADR 0132); and whether `RET` sends in a native session's composer (ADR 0340).
//!
//! Must not depend on: `app` or winit.

use oso_core::key::{Key, KeyPress, NamedKey};
use oso_core::keymap::{Binding, Keymap};

use crate::terminal::route;

use super::super::Dispatcher;

/// The key `[sessions] ret_sends` is about.
const RET: KeyPress = KeyPress::plain(Key::Named(NamedKey::Return));

/// The user's keymap from the configuration, which waits for a pending prefix key to go in
/// (ADR 0108).
impl Dispatcher {
    /// Puts in the user's keymap that waited for a prefix key, once none is pending. The one
    /// it replaces waits in turn, for [`Dispatcher::take_replaced_keymap`].
    pub(in crate::dispatch) fn take_waiting_user(&mut self) {
        if !self.resolver.pending().is_empty() {
            return;
        }
        self.menus.take_waiting();
        if let Some(user) = self.user_waiting.take() {
            let old = std::mem::replace(&mut self.keymaps.user, user);
            self.replaced.push(old);
        }
        if let Some((keys, help)) = self.session_waiting.take() {
            let old = self.put_session_keys(keys, help);
            self.replaced.push(old);
        }
    }

    /// Puts the user's keys from the configuration just above the global keymap, in place of
    /// those before; an empty keymap takes them away (ADR 0108). While a prefix key is
    /// pending, they wait for it to resolve, so that its next key reads the keymaps it
    /// started in.
    ///
    /// Returns the keymap this replaces now, the one in force or one that was waiting, for the
    /// caller to drop elsewhere: a large one takes milliseconds to drop. One that a waiting
    /// keymap replaces later is kept for [`Dispatcher::take_replaced_keymap`].
    pub fn set_user_keymap(&mut self, user: Keymap) -> Option<Keymap> {
        if self.resolver.pending().is_empty() {
            if let Some(stale) = self.user_waiting.take() {
                self.replaced.push(stale);
            }
            Some(std::mem::replace(&mut self.keymaps.user, user))
        } else {
            self.user_waiting.replace(user)
        }
    }

    /// Puts the user's `[keys.session]` above a session's terminal's keys, in place of those
    /// before, with `help`, what `C-c ?` says of them, or `None` for the default line
    /// (ADR 0132). They wait for a pending prefix key as [`Dispatcher::set_user_keymap`]'s do,
    /// and the keymap this replaces now is returned in the same way.
    ///
    /// Keys that would take `C-c C-c` or `C-c M-d` from the terminal are not put in, as the
    /// configuration refuses them: `C-c` would no longer reach the program, or char mode
    /// would not start. The default line is said then.
    pub fn set_session_keys(&mut self, keys: Keymap, help: Option<String>) -> Option<Keymap> {
        let takes = |key| keys.lookup(&[route::C_C, key]).is_some();
        let (keys, help) = if takes(route::C_C) || takes(route::M_D) {
            log::warn!("session keys that bind C-c C-c or C-c M-d were not put in");
            (Keymap::new(), None)
        } else {
            (keys, help)
        };
        if self.resolver.pending().is_empty() {
            if let Some((stale, _)) = self.session_waiting.take() {
                self.replaced.push(stale);
            }
            Some(self.put_session_keys(keys, help))
        } else {
            self.session_waiting
                .replace((keys, help))
                .map(|(stale, _)| stale)
        }
    }

    /// Puts in the user's session keys and their line, and returns the keys they replace.
    fn put_session_keys(&mut self, keys: Keymap, help: Option<String>) -> Keymap {
        self.keymaps.session_help.set(help);
        std::mem::replace(&mut self.keymaps.user_session, keys)
    }

    /// Makes `RET` in a native session's composer send, with `S-RET` breaking a line, or break a
    /// line as elsewhere (ADR 0340). Whether that changed. It waits for no pending prefix key: only
    /// keys on their own change.
    pub fn set_ret_sends(&mut self, on: bool) -> bool {
        let changes = self.sends_from_composer(RET) != on;
        if changes {
            self.keymaps.modes.set_ret_sends(&self.registry, on);
        }
        changes
    }

    /// Whether `key` alone sends from a native session's composer. Held down, it must not: a
    /// repeat would send what is queued next, or what a prompt that it answered put there.
    pub fn sends_from_composer(&self, key: KeyPress) -> bool {
        let send = self.registry.lookup("native-composer-send");
        send.is_some_and(|send| {
            self.keymaps.composer().lookup(&[key]) == Some(Binding::Command(send))
        })
    }

    /// A user's keymap that a waiting one replaced, once its prefix key resolved, for the
    /// caller to drop elsewhere. Call it until it gives `None`.
    pub fn take_replaced_keymap(&mut self) -> Option<Keymap> {
        self.replaced.pop()
    }
}
