//! The floating terminals' commands (ADR 0202, ADR 0297), as the author's popterm: `` C-` ``
//! shows and hides one, asking which one while several are hidden, and with `C-u` starts a new
//! one by the name it asks for; `C-~` with a `cd`, ``C-M-` `` in a window below the frame,
//! `C-M-p` moves the float, `terminal-float-find` always asks, and `terminal-float-next` and
//! `terminal-float-previous` go through them in turn. Their names, as the prompts give them,
//! are here too.
//!
//! Must not depend on: winit, the GPU, `bindings` or the host's terminals; a command asks the
//! host through `Editor::request_terminal`, and the host lists the floating terminals for the
//! prompt with `Editor::set_listed`.
//!
//! Each is `Person`: the first three start a shell, and every one moves what the person types
//! into, or types into it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, FloatAsk, TerminalRequest};

/// The first floating terminal's buffer's name with spaces off or no space, whose name in the
/// prompts is `1`.
pub(crate) const NAME: &str = "*float-terminal*";

/// The list the host keeps of the floating terminals by their names, the last one shown first,
/// for `terminal-float-find`.
pub(crate) const LIST: &str = "float-terminals";
/// The history of that prompt's answers, which no other prompt has.
pub(crate) const HISTORY: &str = "float-terminal";

/// The name `C-u`'s prompt reads, and its history.
const NEW_PROMPT: &str = "New floating terminal: ";
const NEW_HISTORY: &str = "float-terminal-name";

/// The floating terminals' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "terminal-float-toggle",
        doc: "Show a floating terminal, or hide the one that shows.\n\nA floating terminal shows in a float over the windows: 62% of the frame wide, at least 100 columns, and 62% high, at the top, the center or the bottom. Each space has its own floating terminals, and so do spaces off. With none, it starts `*float-terminal*`, or in a space `*float-terminal: SPACE*`, a shell as `terminal` starts one; with one, it shows it; with several, it asks which one, the last one shown first. With a prefix argument, it always starts a new one, asking for its name: `RET` takes the next free number, and `build` names it `*float-terminal*<build>`. A space's close leaves its floating terminals running as ordinary terminals. Hidden, a floating terminal's program keeps running. Its keys go to its program as in any terminal; another key of oso's hides it and does what it does in the window beneath. Once its shell ends, its buffer goes and the echo area says how it ended.",
        args: ArgSpec::TextOnPrefix {
            prompt: NEW_PROMPT,
            history: NEW_HISTORY,
        },
        reach: Reach::Person,
        run: float_toggle,
        state: None,
    },
    Command {
        name: "terminal-float-toggle-cd",
        doc: "Show a floating terminal and `cd` its shell to this buffer's directory, or hide the one that shows.\n\nAs `terminal-float-toggle`, and once it shows, it types `cd` and the directory the buffer stands in, quoted, and `RET`, as you would. A new one starts there instead, and nothing is typed. Nothing is typed, and the echo area says why, while a job runs there or the program reads a password, while the shell's prompt holds typed text (where the shell marks its prompt with OSC 133), or for a name with a control character or a backslash. Where the shell does not mark its prompt, oso cannot tell what was typed, and types.",
        args: ArgSpec::TextOnPrefix {
            prompt: NEW_PROMPT,
            history: NEW_HISTORY,
        },
        reach: Reach::Person,
        run: float_toggle_cd,
        state: None,
    },
    Command {
        name: "terminal-float-window-toggle",
        doc: "Show a floating terminal in a window below the whole tiled area, or delete that window.\n\nIt chooses the floating terminal as `terminal-float-toggle` does, a new one with a prefix argument. The window takes 30% of its rows and its whole width, and is selected; again, it goes and the window selected before is selected again. While the float shows a floating terminal, this hides it, as `terminal-float-toggle` hides the window.",
        args: ArgSpec::TextOnPrefix {
            prompt: NEW_PROMPT,
            history: NEW_HISTORY,
        },
        reach: Reach::Person,
        run: float_window_toggle,
        state: None,
    },
    Command {
        name: "terminal-float-cycle-position",
        doc: "Move the floating terminals to the top, then the center, then the bottom, then the top again.\n\nWhile one shows, it moves at once. All of them show at the same place, which holds until oso quits, and over `oso-restart`; it is not written anywhere, and the first is the center.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: float_cycle_position,
        state: None,
    },
    Command {
        name: "terminal-float-find",
        doc: "Show the floating terminal named, asking which one.\n\nThe prompt lists this space's floating terminals, or those of spaces off, by their names, `1` for `*float-terminal*` and `build` for `*float-terminal*<build>`, the last one shown first, each with whether something runs in it or when it was last used, its directory and, while something runs, the title its program set. The one picked shows in the float, or where the key that asked showed it.",
        args: ArgSpec::Listed {
            list: LIST,
            prompt: "Floating terminal: ",
            history: HISTORY,
        },
        reach: Reach::Person,
        run: float_find,
        state: None,
    },
    Command {
        name: "terminal-float-next",
        doc: "Show the next floating terminal in place of the one that shows.\n\nIt goes through this space's floating terminals, or those of spaces off, in the order they were made, and from the last to the first. One showing in the float or in the window below the frame gives way to the next there; with none showing, the one after the last one shown shows in the float. A copy that shows leaves copy mode first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: float_next,
        state: None,
    },
    Command {
        name: "terminal-float-previous",
        doc: "Show the previous floating terminal in place of the one that shows.\n\nAs `terminal-float-next`, in the other direction, and from the first to the last.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: float_previous,
        state: None,
    },
];

