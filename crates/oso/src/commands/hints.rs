//! `lsp-inlay-hints-mode` (ADR 0369): shows and hides the types and the names of parameters that a
//! language server gives, in every buffer or in the current one.
//!
//! Must not depend on: `bindings`, or the host's servers; the host asks for the hints of what is in
//! view while they are on.
//!
//! It is `Person`: hints are for the person's eyes, and an agent's text has none.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::editor::Editor;

/// The one command.
pub const COMMANDS: &[Command] = &[Command {
    name: "lsp-inlay-hints-mode",
    doc: "Toggle the language server's inlay hints in every buffer: the types of variables and the names of parameters, in quiet italics in the line.\n\nWith `C-u`, toggle them in the current buffer only, until this command is used without it. A positive number turns them on everywhere, zero or a negative one off. A line that holds a cursor shows none, and they are no part of the text. `[lsp.inlay-hints]` in `config.toml` shows them from the start, and says for which modes.",
    args: ArgSpec::Count,
    reach: Reach::Person,
    run: inlay_hints_mode,
    state: Some(on),
}];

/// The mode's name, as a minor mode's command says it.
const MODE: &str = "Lsp-Inlay-Hints";

fn inlay_hints_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let id = ctx.editor.window().buffer();
    let here = matches!(args.raw(), Some(Prefix::Universal(_)));
    let mut said = if here {
        let on = !ctx.editor.hints_on(id);
        ctx.editor.show_hints_in(id, on);
        format!("{} in this buffer", super::minor_mode_said(MODE, on))
    } else {
        let on = super::minor_mode_on(args, ctx.editor.hints_everywhere());
        ctx.editor.show_hints_everywhere(on);
        super::minor_mode_said(MODE, on)
    };
    let buffer = ctx.editor.current().1;
    if ctx.editor.hints_on(id) {
        if buffer.server().is_none() {
            said.push_str("; no language server follows this buffer");
        }
    } else if ctx.editor.hints_everywhere() && !here {
        said.push_str("; [lsp.inlay-hints] modes leaves this buffer out");
    }
    ctx.editor.done(said);
    ctx.request_redraw();
    Ok(())
}

/// Whether the current buffer shows hints, for a menu's `[x]` (ADR 0117).
fn on(editor: &Editor) -> bool {
    editor.hints_on(editor.window().buffer())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Prefix};
    use oso_core::editor::{Editor, HintSettings};

    use crate::commands::messages::kept_messages;
    use crate::commands::tests::{editor, run};

    fn said(editor: &mut Editor, args: Args) -> String {
        let (ran, _) = run(editor, "lsp-inlay-hints-mode", args);
        ran.unwrap();
        kept_messages(editor).last().unwrap().to_owned()
    }

    #[test]
    fn it_toggles_every_buffer_and_with_c_u_only_this_one() {
        let mut editor = editor("let a;\n");
        let id = editor.window().buffer();
        let c_u = Args::with_prefix(Some(Prefix::Universal(4)));
        let on = "Lsp-Inlay-Hints mode enabled; no language server follows this buffer";
        assert_eq!(said(&mut editor, Args::NONE), on);
        assert!(editor.hints_everywhere() && editor.hints_on(id) && super::on(&editor));
        let off_here = "Lsp-Inlay-Hints mode disabled in this buffer";
        assert_eq!(said(&mut editor, c_u), off_here);
        assert!(editor.hints_everywhere() && !editor.hints_on(id) && !super::on(&editor));
        let off = "Lsp-Inlay-Hints mode disabled";
        assert_eq!(said(&mut editor, Args::NONE), off);
        assert_eq!(said(&mut editor, Args::numeric(0)), off);
        assert_eq!(said(&mut editor, Args::numeric(1)), on);
        assert!(editor.hints_on(id));
    }

    #[test]
    fn a_buffer_the_setting_leaves_out_is_said_and_c_u_shows_them_there() {
        let mut editor = editor("let a;\n");
        editor.set_hint_settings(HintSettings {
            show: false,
            modes: Some(vec![oso_core::buffer::Mode::Rust]),
        });
        let id = editor.window().buffer();
        let left_out = said(&mut editor, Args::NONE);
        assert!(left_out.ends_with("[lsp.inlay-hints] modes leaves this buffer out"));
        assert!(!editor.hints_on(id));
        said(&mut editor, Args::with_prefix(Some(Prefix::Universal(4))));
        assert!(editor.hints_on(id));
    }
}
