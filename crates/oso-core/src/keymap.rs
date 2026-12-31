//! Keymaps with prefix keys, and the resolver that turns key presses into
//! commands (ADR 0034).
//!
//! Must not depend on: winit or the concrete commands; the tip crate translates
//! key events and supplies the bindings.
//!
//! - A [`Keymap`] maps a [`KeyPress`] to a command or to a nested prefix
//!   keymap: `C-x` is a prefix, `C-x C-c` a command under it.
//! - [`Layers`] are the keymaps active at a moment, highest priority first:
//!   keymap at point, minor modes, major mode, the user's, the window's, global (architecture.md).
//! - A [`KeyResolver`] keeps the keys of a pending prefix between presses.
//!   `C-x` waits, `C-x C-c` resolves to a command, an unbound sequence is
//!   reported and clears the prefix, and `C-g` cancels a pending prefix.
//! - A keymap may have a text command, which runs for a key that types a
//!   character ([`KeyPress::text`]) and that it does not bind otherwise. It counts
//!   as a binding of that key in the layers (ADR 0056).
//! - A key may open a menu ([`Keymap::bind_menu`]), named by its [`MenuId`] (ADR 0117).
//! - A keymap may leave a sequence undefined ([`Keymap::unbind`]), which hides what
//!   a lower layer binds it to, as the user's layer does (ADR 0108).
//! - A key no layer binds is read again as Emacs's translations read it: without Shift
//!   (ADR 0071), then `C-i` as `TAB`, which a terminal sends for it (ADR 0214).
//!
//! Bindings refer to commands by [`CommandId`], resolved from names once,
//! when the keymap is built, so a key press costs a few hash lookups and no
//! allocation.

use std::collections::HashMap;
use std::fmt;

use crate::command::{CommandId, Registry};
use crate::key::{Key, KeyPress, KeySequence, Modifiers, NamedKey};
use crate::menu::MenuId;

/// What a key is bound to in a keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding<'a> {
    /// Run this command.
    Command(CommandId),
    /// Wait for another key, and look it up in this keymap.
    Prefix(&'a Keymap),
    /// Open this menu (ADR 0117).
    Menu(MenuId),
    /// Nothing: the sequence is undefined here, and lower layers are not asked.
    Undefined,
}

/// What a keymap holds for a key.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Command(CommandId),
    Prefix(Keymap),
    Menu(MenuId),
    Undefined,
}

/// Key bindings, possibly nested under prefix keys.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Keymap {
    bindings: HashMap<KeyPress, Entry>,
    /// What a key that types a character runs, if `bindings` does not have it.
    text: Option<CommandId>,
    /// Whether a key neither `bindings` nor `text` has is undefined, rather than left to
    /// lower layers: a prefix made where [`Keymap::unbind`] had left a key undefined.
    hides: bool,
}

impl Keymap {
    /// An empty keymap.
    pub fn new() -> Self {
        Self::default()
    }

    /// A keymap from a table of key sequences in Emacs notation and command
    /// names, such as `("C-x C-c", "save-buffers-kill-terminal")`.
    pub fn from_table(registry: &Registry, table: &[(&str, &str)]) -> Result<Self, TableError> {
        let mut keymap = Self::new();
        for &(keys, command) in table {
            let error = |reason| TableError {
                keys: keys.to_owned(),
                command: command.to_owned(),
                reason,
            };
            let sequence: KeySequence = keys.parse().map_err(|e: crate::key::ParseKeyError| {
                error(TableErrorReason::Notation(e.to_string()))
            })?;
            let id = registry
                .lookup(command)
                .ok_or_else(|| error(TableErrorReason::UnknownCommand))?;
            keymap
                .bind(&sequence.0, id)
                .map_err(|e| error(TableErrorReason::Bind(e)))?;
        }
        Ok(keymap)
    }

    /// Binds `keys` to `command`, creating prefix keymaps as needed.
    ///
    /// Fails, and leaves the keymap unchanged, if `keys` is empty, already
    /// bound or undefined, a prefix of other bindings, or starts with a key bound to a
    /// command. A key on the way that [`Keymap::unbind`] left undefined becomes a prefix
    /// that hides what lower layers bind under it, as Emacs makes a fresh prefix map.
    pub fn bind(&mut self, keys: &[KeyPress], command: CommandId) -> Result<(), BindError> {
        self.bind_entry(keys, Entry::Command(command))
    }

    /// Binds `keys` to open `menu` (ADR 0117), as [`Keymap::bind`] binds them to a command and
    /// with its rules.
    pub fn bind_menu(&mut self, keys: &[KeyPress], menu: MenuId) -> Result<(), BindError> {
        self.bind_entry(keys, Entry::Menu(menu))
    }

    fn bind_entry(&mut self, keys: &[KeyPress], entry: Entry) -> Result<(), BindError> {
        let (last, map) = self.prefix_for(keys)?;
        match map.bindings.get(last) {
            None => {
                map.bindings.insert(*last, entry);
                Ok(())
            }
            Some(Entry::Command(_) | Entry::Menu(_) | Entry::Undefined) => {
                Err(BindError::AlreadyBound)
            }
            Some(Entry::Prefix(_)) => Err(BindError::IsPrefix),
        }
    }

    /// Leaves `keys` undefined, so that a lower layer's binding of it, and of every longer
    /// sequence it starts, is hidden (ADR 0108, ADR 0110). On a prefix, the prefix stays, and hides
    /// what lower layers bind under it that it does not. Unbinding twice changes nothing.
    ///
    /// Fails, and leaves the keymap unchanged, if `keys` is empty, bound to a command or a
    /// menu, or starts with a key bound to one.
    pub fn unbind(&mut self, keys: &[KeyPress]) -> Result<(), BindError> {
        let (last, map) = self.prefix_for(keys)?;
        match map.bindings.get_mut(last) {
            None => {
                map.bindings.insert(*last, Entry::Undefined);
                Ok(())
            }
            Some(Entry::Undefined) => Ok(()),
            Some(Entry::Prefix(sub)) => {
                sub.hide();
                Ok(())
            }
            Some(Entry::Command(_) | Entry::Menu(_)) => Err(BindError::AlreadyBound),
        }
    }

    /// Makes this keymap, and every prefix keymap under it, hide what lower layers bind.
    fn hide(&mut self) {
        self.hides = true;
        for entry in self.bindings.values_mut() {
            if let Entry::Prefix(sub) = entry {
                sub.hide();
            }
        }
    }

