//! Commands that tell the person which keys oso received and what a key runs: `view-lossage`
//! (`C-h l`) and `describe-key` (`C-h k`) (ADR 0150), and which keys work here:
//! `describe-bindings` (`C-h b`) and `describe-mode` (`C-h m`, `?` in some modes) (ADR 0284),
//! and what the registry holds: `describe-function` (`C-h f`), `where-is` (`C-h w`) and
//! `apropos-command` (`C-h a`) (ADR 0290). They only check where they run; the dispatcher, which holds the keys and the keymaps, answers
//! them after they succeed, and shows their text with [`show_internal`], in another window as
//! the author's Emacs shows help (ADR 0247).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and does not know its keys.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::Editor;
use oso_core::window::{Window, WindowId};

/// The name of the command that shows the keys received last.
pub(crate) const VIEW_LOSSAGE: &str = "view-lossage";
/// The name of the command that reads a key sequence and says what it runs.
pub(crate) const DESCRIBE_KEY: &str = "describe-key";
/// The name of the command that lists the keys of the keymaps active now.
pub(crate) const DESCRIBE_BINDINGS: &str = "describe-bindings";
/// The name of the command that describes the current buffer's modes and their keys.
pub(crate) const DESCRIBE_MODE: &str = "describe-mode";
/// The name of the command that describes a command and its keys.
pub(crate) const DESCRIBE_FUNCTION: &str = "describe-function";
/// The name of the command that says the keys that run a command.
pub(crate) const WHERE_IS: &str = "where-is";
/// The name of the command that lists the commands whose names match a pattern.
pub(crate) const APROPOS_COMMAND: &str = "apropos-command";

/// What `describe-key` says where secrets may be, where it reads no key.
pub(crate) const SECRET: &str = "No key is described where secrets may be";

/// The commands for help.
pub const COMMANDS: &[Command] = &[
    Command {
        name: VIEW_LOSSAGE,
        doc: "Show the last 300 keys oso received in `*Lossage*`, each with the command it ran.\n\nThe newest is at the end. A key oso has no name for shows as `<no Emacs name>`. Keys typed in a buffer that may hold secrets or at a passphrase prompt show as `<hidden>`, as do characters typed into a terminal. The keys are kept only in memory, and the agent channel cannot read `*Lossage*`.\n\n`*Lossage*` shows in another window, which stays unselected; `q` there quits it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: view_lossage,
        state: None,
    },
    Command {
        name: DESCRIBE_KEY,
        doc: "Read a key sequence and say what it runs, without running it.\n\nA bound sequence shows its command and that command's documentation in `*Help*`, in another window, selected; `q` there quits it. An unbound one says so in the echo area, and `C-g` under a prefix quits.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: describe_key,
        state: None,
    },
    Command {
        name: DESCRIBE_BINDINGS,
        doc: "List the keys that work here, from the keymaps active now, in `*Help*`.\n\nOne section for each keymap, the one that takes a key first at the top: the minor modes', the major mode's, your keys from the configuration's `[keys.global]` and the global keymap. A key a keymap above takes from one below is listed in both, marked in the lower one as shadowed by the keymap that takes it, and a key your keys leave undefined says so. A prefix key is listed as each sequence under it. Keys a terminal sends to its program are not listed; `C-h k` says where a key goes.\n\n`*Help*` shows in another window, which stays unselected; `q` there quits it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: in_buffer,
        state: None,
    },
    Command {
        name: DESCRIBE_MODE,
        doc: "Describe the current buffer's major mode and the minor modes on in it, each with its keys, in `*Help*`.\n\nEach key shows with its command's name and summary, from the keymaps active now, so a key a keymap above takes is marked as shadowed. `C-h b` lists every key that works here, the global ones and your own too.\n\n`*Help*` shows in another window, which stays unselected; `q` there quits it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: in_buffer,
        state: None,
    },
    Command {
        name: DESCRIBE_FUNCTION,
        doc: "Read a command's name and describe it in `*Help*`: the keys that run it here and its documentation.\n\nThe prompt completes over every command, each with its shortest key here and its summary. The keys come from the keymaps active now, your `[keys.global]` among them, and through the menus they open. A command with no key here says `M-x` runs it.\n\n`*Help*` shows in another window, selected; `q` there quits it.",
        args: ArgSpec::CommandName {
            prompt: "Describe function: ",
            history: "describe-function",
        },
        reach: Reach::Look,
        run: in_buffer,
        state: None,
    },
    Command {
        name: WHERE_IS,
        doc: "Read a command's name and say in the echo area which keys run it here.\n\nThe keys come from the keymaps active now, your `[keys.global]` among them, and through the menus they open, the fewest keys first. `C-h f` says the command's documentation too.",
        args: ArgSpec::CommandName {
            prompt: "Where is command: ",
            history: "describe-function",
        },
        reach: Reach::Look,
        run: in_buffer,
        state: None,
    },
    Command {
        name: APROPOS_COMMAND,
        doc: "List the commands whose names match a pattern in `*Apropos*`, each with its keys here and its summary.\n\nThe pattern is a word, which a name contains, a list of words, at least two of which it contains, or a regexp, if it has a regexp's special characters (`^$*+?.[]\\(){}|`). A command with no key here shows `M-x ... RET`. With no match, the echo area says so. `C-h f` describes one of them.\n\n`*Apropos*` shows in another window, which stays unselected; `q` there quits it.",
        args: ArgSpec::Text {
            prompt: "Search for a command (word list or regexp): ",
            history: "apropos",
        },
        reach: Reach::Look,
        run: in_buffer,
        state: None,
    },
];