fn float_toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let new = new_name(ctx)?;
    ask(ctx, FloatAsk::Toggle(new))
}

fn float_toggle_cd(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let new = new_name(ctx)?;
    ask(ctx, FloatAsk::ToggleCd(new))
}

fn float_window_toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let new = new_name(ctx)?;
    ask(ctx, FloatAsk::WindowToggle(new))
}

fn float_cycle_position(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, FloatAsk::CyclePosition)
}

fn float_find(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let Some(name) = ctx.answer() else {
        return Ok(());
    };
    let name = name.to_owned();
    ask(ctx, FloatAsk::Show(name))
}

fn float_next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ask(ctx, FloatAsk::Next)
}

fn float_previous(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ask(ctx, FloatAsk::Previous)
}

/// The name `C-u`'s prompt gave, the next free number for an empty one, or none without
/// `C-u`. Refuses a name no floating terminal can take, and one the side in front's list has.
fn new_name(ctx: &Ctx<'_>) -> Result<Option<String>, CommandError> {
    super::super::not_in_prompt(ctx)?;
    let Some(typed) = ctx.answer() else {
        return Ok(None);
    };
    let name = match typed.trim() {
        "" => next_free(ctx.editor),
        name => name.to_owned(),
    };
    if let Some(why) = refused(&name) {
        return Err(CommandError::new(why));
    }
    if listed(ctx.editor, &name) {
        return Err(CommandError::new(format!(
            "A floating terminal is named {name} already"
        )));
    }
    Ok(Some(name))
}

fn ask(ctx: &mut Ctx<'_>, ask: FloatAsk) -> Result<(), CommandError> {
    ctx.editor.request_terminal(TerminalRequest::Float(ask));
    ctx.request_redraw();
    Ok(())
}

/// The base of a floating terminal's buffer's name in a space named `space` (ADR 0297, Q10),
/// or with spaces off or no space: `*float-terminal: SPACE*`, or `*float-terminal*`. Control
/// characters in the space's name are left out.
pub(crate) fn base_name(space: Option<&str>) -> String {
    match space {
        Some(space) => {
            let space: String = space.chars().filter(|c| !c.is_control()).collect();
            format!("*float-terminal: {space}*")
        }
        None => NAME.to_owned(),
    }
}

/// The buffer's name of the floating terminal named `name` in the prompts, on a side whose
/// base is `base` ([`base_name`]): `1` is the base itself, and any other is `base<name>`.
pub(crate) fn buffer_name(base: &str, name: &str) -> String {
    match name {
        "1" => base.to_owned(),
        name => format!("{base}<{name}>"),
    }
}

