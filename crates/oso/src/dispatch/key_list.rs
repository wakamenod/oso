//! The key list after a prefix key (ADR 0117, step 6): every key that may follow the keys
//! typed, as the dispatcher would resolve it now, and its page. It shows when the host's delay
//! passes with no next key, or at once on `C-h`; a further prefix replaces it at once, and any
//! key that is not a paging key goes on as usual and closes it. While it shows, `C-h` asks on the
//! echo row: `n` the next page, `p` the previous, `u` takes back the prefix's last key, and
//! `C-g` quits, as any `C-g` does. Nothing in it is chosen.
//!
//! Must not depend on: `app` or winit; the host keeps the time and draws it.

use std::sync::Arc;

use oso_core::command::Effects;
use oso_core::editor::Editor;
use oso_core::key::{Key, KeyPress, Modifiers};
use oso_core::keymap::{Binding, Resolution, display_keys};

use super::Dispatcher;

/// `C-h`, which shows the list at once after a prefix, and pages it while it shows.
const HELP: KeyPress = KeyPress {
    modifiers: Modifiers::CONTROL,
    key: Key::Char('h'),
};

/// What the echo row says after the keys while `C-h` asks (ADR 0117, Q28).
pub(super) const ASKING: &str = " C-h: n next page, p previous page, u undo a key, C-g quit";

/// The key list's state in the dispatcher: what the configuration gives it, and what shows.
#[derive(Debug, Default)]
pub(super) struct KeyList {
    /// `[key-list] enabled = false` turns it off.
    off: bool,
    /// `[key-list.labels]`: a prefix's keys and its entry's words.
    labels: Vec<(Vec<KeyPress>, String)>,
    /// The list shown, if one is.
    shown: Option<Arc<KeyListShown>>,
    /// `C-h` asked which page, and the next key answers.
    asking: bool,
}

/// A key list that shows: the prefix's keys, its entries, and its page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListShown {
    prefix: Vec<KeyPress>,
    entries: Vec<KeyListEntry>,
    page: isize,
}

/// One key that may follow the prefix, and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyListEntry {
    /// The key, as Emacs writes it: `C-f`, `4`.
    pub key: String,
    /// The command's name, or `+` and a prefix's label or a menu's name.
    pub name: String,
    /// Whether the key is itself a prefix or opens a menu.
    pub more: bool,
}

impl KeyListShown {
    /// A list of `entries` on `page`, for the draw's tests.
    #[cfg(test)]
    pub(crate) fn of_entries(entries: Vec<KeyListEntry>, page: isize) -> Self {
        Self {
            prefix: Vec::new(),
            entries,
            page,
        }
    }

    /// Its entries, sorted: plain keys first, then `C-`, then `M-`, then the rest.
    pub fn entries(&self) -> &[KeyListEntry] {
        &self.entries
    }

    /// Its page, of `pages`: `n` and `p` go round.
    pub fn page(&self, pages: usize) -> usize {
        let pages = isize::try_from(pages.max(1)).unwrap_or(1);
        usize::try_from(self.page.rem_euclid(pages)).unwrap_or(0)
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

    /// Whether a list may show now: a prefix key is pending, and no menu, prompt, replay,
    /// `describe-key` or secret's withheld keys are about (ADR 0117, ADR 0315).
    fn key_list_may_show(&self, editor: &Editor) -> bool {
        !self.key_list.off
            && !self.resolver.pending().is_empty()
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
            self.key_list.asking = false;
        } else if shown.prefix != self.resolver.pending() {
            self.key_list_of_pending(editor);
        }
    }

    /// Whether `C-h` asks which page, for the echo row.
    pub(super) fn key_list_asks(&self) -> bool {
        self.key_list.asking && self.key_list.shown.is_some()
    }

    /// Takes `key` if the key list does: `C-h` after a prefix that does not bind it, and while
    /// `C-h` asks, `n`, `p` and `u`. Any other key goes on as usual. What it takes is no part
    /// of a recording: a replay shows no list, and `u` takes its key out too.
    pub(super) fn key_list_takes(&mut self, editor: &mut Editor, key: KeyPress) -> Option<Effects> {
        let taken = self.key_list_takes_key(editor, key)?;
        self.macro_unkey(taken);
        Some(Effects {
            redraw: true,
            ..Effects::default()
        })
    }

