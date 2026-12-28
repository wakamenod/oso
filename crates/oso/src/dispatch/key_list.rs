//! The key list after a prefix key (ADR 0117, step 6): every key that may follow the keys
//! typed, as the dispatcher would resolve it now, in plain words and groups, and its page. It
//! shows when the host's delay passes with no next key, or at once on `C-h`, which then turns
//! its pages; a further prefix replaces it at once, and any other key goes on as usual and
//! closes it. Nothing in it is chosen.
//!
//! Must not depend on: `app` or winit; the host keeps the time and draws it.

use std::sync::Arc;

use oso_core::command::{CommandId, Effects};
use oso_core::editor::Editor;
use oso_core::key::{Key, KeyPress, Modifiers};
use oso_core::keymap::{Binding, display_keys};

use super::Dispatcher;
use super::shown::prefix_text;
use crate::bindings::key_names::{self, Named};

/// `C-h`, which shows the list at once after a prefix, and its next page while it shows.
const HELP: KeyPress = KeyPress {
    modifiers: Modifiers::CONTROL,
    key: Key::Char('h'),
};

/// The key list's state in the dispatcher: what the configuration gives it, and what shows.
#[derive(Debug, Default)]
pub(super) struct KeyList {
    /// `[key-list] enabled = false` turns it off.
    off: bool,
    /// `[key-list.labels]`: keys, and the words that stand for what they do.
    labels: Vec<(Vec<KeyPress>, String)>,
    /// The list shown, if one is.
    shown: Option<Arc<KeyListShown>>,
}

/// A key list that shows: the prefix, its title, its entries, and its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListShown {
    prefix: Vec<KeyPress>,
    /// The keys typed, after the prefix argument if one is given: `C-u C-x`.
    keys: String,
    /// What the prefix is for, in words; empty for one with no name.
    title: String,
    entries: Vec<KeyListEntry>,
    page: usize,
}

/// What may follow the prefix: a command, a further prefix or a menu, and its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListEntry {
    /// The keys that do it, as Emacs writes them: `C-f`, `4`.
    pub keys: Vec<String>,
    /// What it does, in plain words, or the command's name where it has none.
    pub name: String,
    /// Whether it is itself a prefix or opens a menu.
    pub more: bool,
    /// Its group's title, the same for all of a group, which are side by side.
    pub group: &'static str,
}

impl KeyListShown {
    /// The list of `keys` titled `title`, of `entries`, on `page`, for the draw's tests.
    #[cfg(test)]
    pub(crate) fn of_entries(
        (keys, title): (&str, &str),
        entries: Vec<KeyListEntry>,
        page: usize,
    ) -> Self {
        Self {
            prefix: Vec::new(),
            keys: keys.to_owned(),
            title: title.to_owned(),
            entries,
            page,
        }
    }

    /// The keys typed so far.
    pub fn keys(&self) -> &str {
        &self.keys
    }

    /// What the prefix is for; empty for one with no name.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Its entries, group by group: those with a name in their group's order, then the rest by
    /// key, plain keys first, then `C-`, then `M-`.
    pub fn entries(&self) -> &[KeyListEntry] {
        &self.entries
    }

    /// Its page, of `pages`: past the last comes the first.
    pub fn page(&self, pages: usize) -> usize {
        self.page % pages.max(1)
    }
}

/// Where a key sorts in the list: plain keys, then `C-`, then `M-`, then the rest.
fn class(key: KeyPress) -> u8 {
    let mods = key.modifiers.without(Modifiers::SHIFT);
    if mods == Modifiers::NONE {
        0
    } else if mods == Modifiers::CONTROL {
        1
    } else if mods.contains(Modifiers::META) && !mods.contains(Modifiers::SUPER) {
        2
    } else {
        3
    }
}

impl Dispatcher {
    /// Takes `[key-list]`'s switch and labels.
    pub fn set_key_list(&mut self, enabled: bool, labels: Vec<(Vec<KeyPress>, String)>) {
        self.key_list.off = !enabled;
        self.key_list.labels = labels;
        self.key_list.shown = None;
    }

    /// The key list shown, if one is, for the host to draw.
    pub fn key_list(&self) -> Option<Arc<KeyListShown>> {
        self.key_list.shown.clone()
    }