/// The name in the prompts of the floating terminal whose buffer is named `buffer`: what
/// [`buffer_name`] made it from, else the whole name, renamed since.
pub(crate) fn short_name(buffer: &str) -> &str {
    if !buffer.starts_with(NAME.trim_end_matches('*')) {
        return buffer;
    }
    if let Some(rest) = buffer.strip_suffix('>')
        && let Some((_, name)) = rest.rsplit_once("*<")
        && refused(name).is_none()
    {
        return name;
    }
    if buffer.ends_with('*') { "1" } else { buffer }
}

/// Why no floating terminal can be named `name`, if none can.
fn refused(name: &str) -> Option<&'static str> {
    if name.chars().any(char::is_control) {
        Some("A floating terminal's name holds no control character")
    } else if name.contains(['<', '>']) {
        Some("A floating terminal's name holds no < or >")
    } else {
        None
    }
}

/// Whether the side in front's list, as the host gave it, has a floating terminal named
/// `name`.
fn listed(editor: &Editor, name: &str) -> bool {
    (editor.listed_candidates(LIST).iter()).any(|candidate| candidate.text() == name)
}

/// The least number from 1 up that no floating terminal in the side in front's list is named,
/// as `C-u`'s prompt offers it.
pub(crate) fn next_free(editor: &Editor) -> String {
    (1_u64..)
        .map(|number| number.to_string())
        .find(|name| !listed(editor, name))
        .unwrap_or_default()
}

/// `C-u`'s prompt's default: the number an empty answer takes, shown dim (ADR 0315).
pub(crate) fn prompt_default(editor: &Editor, name: &str) -> Option<String> {
    let reads_a_name = matches!(
        name,
        "terminal-float-toggle" | "terminal-float-toggle-cd" | "terminal-float-window-toggle"
    );
    reads_a_name.then(|| next_free(editor))
}

/// Whether the prompt over `list` keeps the order the host gave: the last one shown first.
pub(crate) fn listed_in_given_order(list: &str) -> bool {
    list == LIST
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use oso_core::complete::Candidate;

    use super::{base_name, buffer_name, next_free, refused, short_name};

    #[test]
    fn names_go_from_the_prompt_to_the_buffer_and_back() {
        let plain = base_name(None);
        let space = base_name(Some("login\u{1b}-timeout"));
        assert_eq!(space, "*float-terminal: login-timeout*");
        for (base, name, buffer) in [
            (&plain, "1", "*float-terminal*"),
            (&plain, "2", "*float-terminal*<2>"),
            (&plain, "build", "*float-terminal*<build>"),
            (&plain, "日本", "*float-terminal*<日本>"),
            (&space, "1", "*float-terminal: login-timeout*"),
            (&space, "build", "*float-terminal: login-timeout*<build>"),
        ] {
            assert_eq!(buffer_name(base, name), buffer);
            assert_eq!(short_name(buffer), name);
        }
        // A space whose name has `*<` in it.
        let odd = base_name(Some("a*<b"));
        assert_eq!(short_name(&buffer_name(&odd, "2")), "2");
        assert_eq!(short_name(&odd), "1");
        // Renamed since: the whole name.
        assert_eq!(short_name("*shell*"), "*shell*");
        assert_eq!(short_name("*float-terminal*<a<b>"), "*float-terminal*<a<b>");
    }

    #[test]
    fn a_name_with_a_control_character_or_an_angle_bracket_is_refused() {
        assert!(refused("build").is_none());
        assert!(refused("a b").is_none());
        for name in ["a\nb", "a\u{1b}", "a>b", "<a", "a\u{9b}"] {
            assert!(refused(name).is_some(), "{name:?}");
        }
    }

    #[test]
    fn the_next_free_number_skips_the_names_the_side_s_list_has() {
        let mut editor = Editor::default();
        let list = |editor: &mut Editor, names: &[&str]| {
            let items: std::sync::Arc<[Candidate]> = (names.iter())
                .map(|name| Candidate::new(*name, "", ""))
                .collect();
            editor.set_listed(super::LIST, items);
        };
        assert_eq!(next_free(&editor), "1");
        list(&mut editor, &["1"]);
        assert_eq!(next_free(&editor), "2");
        list(&mut editor, &["1", "3", "build"]);
        assert_eq!(next_free(&editor), "2");
        list(&mut editor, &["2", "1", "3"]);
        assert_eq!(next_free(&editor), "4");
    }
}
