//! The key sequence `describe-key` reads, which resolves as a key that runs would, through a
//! terminal's routing first and then the active keymaps, runs nothing and sends nothing, and
//! is described in `*Help*` or the echo area (ADR 0150). Where secrets may be it reads nothing.
//! `describe-bindings` and `describe-mode` list the keys of the keymaps active now in the same
//! `*Help*` (ADR 0284, in `layers`), and `describe-function`, `where-is` and `apropos-command`
//! say what the registry holds (ADR 0290, in `registry`).
//!
//! Must not depend on: `app` or winit.

use oso_core::buffer::BufferId;
use oso_core::command::{CommandId, Effects, Registry};
use oso_core::editor::Editor;
use oso_core::key::KeyPress;
use oso_core::keymap::{Resolution, display_keys};

use super::Dispatcher;
use super::lossage::typing_in_secret;
use super::shown::masked;
use crate::commands::help::{
    APROPOS_COMMAND, DESCRIBE_BINDINGS, DESCRIBE_FUNCTION, DESCRIBE_KEY, DESCRIBE_MODE, SECRET,
    WHERE_IS, show_internal,
};

mod layers;
mod registry;

/// The internal buffer `describe-key` describes in.
const HELP: &str = "*Help*";

/// `describe-key`, and the sequence it reads, `describe-bindings`, `describe-mode`,
/// `describe-function`, `where-is` and `apropos-command`, the `*Help*` they show and
/// `*Apropos*`.
pub(super) struct DescribeKey {
    command: Option<CommandId>,
    bindings: Option<CommandId>,
    mode: Option<CommandId>,
    function: Option<CommandId>,
    where_is: Option<CommandId>,
    apropos_command: Option<CommandId>,
    /// The keys read so far, while it reads.
    reading: Option<Vec<KeyPress>>,
    buffer: Option<BufferId>,
    apropos: Option<BufferId>,
}

impl DescribeKey {
    pub(super) fn new(registry: &Registry) -> Self {
        Self {
            command: registry.lookup(DESCRIBE_KEY),
            bindings: registry.lookup(DESCRIBE_BINDINGS),
            mode: registry.lookup(DESCRIBE_MODE),
            function: registry.lookup(DESCRIBE_FUNCTION),
            where_is: registry.lookup(WHERE_IS),
            apropos_command: registry.lookup(APROPOS_COMMAND),
            reading: None,
            buffer: None,
            apropos: None,
        }
    }
}

/// How the keys that run a command were read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    /// As they are bound.
    Bound,
    /// Without Shift on the last key (ADR 0071).
    Unshifted,
    /// With the last key, `C-i`, as `TAB` (ADR 0214).
    AsTab,
}

/// What a sequence `describe-key` read turned out to be.
enum Found {
    Runs(CommandId, Read),
    Says(&'static str),
    Menu(oso_core::menu::MenuId),
    Quit,
}

impl Dispatcher {
    /// Whether `describe-key` is reading a key sequence.
    pub(crate) fn describing(&self) -> bool {
        self.describe.reading.is_some()
    }

    /// Answers `id`, which ran without an error with `answer` read for it, if it is
    /// `view-lossage` or one of the describe commands.
    pub(super) fn answer_help(&mut self, id: CommandId, editor: &mut Editor, answer: Option<&str>) {
        let _ = self.answer_view_lossage(id, editor) || self.answer_describe(id, editor, answer);
    }

    /// Answers `id`, which ran without an error with `answer` read for it, if it is one of the
    /// describe commands: `describe-key` starts reading, `describe-bindings` and
    /// `describe-mode` show their keys, and `describe-function`, `where-is` and
    /// `apropos-command` say what they read the name or the pattern of. Returns whether it was
    /// one.
    fn answer_describe(
        &mut self,
        id: CommandId,
        editor: &mut Editor,
        answer: Option<&str>,
    ) -> bool {
        let (id, answer) = (Some(id), answer.unwrap_or_default());
        if id == self.describe.command {
            self.describe.reading = Some(Vec::new());
        } else if id == self.describe.bindings {
            self.show_layers(editor, layers::Scope::Bindings);
        } else if id == self.describe.mode {
            self.show_layers(editor, layers::Scope::Mode);
        } else if id == self.describe.function {
            self.describe_function(editor, answer);
        } else if id == self.describe.where_is {
            self.say_where_is(editor, answer);
        } else if id == self.describe.apropos_command {
            self.apropos(editor, answer);
        } else {
            return false;
        }
        true
    }

    /// Stops reading, as text or a key where secrets may be does, with the keys read so far
    /// dropped. Nothing is said: what stopped it goes on as it would have.
    pub(super) fn stop_describing(&mut self) {
        if self.describe.reading.take().is_some() {
            self.resolver.reset();
        }
    }