    /// Whether a prefix key waits for its list: the host shows it once its delay passes.
    pub fn key_list_waits(&self, editor: &Editor) -> bool {
        self.key_list.shown.is_none() && self.key_list_may_show(editor)
    }

    /// Shows the list of the prefix that waits, as its delay has passed. Returns whether it
    /// showed.
    pub fn show_key_list(&mut self, editor: &Editor) -> bool {
        if !self.key_list_waits(editor) {
            return false;
        }
        self.key_list_of_pending(editor);
        true
    }

    /// What the pending prefix is for, in the words of its list's title, for the host to show
    /// after the keys in progress (ADR 0301); empty for one with no words, or where no list may
    /// show. `[key-list] enabled = false` turns off the list, not these.
    pub fn prefix_words(&self, editor: &Editor) -> &str {
        if !self.prefix_may_be_told(editor) {
            return "";
        }
        let prefix = self.resolver.pending();
        self.key_list
            .title(prefix, &display_keys(prefix).to_string())
    }

    /// Whether a list may show now.
    fn key_list_may_show(&self, editor: &Editor) -> bool {
        !self.key_list.off && self.prefix_may_be_told(editor)
    }

    /// Whether what a prefix key leads to may show now: one is pending, and no menu, prompt,
    /// replay, `describe-key` or secret's withheld keys are about (ADR 0117, ADR 0315).
    fn prefix_may_be_told(&self, editor: &Editor) -> bool {
        !self.resolver.pending().is_empty()
            && !self.menu_open()
            && !self.describing()
            && editor.prompt().is_none()
            && !editor.macro_replaying()
            && !editor.keys_withheld()
    }

    /// After an input: the list goes with its prefix, and a further prefix's replaces it.
    pub(super) fn follow_key_list(&mut self, editor: &Editor) {
        let Some(shown) = &self.key_list.shown else {
            return;
        };
        if !self.key_list_may_show(editor) {
            self.key_list.shown = None;
        } else if shown.prefix != self.resolver.pending() {
            self.key_list_of_pending(editor);
        }
    }

    /// Takes `key` if the key list does: `C-h` after a prefix that does not bind it, which shows
    /// the list, or its next page while it shows. Any other key goes on as usual. It is no part
    /// of a recording, as a replay shows no list.
    pub(super) fn key_list_takes(&mut self, editor: &mut Editor, key: KeyPress) -> Option<Effects> {
        if key != HELP || self.resolver.pending().is_empty() || self.prefix_binds_help(editor) {
            return None;
        }
        if let Some(shown) = &mut self.key_list.shown {
            let shown = Arc::make_mut(shown);
            shown.page = shown.page.wrapping_add(1);
        } else if self.key_list_may_show(editor) {
            self.key_list_of_pending(editor);
        } else {
            return None;
        }
        self.macro_unkey();
        Some(Effects {
            redraw: true,
            ..Effects::default()
        })
    }

    /// Whether the keymaps bind `C-h` after the pending prefix, which then wins (ADR 0117, Q31).
    fn prefix_binds_help(&self, editor: &Editor) -> bool {
        let reading = self.keymaps.reading(editor);
        let layers = self.keymaps.active(&reading, self.prefix, editor);
        let mut keys = self.resolver.pending().to_vec();
        keys.push(HELP);
        layers
            .lookup(&keys)
            .is_some_and(|binding| binding != Binding::Undefined)
    }

    /// Shows the list of the pending prefix, on its first page.
    fn key_list_of_pending(&mut self, editor: &Editor) {
        let prefix = self.resolver.pending().to_vec();
        let mut keys = String::new();
        prefix_text(self.prefix, &mut keys);
        if !keys.is_empty() {
            keys.push(' ');
        }
        let typed = display_keys(&prefix).to_string();
        keys.push_str(&typed);
        let title = self.key_list.title(&prefix, &typed).to_owned();
        let entries = self.key_list_entries(editor, &prefix);
        self.key_list.shown = Some(Arc::new(KeyListShown {
            prefix,
            keys,
            title,
            entries,
            page: 0,
        }));
    }