fn view_lossage(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)
}

/// `describe-bindings`, `describe-mode`, `describe-function`, `where-is` and
/// `apropos-command`: they read no key, so they run where secrets may be too, and say only
/// which commands there are and which keys run them.
fn in_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)
}

fn describe_key(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // The keys it reads would be the person's typing there (ADR 0150).
    // On a device that has the keys it only says that they go there, and never which (ADR 0357).
    let on_a_device =
        ctx.editor.device_reads_keys().is_some() && !ctx.editor.shows_secret_but_a_devices();
    if on_a_device {
        ctx.editor.echo("Describe the following key: ");
        return Ok(());
    }
    super::refuse_withheld(ctx.editor.current().1, SECRET)?;
    if ctx.editor.around_secret() {
        return Err(CommandError::new(SECRET));
    }
    ctx.editor.echo("Describe the following key: ");
    Ok(())
}

/// Puts `text` in the help buffer `kept` names, or in a new one named `name` if it is gone, and
/// shows it, withheld from the agent channel if `withhold` says so. Never a buffer that is not
/// internal: one of that name anyone made stays theirs. Returns the window it shows it in, or
/// none when the text could not be set.
///
/// It is shown as the author's Emacs shows a help buffer (ADR 0247): in the window that shows
/// it, else in one that shows a help or an Org buffer, else in one that showed it before, else
/// in a window split off, else in the window used least recently, selected if `select`, as
/// helpful's `pop-to-buffer` selects it and help-mode's `view-lossage` does not. `q` there
/// deletes a window split off for it (ADR 0245). With no window for it, it shows in the
/// selected one.
pub(crate) fn show_internal(
    editor: &mut Editor,
    kept: &mut Option<BufferId>,
    (name, text): (&str, &str),
    withhold: bool,
    select: bool,
) -> Option<WindowId> {
    let id = match kept.filter(|id| editor.buffer(*id).is_some_and(Buffer::is_internal)) {
        Some(id) => id,
        None => editor.add_internal_buffer(name, Mode::Help),
    };
    *kept = Some(id);
    let buffer = editor.buffer_mut(id)?;
    if withhold {
        buffer.withhold_from_agents();
    }
    editor.set_internal_text(id, text);
    // A report of some 20 KiB at most, compared once.
    let set = editor.buffer(id).is_some_and(|buffer| {
        buffer.text().len() == text.len() && buffer.text().to_string() == text
    });
    if !set {
        return None;
    }
    let shown = editor.display_buffer(id, reused_for_help, select);
    Some(shown.unwrap_or_else(|_| {
        editor.show(id);
        editor.tree_window()
    }))
}

/// Whether a help buffer may go in `window` in place of what it shows, as the author's
/// `display-buffer-base-action` reuses a window in help-mode, helpful-mode, org-mode or
/// compilation-mode (ADR 0247). oso has no compilation buffer yet.
fn reused_for_help(editor: &Editor, window: &Window) -> bool {
    (editor.buffer(window.buffer()))
        .is_some_and(|buffer| matches!(buffer.mode(), Mode::Help | Mode::Org))
}