    /// Describes `key` if `describe-key` reads, recorded as any key is.
    pub(super) fn describes(&mut self, editor: &mut Editor, key: KeyPress) -> Option<Effects> {
        if !self.describing() {
            return None;
        }
        self.macro_key(editor, key);
        let described = self.as_input(editor, |this, editor| this.describe_takes(editor, key));
        self.macro_after(editor);
        Some(described.unwrap_or_default())
    }

    /// Takes `key` while `describe-key` reads: a prefix waits for the next key, and a whole
    /// sequence is described, with nothing run or sent. `None` when it reads none.
    fn describe_takes(&mut self, editor: &mut Editor, key: KeyPress) -> Option<Effects> {
        let mut keys = self.describe.reading.take()?;
        if self.device_for(editor, key).is_some() {
            self.resolver.reset();
            let shown = masked(&[key], true);
            editor.echo(format!("{shown} goes to the device"));
            return Some(Effects::default());
        }
        // One oso keeps from a device that has the keys is no part of what is typed there.
        if typing_in_secret(editor) && editor.device_reads_keys().is_none() {
            self.resolver.reset();
            editor.echo(SECRET);
            return Some(Effects::default());
        }
        keys.push(key);
        let shown = || display_keys(&keys).to_string();
        if let Some(goes) = self.terminal_takes(editor, key) {
            self.resolver.reset();
            // A character for the program may be a password the terminal has not seen asked
            // for, and the echo area is the agent channel's to read.
            editor.echo(format!("{} {goes}", masked(&keys, true)));
            return Some(Effects {
                redraw: true,
                ..Effects::default()
            });
        }
        let found = {
            let reading = self.keymaps.reading(editor);
            let pending = !self.resolver.pending().is_empty();
            let (layers, fed) = (self.keymaps).for_key(&reading, self.prefix, pending, editor, key);
            // The sequence as pressed, to tell a `C-i` that ran as `TAB` from one bound.
            let mut pressed = self.resolver.pending().to_vec();
            pressed.push(fed);
            let as_tab = |id| {
                fed.key == oso_core::key::Key::Char('i')
                    && fed.modifiers.contains(oso_core::key::Modifiers::CONTROL)
                    && layers.lookup(&pressed) != Some(oso_core::keymap::Binding::Command(id))
            };
            match self.resolver.feed(&layers, fed) {
                // A key to what the host hides is undefined, as it is where it resolves
                // (ADR 0191).
                Resolution::Command(id) | Resolution::Shifted(id)
                    if super::hidden::hides(&self.registry, editor, id) =>
                {
                    Some(Found::Says("is undefined"))
                }
                Resolution::Pending => None,
                Resolution::Command(id) if as_tab(id) => Some(Found::Runs(id, Read::AsTab)),
                Resolution::Command(id) => Some(Found::Runs(id, Read::Bound)),
                Resolution::Shifted(id) => Some(Found::Runs(id, Read::Unshifted)),
                Resolution::Menu(menu) => Some(Found::Menu(menu)),
                Resolution::Unbound(_) => Some(Found::Says("is undefined")),
                Resolution::Cancelled => Some(Found::Quit),
            }
        };
        let Some(found) = found else {
            self.describe.reading = Some(keys);
            return Some(Effects::default());
        };
        match found {
            Found::Runs(id, read) => {
                let text = self.described(&shown(), id, read);
                // helpful's `helpful-key`, the author's `C-h k`, selects it (ADR 0247).
                let help = (HELP, text.as_str());
                if show_internal(editor, &mut self.describe.buffer, help, false, true).is_some()
                    && let Some(id) = self.describe.buffer
                {
                    // A command's documentation is a paragraph a line, as Emacs fills it.
                    editor.set_wraps(id, true);
                }
            }
            Found::Says(what) => editor.echo(format!("{} {what}", shown())),
            // One the host hides is undefined, as it is where it opens (ADR 0191).
            Found::Menu(menu) if self.hides_menu(editor, menu) => {
                editor.echo(format!("{} is undefined", shown()));
            }
            Found::Menu(_) => editor.echo(format!("{} opens a menu", shown())),
            Found::Quit => editor.echo_done("Quit"),
        }
        Some(Effects {
            redraw: true,
            ..Effects::default()
        })
    }

    /// What `*Help*` says of `keys`, which run `id`.
    fn described(&self, keys: &str, id: CommandId, read: Read) -> String {
        let Some(command) = self.registry.get(id) else {
            return format!("{keys} runs a command that is gone\n");
        };
        let name = command.name;
        let how = match read {
            Read::Bound => "",
            Read::Unshifted => ", bound to the key without Shift; Shift makes a motion select",
            Read::AsTab => ", bound to TAB, which C-i is as in Emacs",
        };
        format!("{keys} runs the command {name}{how}.\n\n{}\n", command.doc)
    }
}
