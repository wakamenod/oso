//! What `describe-bindings` and `describe-mode` say (ADR 0284): the keys of the keymaps active
//! now, a section for each, the keymap that takes a key first at the top. They are read from
//! the layers a key resolves through, so a key the configuration binds, leaves undefined or
//! takes from a mode shows as it works, and one a keymap above takes is marked in the one
//! below.
//!
//! Must not depend on: `app` or winit.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use oso_core::command::CommandId;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;
use oso_core::keymap::{Binding, Keymap, display_keys, is_cancel};
use oso_core::menu::MenuId;

use super::super::Dispatcher;
use super::super::hidden::hides;
use super::HELP;
use crate::commands::help::show_internal;

/// Which keymaps a description lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::dispatch) enum Scope {
    /// Every keymap active now, as `describe-bindings` lists them.
    Bindings,
    /// The major mode's and the minor modes', with each command's summary, as `describe-mode`
    /// lists them.
    Mode,
}

/// The line under each section's head, as wide as Emacs's.
const RULE: &str =
    "-------------------------------------------------------------------------------";

/// The width of the key column, as Emacs's `Key` column.
const KEY_WIDTH: usize = 16;

/// The widest command name column `describe-mode` pads to.
const MAX_NAME_WIDTH: usize = 32;

/// A keymap active now, and what the description calls it.
struct Layer<'a> {
    keymap: &'a Keymap,
    /// Its section's head: `Major mode Review`.
    title: String,
    /// What a key it shadows says: `major mode Review`.
    name: String,
    kind: Kind,
}

/// Which kind of keymap a layer is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A minor mode's or another one above the major mode's, which `describe-mode` lists.
    Minor,
    /// The major mode's, which `describe-mode` lists.
    Major,
    /// The user's keys from `[keys.global]`, which `C-g` first never reaches (ADR 0108).
    User,
    /// The global keymap, or what takes its place.
    Global,
}

/// What a row says a sequence comes to.
#[derive(Clone, Copy)]
enum Bound {
    Command(CommandId),
    Menu(MenuId),
    /// Left undefined here, so lower keymaps' keys under it are hidden.
    Undefined,
    /// Every key that types a character and is not bound here.
    Text(CommandId),
}

/// Why a row's keys do not come to its keymap's binding.
#[derive(Clone, Copy)]
enum Shadow {
    /// The layer at this index, above, takes them or a shorter part of them.
    By(usize),
    /// `C-g` among them quits first, or the user's keys never see a sequence it starts.
    Quit,
}

/// One row: the keys as shown, what they come to, and what takes them, if anything does.
struct Row {
    keys: String,
    bound: Bound,
    shadow: Option<Shadow>,
}

impl Dispatcher {
    /// Shows what `scope` lists in `*Help*`, in another window, not selected, as help-mode's
    /// `describe-bindings` and `describe-mode` show it (ADR 0247). Asked by a key of a list in a
    /// float, the float closes, as it would cover what is shown (ADR 0243).
    pub(super) fn show_layers(&mut self, editor: &mut Editor, scope: Scope) {
        let text = {
            let reading = self.keymaps.reading(editor);
            let layers = self.layers(&reading, editor);
            self.described_layers(&layers, editor, scope)
        };
        if editor.buffer_float_layout().is_some() && !editor.current().1.is_terminal() {
            editor.close_buffer_float();
        }
        let help = (HELP, text.as_str());
        if show_internal(editor, &mut self.describe.buffer, help, false, false).is_some()
            && let Some(id) = self.describe.buffer
        {
            // A table reads row by row; a long summary goes off the edge rather than under the
            // next key.
            editor.set_wraps(id, false);
        }
    }