    /// The last key of `keys`, and the keymap it goes in, creating prefix keymaps as needed.
    /// One made under a keymap that hides, or where a key was undefined, hides too.
    fn prefix_for<'k>(
        &mut self,
        keys: &'k [KeyPress],
    ) -> Result<(&'k KeyPress, &mut Keymap), BindError> {
        let (last, prefix) = keys.split_last().ok_or(BindError::Empty)?;
        // Prefix keymaps are created only where none existed, so nothing
        // deeper can conflict, and an error never leaves one behind.
        let mut map = self;
        for (i, key) in prefix.iter().enumerate() {
            let hides = map.hides;
            let entry = map.bindings.entry(*key).or_insert_with(|| {
                Entry::Prefix(Keymap {
                    hides,
                    ..Keymap::new()
                })
            });
            if matches!(entry, Entry::Undefined) {
                *entry = Entry::Prefix(Keymap {
                    hides: true,
                    ..Keymap::new()
                });
            }
            match entry {
                Entry::Prefix(sub) => map = sub,
                Entry::Command(_) | Entry::Menu(_) | Entry::Undefined => {
                    return Err(BindError::NonPrefix { len: i + 1 });
                }
            }
        }
        Ok((last, map))
    }

    /// Makes `command` run for every key that types a character and is not
    /// bound here. A prefix keymap has none, so `C-x a` types nothing.
    pub fn set_text_command(&mut self, command: CommandId) {
        self.text = Some(command);
    }

    /// The command that keys typing a character run, if this keymap has one.
    pub fn text_command(&self) -> Option<CommandId> {
        self.text
    }

    /// What `key` is bound to in this keymap, without descending.
    pub fn get(&self, key: KeyPress) -> Option<Binding<'_>> {
        match self.bindings.get(&key) {
            Some(Entry::Command(command)) => Some(Binding::Command(*command)),
            Some(Entry::Prefix(sub)) => Some(Binding::Prefix(sub)),
            Some(Entry::Menu(menu)) => Some(Binding::Menu(*menu)),
            Some(Entry::Undefined) => Some(Binding::Undefined),
            None => self
                .text
                .filter(|_| key.text().is_some())
                .map(Binding::Command)
                .or(self.hides.then_some(Binding::Undefined)),
        }
    }

    /// What the whole sequence `keys` is bound to, descending through
    /// prefix keymaps. `None` if it is unbound here, including when a
    /// shorter part of it is bound to a command. [`Binding::Undefined`] if it, or a
    /// shorter part of it, is undefined here.
    pub fn lookup(&self, keys: &[KeyPress]) -> Option<Binding<'_>> {
        let (first, rest) = keys.split_first()?;
        let mut binding = self.get(*first)?;
        for key in rest {
            match binding {
                Binding::Prefix(sub) => binding = sub.get(*key)?,
                Binding::Command(_) | Binding::Menu(_) => return None,
                Binding::Undefined => break,
            }
        }
        Some(binding)
    }

    /// Calls `f` with every key sequence bound to a command here, through prefix keymaps,
    /// in no particular order, as `where-is` reads them (ADR 0076). A text command has no
    /// sequence of its own and is left out.
    pub fn bindings(&self, mut f: impl FnMut(&[KeyPress], CommandId)) {
        let mut keys = Vec::new();
        self.visit(&mut keys, &mut f);
    }

    fn visit(&self, keys: &mut Vec<KeyPress>, f: &mut impl FnMut(&[KeyPress], CommandId)) {
        for (key, entry) in &self.bindings {
            keys.push(*key);
            match entry {
                Entry::Command(command) => f(keys, *command),
                Entry::Prefix(sub) => sub.visit(keys, f),
                Entry::Menu(_) | Entry::Undefined => {}
            }
            keys.pop();
        }
    }

    /// Calls `f` with every key sequence bound to a menu here, through prefix keymaps, in no
    /// particular order, as `open-menu`'s completion shows a menu's key (ADR 0117).
    pub fn menu_bindings(&self, mut f: impl FnMut(&[KeyPress], MenuId)) {
        let mut keys = Vec::new();
        self.visit_menus(&mut keys, &mut f);
    }

    fn visit_menus(&self, keys: &mut Vec<KeyPress>, f: &mut impl FnMut(&[KeyPress], MenuId)) {
        for (key, entry) in &self.bindings {
            keys.push(*key);
            match entry {
                Entry::Menu(menu) => f(keys, *menu),
                Entry::Prefix(sub) => sub.visit_menus(keys, f),
                Entry::Command(_) | Entry::Undefined => {}
            }
            keys.pop();
        }
    }

    /// The number of keys bound at this level, prefixes and undefined keys included.
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Whether no key does anything here: nothing is bound or undefined, it has no text
    /// command, and it hides nothing.
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty() && self.text.is_none() && !self.hides
    }
}

/// Why [`Keymap::bind`] refused a binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindError {
    /// The key sequence is empty.
    Empty,
    /// The sequence is already bound to a command or a menu, or left undefined.
    AlreadyBound,
    /// The sequence is a prefix key with bindings under it.
    IsPrefix,
    /// The first `len` keys are bound to a command or a menu, or left undefined, so they
    /// cannot be a prefix.
    NonPrefix { len: usize },
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the key sequence is empty"),
            Self::AlreadyBound => f.write_str("the key sequence is already bound"),
            Self::IsPrefix => f.write_str("the key sequence is a prefix key"),
            Self::NonPrefix { len } => {
                write!(
                    f,
                    "its first {len} key(s) are bound to a command or a menu, not a prefix"
                )
            }
        }
    }
}

impl std::error::Error for BindError {}

/// A row of a binding table that cannot be bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    pub keys: String,
    pub command: String,
    pub reason: TableErrorReason,
}

/// Why a row of a binding table cannot be bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableErrorReason {
    /// The keys are not valid Emacs notation.
    Notation(String),
    /// No command has this name.
    UnknownCommand,
    /// The binding conflicts with another one.
    Bind(BindError),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            keys,
            command,
            reason,
        } = self;
        write!(f, "cannot bind {keys:?} to {command:?}: ")?;
        match reason {
            TableErrorReason::Notation(e) => f.write_str(e),
            TableErrorReason::UnknownCommand => f.write_str("no such command"),
            TableErrorReason::Bind(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TableError {}

/// The keymaps active at one moment.
///
/// Lookup tries them from the highest priority down: keymap at point, minor
/// modes, major mode, the user's, global (architecture.md, ADR 0108). The first
/// keymap that binds the whole sequence, to a command or a prefix, or leaves it
/// undefined, decides; keymaps that do not bind it are skipped.
#[derive(Debug, Clone, Copy)]
pub struct Layers<'a> {
    /// The keymap of the text or overlay at point.
    pub at_point: Option<&'a Keymap>,
    /// Keymaps of the active minor modes, highest priority first.
    pub minor: &'a [&'a Keymap],
    /// The keymap of the buffer's major mode.
    pub major: Option<&'a Keymap>,
    /// The user's keys from the configuration, just above the global keymap, as Emacs's
    /// `global-set-key` writes into `global-map` (ADR 0108).
    pub user: Option<&'a Keymap>,
    /// Keys that take the place of the global ones for what the selected window keeps, as the way back from
    /// a jump: below the user's, which go first (ADR 0088, ADR 0138).
    pub window: Option<&'a Keymap>,
    /// The global keymap.
    pub global: &'a Keymap,
}

impl<'a> Layers<'a> {
    /// Only the global keymap.
    pub fn global(global: &'a Keymap) -> Self {
        Self {
            at_point: None,
            minor: &[],
            major: None,
            user: None,
            window: None,
            global,
        }
    }