    /// What may follow `prefix`, each key once, with the binding that wins through the keymaps
    /// active now: a key left undefined, and a hidden command's or menu's, are not listed
    /// (ADR 0117, Q29). The keys of one command share an entry.
    fn key_list_entries(&self, editor: &Editor, prefix: &[KeyPress]) -> Vec<KeyListEntry> {
        let reading = self.keymaps.reading(editor);
        let layers = self.keymaps.active(&reading, self.prefix, editor);
        let mut candidates: Vec<(KeyPress, String)> = Vec::new();
        let mut candidate = |key: KeyPress| {
            if !candidates.iter().any(|(listed, _)| *listed == key) {
                candidates.push((key, display_keys(&[key]).to_string()));
            }
        };
        for keymap in layers.iter() {
            if let Some(Binding::Prefix(sub)) = keymap.lookup(prefix) {
                sub.bindings(|keys, _| candidate(keys[0]));
                sub.menu_bindings(|keys, _| candidate(keys[0]));
            }
        }
        candidates.sort_by(|(a, x), (b, y)| (class(*a), x).cmp(&(class(*b), y)));
        let mut found: Vec<Found> = Vec::new();
        let mut keys = prefix.to_vec();
        for (key, shown) in candidates {
            keys.push(key);
            let says = (layers.lookup(&keys)).and_then(|binding| self.says(editor, &keys, binding));
            keys.pop();
            let Some(says) = says else { continue };
            let same = (found.iter_mut())
                .find(|of| of.command.is_some() && of.command == says.command)
                .filter(|of| of.entry.name == says.entry.name);
            match same {
                Some(of) => of.entry.keys.push(shown),
                None => {
                    found.push(says);
                    if let Some(of) = found.last_mut() {
                        of.entry.keys.push(shown);
                    }
                }
            }
        }
        // By place, and by key where the place is the same: the sort is stable.
        found.sort_by_key(|of| of.place);
        found.into_iter().map(|of| of.entry).collect()
    }

    /// What the list says of `binding`, the one of `keys`, with no keys yet: the words of
    /// `[key-list.labels]` first, then oso's own, then a command's or a menu's name.
    fn says(&self, editor: &Editor, keys: &[KeyPress], binding: Binding<'_>) -> Option<Found> {
        // In a float of text to read, only what does something there (ADR 0193).
        let reading = editor.buffer_float_reads();
        let runs = |id| !reading || self.runs_from_reading(editor, id);
        let label = self.key_list.label(keys).map(str::to_owned);
        let (command, named, name) = match binding {
            Binding::Command(id) if !self.hides(editor, id) && runs(id) => {
                let name = self.registry.get(id)?.name;
                (Some(id), key_names::command(name), name.to_owned())
            }
            Binding::Prefix(sub) => {
                let mut count = 0;
                sub.bindings(|_, id| count += usize::from(runs(id)));
                sub.menu_bindings(|_, _| count += usize::from(!reading));
                if reading && count == 0 {
                    return None;
                }
                let more = if count == 1 { "key" } else { "keys" };
                let named = key_names::prefix(&display_keys(keys).to_string());
                (None, named, format!("{count} more {more}"))
            }
            Binding::Menu(id) if !self.hides_menu(editor, id) && !reading => {
                let menu = self.menus_in_force().get(id)?;
                (None, key_names::menu(menu.name()), menu.title().to_owned())
            }
            _ => return None,
        };
        let place = named.map_or(key_names::UNNAMED, |Named { place, .. }| place);
        let name = label
            .or_else(|| named.map(|named| named.name.to_owned()))
            .unwrap_or(name);
        Some(Found {
            command,
            place,
            entry: KeyListEntry {
                keys: Vec::new(),
                name,
                more: command.is_none(),
                group: key_names::group(place.0),
            },
        })
    }
}

/// An entry as it is found: its command, if it is one, and its place in the list.
struct Found {
    command: Option<CommandId>,
    place: (usize, usize),
    entry: KeyListEntry,
}

impl KeyList {
    /// The words the person gives `keys`, if they do.
    fn label(&self, keys: &[KeyPress]) -> Option<&str> {
        (self.labels.iter())
            .find(|(of, _)| *of == keys)
            .map(|(_, label)| label.as_str())
    }

    /// What the prefix `keys`, `typed` in Emacs notation, is for: the person's words, or oso's
    /// own; empty for one with none.
    fn title(&self, keys: &[KeyPress], typed: &str) -> &str {
        (self.label(keys))
            .or_else(|| key_names::prefix_title(typed))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