    /// The keymaps a key resolves through now, the first to take a key first, each named: as
    /// [`Keymaps::active`](super::super::keymaps::Keymaps::active) gives them with no prefix
    /// argument, which the command that asks has taken.
    fn layers<'a>(&'a self, reading: &'a [&'a Keymap; 6], editor: &Editor) -> Vec<Layer<'a>> {
        let active = self.keymaps.active(reading, None, editor);
        let mut layers = Vec::new();
        for keymap in active.minor {
            let (title, name) = self.minor_names(keymap);
            layers.push(Layer {
                keymap,
                title: title.to_owned(),
                name: name.to_owned(),
                kind: Kind::Minor,
            });
        }
        if let Some(keymap) = active.major {
            let mode = editor.current().1.mode().name();
            layers.push(Layer {
                keymap,
                title: format!("Major mode {mode}"),
                name: format!("major mode {mode}"),
                kind: Kind::Major,
            });
        }
        if let Some(keymap) = active.user {
            layers.push(Layer {
                keymap,
                title: "Your keys ([keys.global])".to_owned(),
                name: "your keys".to_owned(),
                kind: Kind::User,
            });
        }
        if let Some(keymap) = active.window {
            layers.push(Layer {
                keymap,
                title: "Jumps this window keeps".to_owned(),
                name: "the jumps this window keeps".to_owned(),
                kind: Kind::Global,
            });
        }
        let (title, name) = self.minor_names(active.global);
        layers.push(Layer {
            keymap: active.global,
            title: title.to_owned(),
            name: name.to_owned(),
            kind: Kind::Global,
        });
        layers
    }

    /// The head and the name of a keymap that is no major mode's.
    fn minor_names(&self, keymap: &Keymap) -> (&'static str, &'static str) {
        let k = &self.keymaps;
        let named: [(&Keymap, &str, &str); 16] = [
            (&k.global, "Global keys", "the global keymap"),
            (&k.prefix[0], "Prefix argument", "the prefix argument"),
            (&k.prefix[1], "Prefix argument", "the prefix argument"),
            (&k.begun, "Prefix argument", "the prefix argument"),
            (&k.lsp, "Minor mode lsp", "minor mode lsp"),
            (&k.smerge[0], "Minor mode smerge", "minor mode smerge"),
            (
                &k.smerge[1],
                "Minor modes smerge and lsp",
                "minor modes smerge and lsp",
            ),
            (
                &k.user_session,
                "Your session keys ([keys.session])",
                "your session keys",
            ),
            (&k.copy_session, "Minor mode Session", "minor mode Session"),
            (
                &k.terminal_float,
                "Floating terminal",
                "the floating terminal",
            ),
            (&k.rigid, "Indent rigidly (C-x TAB)", "C-x TAB"),
            (&k.popup[0], "Completion popup", "the completion popup"),
            (&k.popup[1], "Snippet", "the snippet to fill in"),
            (&k.hover, "Server description", "the server's description"),
            (&k.buffer_float, "Buffer float", "the buffer float"),
            (&k.page_float, "Page float", "the page float"),
        ];
        (named.iter())
            .find(|(named, ..)| std::ptr::eq(*named, keymap))
            .map_or(("Minor mode", "a minor mode"), |&(_, title, name)| {
                (title, name)
            })
    }

    /// What `describe-bindings` or `describe-mode` says of `layers`.
    fn described_layers(&self, layers: &[Layer<'_>], editor: &Editor, scope: Scope) -> String {
        let mut text = String::new();
        let buffer = editor.current().1;
        match scope {
            Scope::Bindings => {
                text.push_str(
                    "Keys that work here, the keymap that takes a key first at the top.\n",
                );
            }
            Scope::Mode => {
                let mode = buffer.mode().name();
                let _ = writeln!(text, "Major mode {mode}.");
                let minors: Vec<&str> = (layers.iter())
                    .take_while(|layer| layer.kind == Kind::Minor)
                    .map(|layer| layer.name.as_str())
                    .collect();
                if !minors.is_empty() {
                    let _ = writeln!(text, "On here too: {}.", minors.join(", "));
                }
            }
        }
        if buffer.is_terminal() {
            text.push_str("Keys this terminal sends to its program are not listed; C-h k says where a key goes.\n");
        }
        let mut major_listed = false;
        for (index, layer) in layers.iter().enumerate() {
            if scope == Scope::Mode && !matches!(layer.kind, Kind::Minor | Kind::Major) {
                continue;
            }
            major_listed |= layer.kind == Kind::Major;
            let rows = self.rows(layers, index, editor);
            let _ = write!(text, "\n{}:\n\n", layer.title);
            if rows.is_empty() {
                text.push_str("No keys.\n");
                continue;
            }
            let _ = writeln!(text, "{:<KEY_WIDTH$}Binding\n{RULE}", "Key");
            self.write_rows(&mut text, &rows, layers, scope);
        }
        if scope == Scope::Mode {
            if !major_listed {
                let _ = write!(
                    text,
                    "\nMajor mode {}:\n\nIt has no keys of its own.\n",
                    buffer.mode().name()
                );
            }
            text.push_str(
                "\nC-h b lists every key that works here, the global ones and your own too.\n",
            );
        }
        text
    }

    /// The rows of `layers[index]`, sorted: keys alone first, then the sequences under each
    /// prefix key together. A command or menu the host hides is left out (ADR 0191).
    fn rows(&self, layers: &[Layer<'_>], index: usize, editor: &Editor) -> Vec<Row> {
        let layer = &layers[index];
        // Sorted by whether the keys are a sequence, their first key and then all of them.
        let mut found: BTreeMap<(bool, String, String), (Vec<KeyPress>, Bound)> = BTreeMap::new();
        let mut add = |keys: &[KeyPress], bound| {
            let first = display_keys(&keys[..1]).to_string();
            let all = display_keys(keys).to_string();
            found.insert((keys.len() > 1, first, all), (keys.to_vec(), bound));
        };
        layer.keymap.bindings(|keys, id| {
            if !hides(&self.registry, editor, id) {
                add(keys, Bound::Command(id));
            }
        });
        layer.keymap.menu_bindings(|keys, menu| {
            if !self.hides_menu(editor, menu) {
                add(keys, Bound::Menu(menu));
            }
        });
        // What it leaves undefined of what a keymap below binds: the shortest part it does.
        for below in &layers[index + 1..] {
            let mut undefined = |keys: &[KeyPress]| {
                let len = (1..=keys.len())
                    .find(|&len| layer.keymap.lookup(&keys[..len]) == Some(Binding::Undefined));
                if let Some(len) = len {
                    add(&keys[..len], Bound::Undefined);
                }
            };
            below.keymap.bindings(|keys, _| undefined(keys));
            below.keymap.menu_bindings(|keys, _| undefined(keys));
        }
        let mut rows: Vec<Row> = found
            .into_values()
            .map(|(keys, bound)| Row {
                shadow: shadowed(layers, index, &keys),
                keys: display_keys(&keys).to_string(),
                bound,
            })
            .collect();
        if let Some(id) = layer.keymap.text_command()
            && !hides(&self.registry, editor, id)
        {
            let above = (layers[..index].iter()).position(|l| l.keymap.text_command().is_some());
            rows.insert(
                0,
                Row {
                    keys: "<characters>".to_owned(),
                    bound: Bound::Text(id),
                    shadow: above.map(Shadow::By),
                },
            );
        }
        rows
    }

    /// Writes `rows`, a blank line before each prefix key's sequences, with the commands'
    /// summaries for `describe-mode`.
    fn write_rows(&self, text: &mut String, rows: &[Row], layers: &[Layer<'_>], scope: Scope) {
        let names: Vec<String> = rows.iter().map(|row| self.bound_name(row.bound)).collect();
        let width = (names.iter().map(String::len).max().unwrap_or(0) + 2).min(MAX_NAME_WIDTH);
        let mut group: Option<&str> = None;
        for (row, name) in rows.iter().zip(&names) {
            let first = row.keys.split(' ').next().unwrap_or_default();
            let sequence = row.keys.contains(' ');
            if sequence && group != Some(first) {
                text.push('\n');
            }
            group = sequence.then_some(first);
            let shadow = row.shadow.map(|shadow| match shadow {
                Shadow::By(above) => format!("(shadowed by {})", layers[above].name),
                Shadow::Quit => "(C-g quits first)".to_owned(),
            });
            let line = match scope {
                Scope::Bindings => {
                    let shadow = shadow.map(|s| format!("  {s}")).unwrap_or_default();
                    format!("{:<w$}{name}{shadow}", key_cell(&row.keys), w = KEY_WIDTH)
                }
                Scope::Mode => {
                    let summary = self.summary(row.bound);
                    let shadow = shadow.map(|s| format!("{s} ")).unwrap_or_default();
                    format!(
                        "{:<kw$}{name:<w$}{shadow}{summary}",
                        key_cell(&row.keys),
                        kw = KEY_WIDTH,
                        w = width
                    )
                }
            };
            text.push_str(line.trim_end());
            text.push('\n');
        }
    }

    /// What a row says its keys come to: a command's name, a menu, or `undefined`.
    fn bound_name(&self, bound: Bound) -> String {
        match bound {
            Bound::Command(id) | Bound::Text(id) => (self.registry.get(id)).map_or_else(
                || "a command that is gone".to_owned(),
                |c| c.name.to_owned(),
            ),
            Bound::Menu(menu) => (self.menus_in_force().get(menu)).map_or_else(
                || "a menu that is gone".to_owned(),
                |m| format!("{} menu", m.name()),
            ),
            Bound::Undefined => "undefined".to_owned(),
        }
    }

    /// The first line of a command's documentation, for `describe-mode`.
    fn summary(&self, bound: Bound) -> &'static str {
        match bound {
            Bound::Command(id) | Bound::Text(id) => self
                .registry
                .get(id)
                .map_or("", |command| command.summary()),
            Bound::Menu(_) => "Open the menu.",
            Bound::Undefined => "Nothing: the keys below it are hidden.",
        }
    }
}

/// The key cell of a row: the keys and at least one space after them.
fn key_cell(keys: &str) -> String {
    format!("{keys} ")
}

/// What takes `keys`, which `layers[own]` binds, from it, as the resolver reads them a key at a
/// time (`KeyResolver::feed`): the first keymap that binds a part of them to anything but a
/// prefix ends them there. `None` when they come to `own`'s binding.
fn shadowed(layers: &[Layer<'_>], own: usize, keys: &[KeyPress]) -> Option<Shadow> {
    // `C-g` after the first key quits (ADR 0108), and on its own it is never the user's.
    if keys.iter().skip(1).any(|key| is_cancel(*key)) {
        return Some(Shadow::Quit);
    }
    let skips_user = keys.first().is_some_and(|key| is_cancel(*key));
    for len in 1..=keys.len() {
        let part = &keys[..len];
        let first = (layers.iter().enumerate())
            .filter(|(_, layer)| !(skips_user && layer.kind == Kind::User))
            .find_map(|(index, layer)| Some((index, layer.keymap.lookup(part)?)));
        match first {
            Some((index, _)) if index == own => {
                if len == keys.len() {
                    return None;
                }
            }
            Some((_, Binding::Prefix(_))) => {}
            Some((index, _)) if index < own => return Some(Shadow::By(index)),
            _ => return Some(Shadow::Quit),
        }
    }
    None
}
