//! `set-font`: draws the frame's text in a monospaced font family the person picks from those
//! installed, at once, until the next start or the next change of `[ui] font` (ADR 0338). The
//! host lists the families on a thread as the prompt opens, and loads the one chosen; nothing
//! is written to the configuration file.
//!
//! Must not depend on: winit, the GPU, fonts or `bindings`; a command sees only the host-owned
//! state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The list `set-font` completes over: the installed monospaced families, as the host last
/// listed them.
pub const FONTS_LIST: &str = "fonts";

/// The history `set-font`'s prompt keeps its answers in, by which the host knows the prompt.
pub const FONT_HISTORY: &str = "font";

/// The longest family name taken, in bytes: longer is no installed family's.
const MOST_BYTES: usize = 256;

/// Whether the prompt over `list` shows its rows in the order given: the theme's and the
/// configured families first, then the rest A to Z.
pub fn listed_in_given_order(list: &str) -> bool {
    list == FONTS_LIST
}

/// The command for fonts. The person's, as the theme is: it changes how everything looks.
pub const COMMANDS: &[Command] = &[Command {
    name: "set-font",
    doc: "Draw the frame's text in a font family picked from the installed monospaced ones.\n\nThe prompt opens at once and completes over the families once they are listed: those the theme names come first, then those `[ui] font` in config.toml names, then the rest from A to Z. The family chosen is used at once, at the size in force, and stays through a zoom and oso's restart, until the next start or until `[ui] font` changes. Picking the family drawn in without a choice goes back to the settings. config.toml is not written: `[ui] font` keeps a family, with `[theme] font = false` where the theme names one.",
    args: ArgSpec::Listed {
        list: FONTS_LIST,
        prompt: "Font: ",
        history: FONT_HISTORY,
    },
    reach: Reach::Person,
    run: set_font,
    state: None,
}];

fn set_font(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let family = ctx.answer().map(str::trim).unwrap_or_default();
    if family.is_empty() {
        return Err(CommandError::new("set-font needs a font family's name"));
    }
    if family.len() > MOST_BYTES || family.chars().any(char::is_control) {
        return Err(CommandError::new("No font family has that name"));
    }
    // The host loads it after this event, and says what came of it.
    ctx.editor.choose_font(Some(family));
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::Editor;

    use crate::commands::tests::editor;

    fn set(editor: &mut Editor, answer: &str) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup("set-font").unwrap();
        let invocation = Invocation {
            answer: Some(answer),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        let result = registry.execute(id, &mut ctx, Args::NONE);
        result.map_err(|error| error.to_string())
    }

    #[test]
    fn set_font_chooses_the_family_named() {
        let mut editor = editor("abc");
        assert_eq!(set(&mut editor, " Monaco "), Ok(()));
        assert_eq!(editor.chosen_font(), Some("Monaco"));
        assert_eq!(set(&mut editor, "Menlo"), Ok(()));
        assert_eq!(editor.chosen_font(), Some("Menlo"));
    }

    #[test]
    fn no_name_or_one_no_family_has_changes_nothing() {
        let mut editor = editor("abc");
        for answer in ["", "  ", &"x".repeat(257), "Mon\naco"] {
            assert!(set(&mut editor, answer).is_err(), "{answer:?}");
            assert_eq!(editor.chosen_font(), None, "{answer:?}");
        }
    }
}