    /// The keymaps, highest priority first.
    pub fn iter(&self) -> impl Iterator<Item = &'a Keymap> {
        self.at_point
            .into_iter()
            .chain(self.minor.iter().copied())
            .chain(self.major)
            .chain(self.user)
            .chain(self.window)
            .chain(std::iter::once(self.global))
    }

    /// What `keys` is bound to in the first keymap that binds it.
    pub fn lookup(&self, keys: &[KeyPress]) -> Option<Binding<'a>> {
        self.iter().find_map(|keymap| keymap.lookup(keys))
    }

    /// The text command of the first keymap that has one, for text that comes
    /// from an input method and not from one key. A layer without one lets the
    /// next one's through, so a layer that must take no text gives itself one that
    /// refuses it, or is the only layer.
    pub fn text_command(&self) -> Option<CommandId> {
        self.iter().find_map(Keymap::text_command)
    }
}

/// The result of feeding one key to a [`KeyResolver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution<'a> {
    /// The keys so far form a command: run it. The prefix is cleared. A last `C-i` that
    /// forms nothing but as `TAB` forms what `TAB` does (ADR 0214).
    Command(CommandId),
    /// The keys so far are bound to nothing, but with Shift taken off the last
    /// one they form a command, as Emacs's shift translation finds: run it as
    /// shifted, which a motion takes as selecting (ADR 0071). The prefix is
    /// cleared. A key that forms a prefix without Shift is [`Resolution::Pending`].
    Shifted(CommandId),
    /// The keys so far, or with Shift taken off the last one as for
    /// [`Resolution::Shifted`], open this menu (ADR 0117). The prefix is cleared.
    Menu(MenuId),
    /// The keys so far are a prefix: wait for the next key.
    Pending,
    /// The keys so far are bound to nothing, or a layer leaves them undefined. The prefix
    /// is cleared; the keys are given for the report ("C-x C-z is undefined").
    Unbound(&'a [KeyPress]),
    /// The cancel key (`C-g`) was pressed while a prefix was pending. The
    /// prefix is cleared.
    Cancelled,
}

/// `C-g`, which cancels a pending prefix.
pub const CANCEL: KeyPress = crate::key::CANCEL;

/// Whether `key` is `C-g`, with Shift or not (`C-G`): the key that is never the user's, which
/// the dispatcher, `M-x`'s bindings and the configuration file all judge by (ADR 0108, ADR 0110).
pub fn is_cancel(key: KeyPress) -> bool {
    crate::key::cancels(key)
}

/// Turns key presses into commands, keeping the keys of a pending prefix.
///
/// Each key is looked up as part of the whole pending sequence from the top
/// of every layer, so the resolver holds no references into keymaps, and
/// the layers may change between keys.
#[derive(Debug, Default)]
pub struct KeyResolver {
    /// The pending prefix, or the unbound sequence last reported.
    keys: Vec<KeyPress>,
    /// Whether `keys` is the unbound sequence last reported, to be cleared
    /// on the next key. Keeping it until then lets [`Resolution::Unbound`]
    /// borrow it.
    reported: bool,
}

impl KeyResolver {
    /// A resolver with nothing pending.
    pub fn new() -> Self {
        Self::default()
    }

    /// The keys of the pending prefix, empty if none is pending.
    pub fn pending(&self) -> &[KeyPress] {
        if self.reported { &[] } else { &self.keys }
    }

    /// Drops the pending prefix.
    pub fn reset(&mut self) {
        self.keys.clear();
        self.reported = false;
    }

    /// Feeds one key press, looked up in `layers`.
    ///
    /// `C-g` with a prefix pending always cancels it, whatever the keymaps
    /// bind, as in Emacs. With nothing pending it is an ordinary key.
    pub fn feed(&mut self, layers: &Layers<'_>, key: KeyPress) -> Resolution<'_> {
        if self.reported {
            self.reset();
        }
        if key == CANCEL && !self.keys.is_empty() {
            self.reset();
            return Resolution::Cancelled;
        }
        // Reuses the buffer: no allocation once it has grown to the longest
        // prefix.
        self.keys.push(key);
        match layers.lookup(&self.keys) {
            Some(Binding::Command(id)) => {
                self.keys.clear();
                Resolution::Command(id)
            }
            Some(Binding::Menu(menu)) => {
                self.keys.clear();
                Resolution::Menu(menu)
            }
            Some(Binding::Prefix(_)) => Resolution::Pending,
            // An undefined sequence is taken without Shift as an unbound one is, as Emacs
            // translates a key bound to nil (ADR 0110).
            Some(Binding::Undefined) | None => match self.unshift_last(layers, key) {
                Some(Binding::Command(id)) => {
                    self.keys.clear();
                    Resolution::Shifted(id)
                }
                Some(Binding::Menu(menu)) => {
                    self.keys.clear();
                    Resolution::Menu(menu)
                }
                Some(Binding::Prefix(_)) => Resolution::Pending,
                Some(Binding::Undefined) | None => match self.tab_for_last(layers, key) {
                    Some(Binding::Command(id)) => {
                        self.keys.clear();
                        Resolution::Command(id)
                    }
                    Some(Binding::Menu(menu)) => {
                        self.keys.clear();
                        Resolution::Menu(menu)
                    }
                    Some(Binding::Prefix(_)) => Resolution::Pending,
                    Some(Binding::Undefined) | None => {
                        self.reported = true;
                        Resolution::Unbound(&self.keys)
                    }
                },
            },
        }
    }

    /// What the pending keys form with `key`, their last, read as `TAB` if it is `C-i`, as
    /// Emacs reads it, where the character `C-i` types is the tab (ADR 0214). Meta and Super
    /// stay: `C-M-i` is `M-TAB`. As with [`Self::unshift_last`], what forms something keeps
    /// `TAB` among the pending keys, and a sequence left undefined forms nothing.
    fn tab_for_last<'a>(&mut self, layers: &Layers<'a>, key: KeyPress) -> Option<Binding<'a>> {
        if key.key != Key::Char('i') || !key.modifiers.contains(Modifiers::CONTROL) {
            return None;
        }
        let last = self.keys.len() - 1;
        self.keys[last] = KeyPress {
            modifiers: key.modifiers.without(Modifiers::CONTROL),
            key: Key::Named(NamedKey::Tab),
        };
        let found = layers
            .lookup(&self.keys)
            .filter(|binding| *binding != Binding::Undefined);
        if found.is_none() {
            self.keys[last] = key;
        }
        found
    }

    /// What the pending keys form with `key`, their last, taken without Shift, as
    /// Emacs's shift translation reads it. If they form something, `key` stays
    /// unshifted among the pending keys, so a prefix goes on as the one bound. A sequence
    /// left undefined forms nothing.
    fn unshift_last<'a>(&mut self, layers: &Layers<'a>, key: KeyPress) -> Option<Binding<'a>> {
        let unshifted = key.unshifted()?;
        let last = self.keys.len() - 1;
        self.keys[last] = unshifted;
        let found = layers
            .lookup(&self.keys)
            .filter(|binding| *binding != Binding::Undefined);
        if found.is_none() {
            self.keys[last] = key;
        }
        found
    }
}

/// Displays keys in Emacs notation, separated by spaces, without
/// allocating a [`KeySequence`].
pub fn display_keys(keys: &[KeyPress]) -> impl fmt::Display + '_ {
    struct Keys<'a>(&'a [KeyPress]);
    impl fmt::Display for Keys<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            for (i, key) in self.0.iter().enumerate() {
                if i > 0 {
                    f.write_str(" ")?;
                }
                key.fmt(f)?;
            }
            Ok(())
        }
    }
    Keys(keys)
}