    /// What [`Self::key_list_takes`] does: how many recorded keys it takes back, if it takes
    /// `key`.
    fn key_list_takes_key(&mut self, editor: &Editor, key: KeyPress) -> Option<usize> {
        let asking = std::mem::take(&mut self.key_list.asking);
        if asking && self.key_list.shown.is_some() {
            let plain = key.modifiers == Modifiers::NONE;
            let step = match key.key {
                Key::Char('n') if plain => 1,
                Key::Char('p') if plain => -1,
                Key::Char('u') if plain => {
                    self.key_list_undo_key(editor);
                    return Some(2);
                }
                // `C-h` again asks again.
                _ if key == HELP => {
                    self.key_list.asking = true;
                    return Some(1);
                }
                _ => return None,
            };
            if let Some(shown) = &mut self.key_list.shown {
                Arc::make_mut(shown).page += step;
            }
            return Some(1);
        }
        if key != HELP || self.resolver.pending().is_empty() || self.prefix_binds_help(editor) {
            return None;
        }
        if self.key_list.shown.is_some() {
            self.key_list.asking = true;
            return Some(1);
        }
        if !self.key_list_may_show(editor) {
            return None;
        }
        self.key_list_of_pending(editor);
        Some(1)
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

    /// Takes back the pending prefix's last key: the list shows the shorter prefix's keys, or
    /// goes with the prefix's first key.
    fn key_list_undo_key(&mut self, editor: &Editor) {
        let mut keys = self.resolver.pending().to_vec();
        keys.pop();
        self.resolver.reset();
        let reading = self.keymaps.reading(editor);
        let layers = self.keymaps.active(&reading, self.prefix, editor);
        for key in keys {
            if !matches!(self.resolver.feed(&layers, key), Resolution::Pending) {
                self.resolver.reset();
                break;
            }
        }
        self.follow_key_list(editor);
    }

    /// Shows the list of the pending prefix, on its first page.
    fn key_list_of_pending(&mut self, editor: &Editor) {
        let prefix = self.resolver.pending().to_vec();
        let entries = self.key_list_entries(editor, &prefix);
        self.key_list.shown = Some(Arc::new(KeyListShown {
            prefix,
            entries,
            page: 0,
        }));
    }

    /// Every key that may follow `prefix`, each once, with the binding that wins through the
    /// keymaps active now: a key left undefined, and a hidden command's or menu's, are not
    /// listed (ADR 0117, Q29).
    fn key_list_entries(&self, editor: &Editor, prefix: &[KeyPress]) -> Vec<KeyListEntry> {
        let reading = self.keymaps.reading(editor);
        let layers = self.keymaps.active(&reading, self.prefix, editor);
        let mut candidates = Vec::new();
        for keymap in layers.iter() {
            if let Some(Binding::Prefix(sub)) = keymap.lookup(prefix) {
                sub.bindings(|keys, _| candidates.push(keys[0]));
                sub.menu_bindings(|keys, _| candidates.push(keys[0]));
            }
        }
        let mut entries: Vec<(KeyPress, KeyListEntry)> = Vec::new();
        let mut keys = prefix.to_vec();
        for key in candidates {
            if entries.iter().any(|(listed, _)| *listed == key) {
                continue;
            }
            keys.push(key);
            let entry = match layers.lookup(&keys) {
                Some(Binding::Command(id)) if !self.hides(editor, id) => {
                    (self.registry.get(id)).map(|command| (command.name.to_owned(), false))
                }
                Some(Binding::Prefix(_)) => {
                    let label = (self.key_list.labels.iter()).find(|(of, _)| *of == keys);
                    Some((
                        format!("+{}", label.map_or("prefix", |(_, label)| label)),
                        true,
                    ))
                }
                Some(Binding::Menu(id)) if !self.hides_menu(editor, id) => {
                    (self.menus_in_force().get(id)).map(|menu| (format!("+{}", menu.name()), true))
                }
                _ => None,
            };
            keys.pop();
            if let Some((name, more)) = entry {
                let shown = display_keys(&[key]).to_string();
                entries.push((
                    key,
                    KeyListEntry {
                        key: shown,
                        name,
                        more,
                    },
                ));
            }
        }
        entries.sort_by(|(a, x), (b, y)| (class(*a), &x.key).cmp(&(class(*b), &y.key)));
        entries.into_iter().map(|(_, entry)| entry).collect()
    }
}

#[cfg(test)]
mod tests;