#[cfg(test)]
mod tests {
    use super::{
        BindError, Binding, CANCEL, KeyResolver, Keymap, Layers, Resolution, TableErrorReason,
        display_keys, is_cancel,
    };
    use crate::command::{ArgSpec, Args, Command, CommandError, CommandId, Ctx, Reach, Registry};
    use crate::key::{KeyPress, KeySequence};
    use proptest::prelude::*;
    use std::collections::HashMap;

    fn keys(s: &str) -> Vec<KeyPress> {
        s.parse::<KeySequence>().unwrap_or_else(|e| panic!("{e}")).0
    }

    fn noop(_: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
        Ok(())
    }

    /// A registry with commands named after the given names.
    fn registry(names: &[&'static str]) -> Registry {
        let mut registry = Registry::new();
        for name in names {
            registry
                .register(Command {
                    name,
                    doc: "A test command.",
                    args: ArgSpec::None,
                    reach: Reach::Look,
                    run: noop,
                    state: None,
                })
                .unwrap();
        }
        registry
    }

    #[test]
    fn bindings_lists_every_sequence_bound_to_a_command() {
        let registry = registry(&["forward-char", "save-buffer", "self-insert-command"]);
        let table = [
            ("C-f", "forward-char"),
            ("<right>", "forward-char"),
            ("C-x C-s", "save-buffer"),
        ];
        let mut keymap = Keymap::from_table(&registry, &table).unwrap();
        keymap.set_text_command(registry.lookup("self-insert-command").unwrap());
        let mut found = Vec::new();
        keymap.bindings(|keys, id| {
            let name = registry.get(id).unwrap().name;
            found.push((display_keys(keys).to_string(), name));
        });
        found.sort_unstable();
        assert_eq!(
            found,
            [
                ("<right>".to_owned(), "forward-char"),
                ("C-f".to_owned(), "forward-char"),
                ("C-x C-s".to_owned(), "save-buffer"),
            ]
        );
    }

    #[test]
    fn len_counts_the_keys_at_this_level() {
        let registry = registry(&["forward-char"]);
        let id = registry.lookup("forward-char").unwrap();
        let mut keymap = Keymap::default();
        assert!(keymap.is_empty());
        assert_eq!(keymap.len(), 0);
        keymap.bind(&keys("C-f"), id).unwrap();
        keymap.bind(&keys("C-x C-f"), id).unwrap();
        keymap.bind(&keys("C-x C-c"), id).unwrap();
        assert!(!keymap.is_empty());
        assert_eq!(keymap.len(), 2);
        assert_eq!(
            keymap.bind(&keys("C-f"), id).unwrap_err().to_string(),
            "the key sequence is already bound"
        );
    }

    const NAMES: &[&str] = &[
        "forward-char",
        "backward-char",
        "keyboard-quit",
        "quit",
        "find-file",
        "other",
    ];

    fn global(registry: &Registry) -> Keymap {
        Keymap::from_table(
            registry,
            &[
                ("C-f", "forward-char"),
                ("<right>", "forward-char"),
                ("C-b", "backward-char"),
                ("C-g", "keyboard-quit"),
                ("C-x C-c", "quit"),
                ("C-x C-f", "find-file"),
                ("C-x 4 f", "find-file"),
            ],
        )
        .unwrap()
    }

    fn id(registry: &Registry, name: &str) -> CommandId {
        registry.lookup(name).unwrap()
    }

    /// Feeds each key of `s` and returns what the resolver said, with
    /// commands as names and unbound sequences in notation.
    fn feed_all(
        resolver: &mut KeyResolver,
        layers: &Layers<'_>,
        registry: &Registry,
        s: &str,
    ) -> Vec<String> {
        keys(s)
            .into_iter()
            .map(|key| match resolver.feed(layers, key) {
                Resolution::Command(id) => registry.get(id).unwrap().name.to_owned(),
                Resolution::Shifted(id) => format!("shifted {}", registry.get(id).unwrap().name),
                Resolution::Pending => "pending".to_owned(),
                Resolution::Menu(_) => "menu".to_owned(),
                Resolution::Unbound(keys) => format!("unbound {}", display_keys(keys)),
                Resolution::Cancelled => "cancelled".to_owned(),
            })
            .collect()
    }

    // --- Menus ---

    #[test]
    fn menu_bindings_list_every_key_bound_to_a_menu_and_nothing_else() {
        let registry = registry(&["save"]);
        let save = registry.lookup("save").unwrap();
        let mut menus = crate::menu::Menus::new();
        let (toggles, windows) = (menus.id("toggles").unwrap(), menus.id("windows").unwrap());
        let mut keymap = Keymap::new();
        keymap.bind_menu(&keys("C-c t"), toggles).unwrap();
        keymap.bind_menu(&keys("<f5>"), windows).unwrap();
        keymap.bind(&keys("C-c s"), save).unwrap();
        keymap.unbind(&keys("C-c u")).unwrap();
        let mut listed = Vec::new();
        keymap.menu_bindings(|keys, menu| listed.push((display_keys(keys).to_string(), menu)));
        listed.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            listed,
            [("<f5>".to_owned(), windows), ("C-c t".to_owned(), toggles)]
        );
    }

    #[test]
    fn a_key_opens_a_menu_with_the_rules_of_a_command() {
        let registry = registry(&["save"]);
        let save = registry.lookup("save").unwrap();
        let mut menus = crate::menu::Menus::new();
        let toggles = menus.id("toggles").unwrap();
        let mut keymap = Keymap::new();
        keymap.bind_menu(&keys("C-c t"), toggles).unwrap();
        assert_eq!(keymap.lookup(&keys("C-c t")), Some(Binding::Menu(toggles)));
        assert_eq!(keymap.lookup(&keys("C-c t x")), None);
        assert_eq!(
            keymap.bind(&keys("C-c t"), save),
            Err(BindError::AlreadyBound)
        );
        assert_eq!(
            keymap.bind_menu(&keys("C-c t"), toggles),
            Err(BindError::AlreadyBound)
        );
        assert_eq!(
            keymap.bind_menu(&keys("C-c"), toggles),
            Err(BindError::IsPrefix)
        );
        assert_eq!(
            keymap.bind(&keys("C-c t x"), save),
            Err(BindError::NonPrefix { len: 2 })
        );
        assert_eq!(keymap.unbind(&keys("C-c t")), Err(BindError::AlreadyBound));
        // `bindings` lists commands only.
        let mut listed = 0;
        keymap.bindings(|_, _| listed += 1);
        assert_eq!(listed, 0);
        let layers = Layers::global(&keymap);
        let mut resolver = KeyResolver::new();
        assert_eq!(resolver.feed(&layers, keys("C-c")[0]), Resolution::Pending);
        assert_eq!(
            resolver.feed(&layers, keys("t")[0]),
            Resolution::Menu(toggles)
        );
        assert!(resolver.pending().is_empty());
        // Shift translation finds it as it finds a command (Q4).
        let other = menus.id("other").unwrap();
        let mut shifted = Keymap::new();
        shifted.bind_menu(&keys("C-c C-t"), other).unwrap();
        let layers = Layers::global(&shifted);
        assert_eq!(resolver.feed(&layers, keys("C-c")[0]), Resolution::Pending);
        assert_eq!(
            resolver.feed(&layers, keys("C-T")[0]),
            Resolution::Menu(other)
        );
        assert!(resolver.pending().is_empty());
        // A higher layer's `false` hides it.
        let mut user = Keymap::new();
        user.unbind(&keys("C-c t")).unwrap();
        let layers = Layers {
            user: Some(&user),
            ..Layers::global(&keymap)
        };
        resolver.feed(&layers, keys("C-c")[0]);
        assert!(matches!(
            resolver.feed(&layers, keys("t")[0]),
            Resolution::Unbound(_)
        ));
    }

    // --- Keymaps ---

    #[test]
    fn looks_up_single_keys_and_sequences() {
        let registry = registry(NAMES);
        let map = global(&registry);
        assert_eq!(
            map.lookup(&keys("C-f")),
            Some(Binding::Command(id(&registry, "forward-char")))
        );
        assert_eq!(
            map.lookup(&keys("C-x C-c")),
            Some(Binding::Command(id(&registry, "quit")))
        );
        assert!(matches!(map.lookup(&keys("C-x")), Some(Binding::Prefix(_))));
        assert!(matches!(
            map.lookup(&keys("C-x 4")),
            Some(Binding::Prefix(_))
        ));
        assert_eq!(map.lookup(&keys("C-x C-z")), None);
        assert_eq!(map.lookup(&keys("C-f C-f")), None, "too long");
        assert_eq!(map.lookup(&[]), None);
    }

    #[test]
    fn a_shifted_key_bound_to_nothing_runs_its_unshifted_command_as_shifted() {
        let registry = registry(NAMES);
        let mut map = global(&registry);
        map.bind(&keys("S-<left>"), id(&registry, "other")).unwrap();
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        let fed = feed_all(
            &mut resolver,
            &layers,
            &registry,
            "S-<right> C-F S-<left> C-x C-C",
        );
        assert_eq!(
            fed,
            [
                "shifted forward-char",
                "shifted forward-char",
                "other",
                "pending",
                "shifted quit",
            ]
        );
        // A prefix too, as the one bound, and the next key reads after it.
        let fed = feed_all(&mut resolver, &layers, &registry, "C-X C-B C-B");
        assert_eq!(fed, ["pending", "unbound C-x C-B", "shifted backward-char"]);
        assert!(resolver.pending().is_empty());
    }

    #[test]
    fn c_i_bound_to_nothing_runs_what_tab_runs_as_emacs_reads_it() {
        let registry = registry(&["indent", "rigid", "complete", "own", "self-insert-command"]);
        let table = [
            ("TAB", "indent"),
            ("C-x TAB", "rigid"),
            ("M-TAB", "complete"),
        ];
        let mut map = Keymap::from_table(&registry, &table).unwrap();
        map.set_text_command(registry.lookup("self-insert-command").unwrap());
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        let fed = feed_all(&mut resolver, &layers, &registry, "C-i C-x C-i C-M-i C-s-i");
        assert_eq!(
            fed,
            ["indent", "pending", "rigid", "complete", "unbound C-s-i"]
        );
        assert!(resolver.pending().is_empty());
        // `i` with no Control, and `C-I`, are no tab.
        let fed = feed_all(&mut resolver, &layers, &registry, "i M-i C-I");
        assert_eq!(fed, ["self-insert-command", "unbound M-i", "unbound C-I"]);
        // A layer that binds `C-i` itself wins, and one that leaves it undefined still
        // reads the tab, as an undefined key is read without Shift (ADR 0110).
        let mut own = Keymap::new();
        own.bind(&keys("C-i"), registry.lookup("own").unwrap())
            .unwrap();
        let layers = Layers {
            user: Some(&own),
            ..Layers::global(&map)
        };
        assert_eq!(feed_all(&mut resolver, &layers, &registry, "C-i"), ["own"]);
        let mut undefined = Keymap::new();
        undefined.unbind(&keys("C-i")).unwrap();
        let layers = Layers {
            user: Some(&undefined),
            ..Layers::global(&map)
        };
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-i"),
            ["indent"]
        );
        // With no `TAB` either, the report names the key pressed.
        let empty = Keymap::new();
        let layers = Layers::global(&empty);
        let fed = feed_all(&mut resolver, &layers, &registry, "C-i");
        assert_eq!(fed, ["unbound C-i"]);
    }

    #[test]
    fn refuses_conflicting_bindings() {
        let registry = registry(NAMES);
        let mut map = global(&registry);
        let other = id(&registry, "other");
        let before = map.clone();
        assert_eq!(map.bind(&[], other), Err(BindError::Empty));
        assert_eq!(map.bind(&keys("C-f"), other), Err(BindError::AlreadyBound));
        assert_eq!(map.bind(&keys("C-x"), other), Err(BindError::IsPrefix));
        assert_eq!(map.bind(&keys("C-x 4"), other), Err(BindError::IsPrefix));
        assert_eq!(
            map.bind(&keys("C-f a"), other),
            Err(BindError::NonPrefix { len: 1 })
        );
        assert_eq!(
            map.bind(&keys("C-x C-c a b"), other),
            Err(BindError::NonPrefix { len: 2 })
        );
        assert_eq!(map, before, "a refused binding changes nothing");
        assert_eq!(map.bind(&keys("C-x 4 b"), other), Ok(()));
    }

    #[test]
    fn tables_report_bad_rows() {
        let registry = registry(NAMES);
        let err = Keymap::from_table(&registry, &[("C-x C-q", "no-such-command")]).unwrap_err();
        assert_eq!(err.reason, TableErrorReason::UnknownCommand);
        assert_eq!(
            err.to_string(),
            "cannot bind \"C-x C-q\" to \"no-such-command\": no such command"
        );
        let err = Keymap::from_table(&registry, &[("C-foo", "other")]).unwrap_err();
        assert!(matches!(err.reason, TableErrorReason::Notation(_)), "{err}");
        let err = Keymap::from_table(&registry, &[("C-f", "other"), ("C-f", "quit")]).unwrap_err();
        assert_eq!(err.reason, TableErrorReason::Bind(BindError::AlreadyBound));
        let err = Keymap::from_table(&registry, &[("", "other")]).unwrap_err();
        assert_eq!(err.reason, TableErrorReason::Bind(BindError::Empty));
    }

    // --- Resolver ---

    #[test]
    fn single_keys_resolve_at_once() {
        let registry = registry(NAMES);
        let map = global(&registry);
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-f <right> C-b"),
            ["forward-char", "forward-char", "backward-char"]
        );
        assert!(resolver.pending().is_empty());
    }

    #[test]
    fn a_prefix_waits_for_the_next_key() {
        let registry = registry(NAMES);
        let map = global(&registry);
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x"),
            ["pending"]
        );
        assert_eq!(resolver.pending(), keys("C-x"));
        assert_eq!(feed_all(&mut resolver, &layers, &registry, "C-c"), ["quit"]);
        assert!(resolver.pending().is_empty());
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x 4 f"),
            ["pending", "pending", "find-file"]
        );
    }

    #[test]
    fn an_unbound_sequence_is_reported_and_clears_the_prefix() {
        let registry = registry(NAMES);
        let map = global(&registry);
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x C-z C-f"),
            ["pending", "unbound C-x C-z", "forward-char"]
        );
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "a"),
            ["unbound a"]
        );
        assert!(
            resolver.pending().is_empty(),
            "nothing pending after a report"
        );
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x 4 z C-x C-c"),
            ["pending", "pending", "unbound C-x 4 z", "pending", "quit"]
        );
    }

    #[test]
    fn keys_reuse_one_buffer_once_warm() {
        let registry = registry(NAMES);
        let map = global(&registry);
        // With the user's layer too, undefined keys and a hiding prefix among them (ADR 0108).
        let mut user = Keymap::from_table(&registry, &[("C-c o", "other")]).unwrap();
        user.unbind(&keys("C-b")).unwrap();
        user.unbind(&keys("C-x 4")).unwrap();
        user.bind(&keys("C-x 4 o"), id(&registry, "other")).unwrap();
        for layers in [Layers::global(&map), with_user(&user, &map)] {
            let mut resolver = KeyResolver::new();
            // Warm up with the longest sequence in the keymap.
            feed_all(&mut resolver, &layers, &registry, "C-x 4 f");
            let buffer = (resolver.keys.as_ptr(), resolver.keys.capacity());
            for _ in 0..1000 {
                feed_all(
                    &mut resolver,
                    &layers,
                    &registry,
                    "C-f C-b <right> C-x C-g C-x C-z a C-g C-x 4 z C-x C-c C-c o S-<right>",
                );
            }
            assert_eq!((resolver.keys.as_ptr(), resolver.keys.capacity()), buffer);
        }
    }

    #[test]
    fn cancel_clears_a_pending_prefix() {
        let registry = registry(NAMES);
        let map = global(&registry);
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x C-g C-f"),
            ["pending", "cancelled", "forward-char"]
        );
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x 4 C-g"),
            ["pending", "pending", "cancelled"]
        );
        // With nothing pending, C-g is an ordinary key.
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-g"),
            ["keyboard-quit"]
        );
    }

    #[test]
    fn cancel_wins_over_a_binding_under_the_prefix() {
        let registry = registry(NAMES);
        let map = Keymap::from_table(&registry, &[("C-x C-g", "other")]).unwrap();
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x C-g"),
            ["pending", "cancelled"]
        );
        // Unbound with nothing pending: reported like any other key.
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-g"),
            ["unbound C-g"]
        );
    }

    #[test]
    fn reset_drops_the_prefix() {
        let registry = registry(NAMES);
        let map = global(&registry);
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        feed_all(&mut resolver, &layers, &registry, "C-x");
        resolver.reset();
        assert!(resolver.pending().is_empty());
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-c"),
            ["unbound C-c"]
        );
    }

    #[test]
    fn higher_layers_win() {
        let registry = registry(NAMES);
        let global = global(&registry);
        // The major mode rebinds C-f, makes C-x C-c a prefix, and adds a
        // binding under the global C-x prefix.
        let major = Keymap::from_table(
            &registry,
            &[("C-f", "other"), ("C-x C-c a", "other"), ("C-x m", "other")],
        )
        .unwrap();
        // A minor mode turns the global prefix C-x into a command.
        let minor = Keymap::from_table(&registry, &[("C-x", "keyboard-quit")]).unwrap();
        let at_point = Keymap::from_table(&registry, &[("C-b", "find-file")]).unwrap();

        let layers = Layers {
            at_point: None,
            minor: &[],
            major: Some(&major),
            user: None,
            window: None,
            global: &global,
        };
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(
                &mut resolver,
                &layers,
                &registry,
                "C-f C-b C-x m C-x C-f C-x C-c a"
            ),
            [
                "other",
                "backward-char",
                "pending",
                "other",
                "pending",
                "find-file",
                "pending",
                "pending",
                "other"
            ]
        );

        let minors = [&minor];
        let layers = Layers {
            at_point: Some(&at_point),
            minor: &minors,
            ..layers
        };
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-b C-x C-f"),
            ["find-file", "keyboard-quit", "other"]
        );
        assert_eq!(layers.iter().count(), 4);
    }

    // --- The user's layer (ADR 0108) ---

    /// The global keymap with `user` above it.
    fn with_user<'a>(user: &'a Keymap, global: &'a Keymap) -> Layers<'a> {
        Layers {
            user: Some(user),
            ..Layers::global(global)
        }
    }

    #[test]
    fn the_users_layer_sits_below_the_modes_and_above_the_global_keymap() {
        let registry = registry(NAMES);
        let global = global(&registry);
        let major = Keymap::from_table(&registry, &[("C-f", "other")]).unwrap();
        let user = Keymap::from_table(
            &registry,
            &[("C-f", "backward-char"), ("C-b", "forward-char")],
        )
        .unwrap();
        let layers = Layers {
            major: Some(&major),
            ..with_user(&user, &global)
        };
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-f C-b <right>"),
            ["other", "forward-char", "forward-char"]
        );
        assert_eq!(layers.iter().count(), 3);
    }

    #[test]
    fn a_binding_under_a_default_prefix_leaves_the_prefix_s_other_keys() {
        let registry = registry(NAMES);
        let global = global(&registry);
        let user = Keymap::from_table(&registry, &[("C-x k", "other")]).unwrap();
        let layers = with_user(&user, &global);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x k C-x C-f C-x z"),
            [
                "pending",
                "other",
                "pending",
                "find-file",
                "pending",
                "unbound C-x z"
            ]
        );
    }

    #[test]
    fn an_undefined_key_hides_the_default_and_is_reported() {
        let registry = registry(NAMES);
        let global = global(&registry);
        let mut user = Keymap::new();
        user.unbind(&keys("C-f")).unwrap();
        user.unbind(&keys("C-x 4")).unwrap();
        assert!(!user.is_empty());
        assert_eq!(user.len(), 2);
        let layers = with_user(&user, &global);
        assert_eq!(layers.lookup(&keys("C-f")), Some(Binding::Undefined));
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(
                &mut resolver,
                &layers,
                &registry,
                "C-f <right> C-x 4 C-x C-c"
            ),
            [
                "unbound C-f",
                "forward-char",
                "pending",
                "unbound C-x 4",
                "pending",
                "quit"
            ]
        );
        // Below an undefined prefix, every sequence is hidden, as `where-is` asks.
        assert_eq!(layers.lookup(&keys("C-x 4 f")), Some(Binding::Undefined));
        let mut found = 0;
        user.bindings(|_, _| found += 1);
        assert_eq!(found, 0);
    }

    #[test]
    fn an_undefined_key_is_taken_without_shift_as_emacs_takes_nil() {
        let registry = registry(NAMES);
        let global = global(&registry);
        let mut user = Keymap::new();
        user.unbind(&keys("C-F")).unwrap();
        user.unbind(&keys("C-b")).unwrap();
        // A prefix made fresh: a shifted key under it reads as its unshifted one.
        user.unbind(&keys("C-x")).unwrap();
        user.bind(&keys("C-x C-k"), id(&registry, "other")).unwrap();
        let layers = with_user(&user, &global);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(
                &mut resolver,
                &layers,
                &registry,
                "C-F C-B S-<right> C-x C-K C-x C-F"
            ),
            [
                "shifted forward-char",
                "unbound C-B",
                "shifted forward-char",
                "pending",
                "shifted other",
                "pending",
                "unbound C-x C-F"
            ]
        );
    }

    #[test]
    fn an_undefined_key_that_types_stops_a_lower_text_command() {
        let registry = registry(NAMES);
        let mut global = global(&registry);
        global.set_text_command(id(&registry, "other"));
        let mut user = Keymap::new();
        user.unbind(&keys("a")).unwrap();
        let layers = with_user(&user, &global);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "a b"),
            ["unbound a", "other"]
        );
    }

    #[test]
    fn an_undefined_prefix_bound_under_hides_the_default_s_other_keys() {
        let registry = registry(NAMES);
        let global = global(&registry);
        // As Emacs makes a fresh prefix map, in either order, and over a default command.
        for unbind_first in [true, false] {
            let mut user = Keymap::new();
            let bind = |user: &mut Keymap| {
                user.bind(&keys("C-x k"), id(&registry, "other")).unwrap();
            };
            if !unbind_first {
                bind(&mut user);
            }
            user.unbind(&keys("C-x")).unwrap();
            user.unbind(&keys("C-f")).unwrap();
            if unbind_first {
                bind(&mut user);
            }
            user.bind(&keys("C-f x"), id(&registry, "other")).unwrap();
            let layers = with_user(&user, &global);
            let mut resolver = KeyResolver::new();
            assert_eq!(
                feed_all(
                    &mut resolver,
                    &layers,
                    &registry,
                    "C-x k C-x C-f C-f x C-f y"
                ),
                [
                    "pending",
                    "other",
                    "pending",
                    "unbound C-x C-f",
                    "pending",
                    "other",
                    "pending",
                    "unbound C-f y"
                ],
                "unbind first: {unbind_first}"
            );
        }
    }

    #[test]
    fn a_prefix_unbound_hides_the_defaults_at_every_level_under_it() {
        let registry = registry(NAMES);
        let global = global(&registry);
        for unbind_first in [true, false] {
            let mut user = Keymap::new();
            let other = id(&registry, "other");
            if unbind_first {
                user.unbind(&keys("C-x")).unwrap();
            }
            user.bind(&keys("C-x 4 o"), other).unwrap();
            user.bind(&keys("C-x 4 5 o"), other).unwrap();
            if !unbind_first {
                user.unbind(&keys("C-x")).unwrap();
            }
            let layers = with_user(&user, &global);
            for (probe, found) in [
                ("C-x 4 o", Some(Binding::Command(other))),
                ("C-x 4 5 o", Some(Binding::Command(other))),
                ("C-x 4 f", Some(Binding::Undefined)),
                ("C-x 4 5 f", Some(Binding::Undefined)),
                ("C-x C-c", Some(Binding::Undefined)),
            ] {
                assert_eq!(
                    layers.lookup(&keys(probe)),
                    found,
                    "{probe}, unbind first: {unbind_first}"
                );
            }
            let mut resolver = KeyResolver::new();
            assert_eq!(
                feed_all(&mut resolver, &layers, &registry, "C-x 4 f"),
                ["pending", "pending", "unbound C-x 4 f"]
            );
        }
        // Without the unbinding, the prefixes made are the defaults' too.
        let user = Keymap::from_table(&registry, &[("C-x 4 o", "other")]).unwrap();
        let layers = with_user(&user, &global);
        assert_eq!(
            layers.lookup(&keys("C-x 4 f")),
            Some(Binding::Command(id(&registry, "find-file")))
        );
    }

    #[test]
    fn unbind_refuses_what_bind_would_and_changes_nothing_then() {
        let registry = registry(NAMES);
        let mut map = global(&registry);
        let before = map.clone();
        assert_eq!(map.unbind(&[]), Err(BindError::Empty));
        assert_eq!(map.unbind(&keys("C-f")), Err(BindError::AlreadyBound));
        assert_eq!(
            map.unbind(&keys("C-f x y")),
            Err(BindError::NonPrefix { len: 1 })
        );
        assert_eq!(map, before);
        map.unbind(&keys("C-z")).unwrap();
        let once = map.clone();
        map.unbind(&keys("C-z")).unwrap();
        assert_eq!(map, once);
        assert_eq!(
            map.bind(&keys("C-z"), id(&registry, "other")),
            Err(BindError::AlreadyBound)
        );
        assert_eq!(map, once);
    }

    #[test]
    fn a_text_command_runs_for_keys_that_type_and_are_not_bound() {
        let registry = registry(NAMES);
        let mut map = global(&registry);
        map.bind(&keys("q"), id(&registry, "quit")).unwrap();
        map.set_text_command(id(&registry, "other"));
        assert_eq!(map.text_command(), Some(id(&registry, "other")));
        let layers = Layers::global(&map);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "a A SPC あ ! q"),
            ["other", "other", "other", "other", "other", "quit"]
        );
        // Only a character without Control, Meta or Super types.
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-a M-a s-a RET <f1>"),
            [
                "unbound C-a",
                "unbound M-a",
                "unbound s-a",
                "unbound RET",
                "unbound <f1>"
            ]
        );
        // Under a prefix a character is a key like any other.
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "C-x a"),
            ["pending", "unbound C-x a"]
        );
    }

    #[test]
    fn a_keymap_with_only_a_text_command_is_not_empty() {
        let registry = registry(NAMES);
        let mut map = Keymap::new();
        assert!(map.is_empty());
        map.set_text_command(id(&registry, "other"));
        assert!(!map.is_empty());
        assert_eq!(map.len(), 0, "no key is bound at this level");
    }

    #[test]
    fn a_keymap_without_a_text_command_types_nothing() {
        let registry = registry(NAMES);
        let menu = global(&registry);
        assert_eq!(menu.text_command(), None);
        let layers = Layers::global(&menu);
        assert_eq!(layers.text_command(), None);
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "a"),
            ["unbound a"]
        );
    }

    #[test]
    fn the_highest_text_command_wins() {
        let registry = registry(NAMES);
        let mut global = global(&registry);
        global.set_text_command(id(&registry, "other"));
        let mut major = Keymap::new();
        major.set_text_command(id(&registry, "find-file"));
        let plain = Keymap::new();
        let minors = [&plain];
        let layers = Layers {
            at_point: None,
            minor: &minors,
            major: Some(&major),
            user: None,
            window: None,
            global: &global,
        };
        assert_eq!(layers.text_command(), Some(id(&registry, "find-file")));
        let mut resolver = KeyResolver::new();
        assert_eq!(
            feed_all(&mut resolver, &layers, &registry, "a C-f"),
            ["find-file", "forward-char"]
        );
    }

    #[test]
    fn cancel_is_c_g() {
        assert_eq!(CANCEL, "C-g".parse().unwrap());
    }

    #[test]
    fn c_g_with_shift_or_not_is_the_cancel_key_and_nothing_else_is() {
        for key in ["C-g", "C-G", "C-S-g"] {
            assert!(is_cancel(key.parse().unwrap()), "{key}");
        }
        for key in ["g", "G", "M-g", "C-M-g", "s-g", "C-h"] {
            assert!(!is_cancel(key.parse().unwrap()), "{key}");
        }
    }

    #[test]
    fn displays_keys_in_notation() {
        assert_eq!(display_keys(&keys("C-x  C-c")).to_string(), "C-x C-c");
        assert_eq!(display_keys(&[]).to_string(), "");
    }

    // --- Property-based tests (proptest) ---

    /// A small alphabet, so that random sequences collide and nest often.
    /// `C-g` is in it to exercise cancelling, and the last two are shifted forms of
    /// others, to exercise shift translation.
    const ALPHABET: [&str; 7] = ["a", "C-x", "C-c", "<right>", "C-g", "S-<right>", "C-X"];

    fn key() -> impl Strategy<Value = KeyPress> {
        prop::sample::select(ALPHABET.to_vec()).prop_map(|s| s.parse().unwrap())
    }

    fn table() -> impl Strategy<Value = Vec<Vec<KeyPress>>> {
        prop::collection::vec(prop::collection::vec(key(), 0..4), 0..12)
    }

    /// A reference model: a keymap as a flat map from sequences to ids.
    type Model = HashMap<Vec<KeyPress>, CommandId>;

    /// What the model says about `keys` in one keymap.
    fn model_lookup(model: &Model, keys: &[KeyPress]) -> Option<Result<CommandId, ()>> {
        if let Some(id) = model.get(keys) {
            return Some(Ok(*id));
        }
        model
            .keys()
            .any(|bound| bound.len() > keys.len() && bound.starts_with(keys))
            .then_some(Err(()))
    }

    /// Builds a keymap and its model from `table`, binding row `i` to
    /// command `i`. The model accepts a row exactly when it neither extends
    /// nor is extended by (or equals) a bound sequence.
    fn build(
        registry: &Registry,
        table: &[Vec<KeyPress>],
    ) -> Result<(Keymap, Model), TestCaseError> {
        let ids: Vec<CommandId> = registry.iter().map(|(id, _)| id).collect();
        let mut keymap = Keymap::new();
        let mut model = Model::new();
        for (i, keys) in table.iter().enumerate() {
            let id = ids[i % ids.len()];
            let conflicts = keys.is_empty()
                || model
                    .keys()
                    .any(|bound| bound.starts_with(keys) || keys.starts_with(bound));
            let bound = keymap.bind(keys, id);
            prop_assert_eq!(bound.is_ok(), !conflicts, "binding {:?}: {:?}", keys, bound);
            if !conflicts {
                model.insert(keys.clone(), id);
            }
        }
        Ok((keymap, model))
    }

    /// The model resolver: the same contract as [`KeyResolver::feed`] over
    /// models, owned for comparison.
    #[derive(Debug, PartialEq, Eq)]
    enum Expected {
        Command(CommandId),
        Shifted(CommandId),
        Pending,
        Unbound(Vec<KeyPress>),
        Cancelled,
    }

    fn model_feed(models: &[Model], pending: &mut Vec<KeyPress>, key: KeyPress) -> Expected {
        if key == CANCEL && !pending.is_empty() {
            pending.clear();
            return Expected::Cancelled;
        }
        pending.push(key);
        match models.iter().find_map(|m| model_lookup(m, pending)) {
            Some(Ok(id)) => {
                pending.clear();
                Expected::Command(id)
            }
            Some(Err(())) => Expected::Pending,
            None => {
                let mut unshifted = pending.clone();
                if let Some(last) = unshifted.last_mut().and_then(|key| key.unshifted()) {
                    *unshifted.last_mut().unwrap() = last;
                    match models.iter().find_map(|m| model_lookup(m, &unshifted)) {
                        Some(Ok(id)) => {
                            pending.clear();
                            return Expected::Shifted(id);
                        }
                        Some(Err(())) => {
                            *pending = unshifted;
                            return Expected::Pending;
                        }
                        None => {}
                    }
                }
                Expected::Unbound(std::mem::take(pending))
            }
        }
    }

    fn observed(resolution: Resolution<'_>) -> Expected {
        match resolution {
            Resolution::Command(id) => Expected::Command(id),
            Resolution::Shifted(id) => Expected::Shifted(id),
            Resolution::Pending => Expected::Pending,
            Resolution::Menu(_) => unreachable!("the model binds no menu"),
            Resolution::Unbound(keys) => Expected::Unbound(keys.to_vec()),
            Resolution::Cancelled => Expected::Cancelled,
        }
    }

    proptest! {
        /// Keymaps accept exactly the bindings that do not conflict, and
        /// look sequences up as the flat model does.
        #[test]
        fn prop_keymap_matches_model(table in table(), probes in prop::collection::vec(prop::collection::vec(key(), 1..5), 0..20)) {
            let registry = registry(NAMES);
            let (keymap, model) = build(&registry, &table)?;
            for probe in &probes {
                let actual = keymap.lookup(probe).map(|b| match b {
                    Binding::Command(id) => Ok(id),
                    Binding::Prefix(_) | Binding::Menu(_) | Binding::Undefined => Err(()),
                });
                prop_assert_eq!(actual, model_lookup(&model, probe), "probe {:?}", probe);
            }
        }

        /// The resolver over up to three layers agrees with the model on
        /// every key: commands, prefixes, unbound sequences, cancelling and
        /// layer precedence.
        #[test]
        fn prop_resolver_matches_model(
            tables in prop::collection::vec(table(), 1..4),
            input in prop::collection::vec(key(), 0..40),
        ) {
            let registry = registry(NAMES);
            let mut keymaps = Vec::new();
            let mut models = Vec::new();
            for table in &tables {
                let (keymap, model) = build(&registry, table)?;
                keymaps.push(keymap);
                models.push(model);
            }
            let (global, higher) = keymaps.split_last().unwrap();
            let minor: Vec<&Keymap> = higher.iter().collect();
            let layers = Layers { at_point: None, minor: &minor, major: None, user: None, window: None, global };

            let longest = models.iter().flat_map(|m| m.keys()).map(Vec::len).max().unwrap_or(0);
            let mut resolver = KeyResolver::new();
            let mut pending = Vec::new();
            for key in input {
                let expected = model_feed(&models, &mut pending, key);
                prop_assert_eq!(observed(resolver.feed(&layers, key)), expected);
                prop_assert_eq!(resolver.pending(), &pending[..]);
                // The prefix never outgrows the deepest binding.
                prop_assert!(resolver.pending().len() < longest.max(1));
            }
        }

        /// Whatever prefix is pending, C-g cancels it and leaves nothing
        /// pending.
        #[test]
        fn prop_cancel_always_clears(table in table(), input in prop::collection::vec(key(), 0..10)) {
            let registry = registry(NAMES);
            let (keymap, _) = build(&registry, &table)?;
            let layers = Layers::global(&keymap);
            let mut resolver = KeyResolver::new();
            for key in input {
                let _ = resolver.feed(&layers, key);
            }
            if !resolver.pending().is_empty() {
                prop_assert_eq!(resolver.feed(&layers, CANCEL), Resolution::Cancelled);
                prop_assert!(resolver.pending().is_empty());
            }
        }
    }
}
