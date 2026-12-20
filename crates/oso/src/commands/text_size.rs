//! Commands that zoom the frame: its text larger, smaller, and back to the configured size
//! (ADR 0324). They have the names of Emacs's, which scale one buffer.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys. The host loads the fonts.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::TEXT_SIZES;

/// The zoom's commands. Each is the person's: the size is how well they read the whole frame.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "text-scale-increase",
        doc: "Make the text of the whole frame a point larger, or N points with a numeric argument.\n\nThe largest is 32 points. With 0, back to the configured size, as `text-scale-reset`. oso's own restart keeps the size; a new start has `[ui] font_size`.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: increase,
        state: None,
    },
    Command {
        name: "text-scale-decrease",
        doc: "Make the text of the whole frame a point smaller, or N points with a numeric argument.\n\nThe smallest is 8 points. With 0, back to the configured size, as `text-scale-reset`.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: decrease,
        state: None,
    },
    Command {
        name: "text-scale-reset",
        doc: "Give the text of the whole frame its configured size again: `[ui] font_size`, else 13 points.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: reset,
        state: None,
    },
];

/// What the person is told of a size: in points, with the tenths where there are any.
fn said(ctx: &Ctx<'_>) -> String {
    format!("Text: {} pt", f32::from(ctx.editor.text_size()) / 10.0)
}

/// Zooms by `points`, or with 0 back to the configured size.
fn by(ctx: &mut Ctx<'_>, points: isize) -> Result<(), CommandError> {
    if points == 0 {
        return reset(ctx, Args::NONE);
    }
    if ctx.editor.zoom_text_by(points) {
        ctx.request_redraw();
    } else {
        let end = if points > 0 {
            ("largest", TEXT_SIZES.end())
        } else {
            ("smallest", TEXT_SIZES.start())
        };
        let (edge, size) = (end.0, end.1 / 10);
        return Err(CommandError::new(format!(
            "The text is at its {edge}, {size} pt"
        )));
    }
    let said = said(ctx);
    ctx.editor.echo_done(said);
    Ok(())
}

fn increase(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    by(ctx, args.count())
}

fn decrease(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    by(ctx, args.count().saturating_neg())
}

fn reset(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.zoom_text_to(None) {
        ctx.request_redraw();
    }
    let said = said(ctx);
    ctx.editor.echo_done(said);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;

    #[test]
    fn each_zooms_by_its_count_and_draws_only_a_new_size() {
        let mut editor = editor("abc");
        for (name, args, size) in [
            ("text-scale-increase", Args::NONE, 140),
            ("text-scale-increase", Args::numeric(3), 170),
            ("text-scale-decrease", Args::NONE, 160),
            ("text-scale-decrease", Args::numeric(-2), 180),
            ("text-scale-increase", Args::numeric(0), 130),
        ] {
            let (result, effects) = run(&mut editor, name, args);
            assert_eq!((result, effects.redraw), (Ok(()), true), "{name}");
            assert_eq!(editor.text_size(), size, "{name}");
        }
        let (result, effects) = run(&mut editor, "text-scale-reset", Args::NONE);
        assert_eq!((result, effects.redraw), (Ok(()), false));
    }

    #[test]
    fn at_an_end_each_says_so_and_draws_nothing() {
        let mut editor = editor("abc");
        for (name, size, said) in [
            (
                "text-scale-increase",
                320,
                "The text is at its largest, 32 pt",
            ),
            (
                "text-scale-decrease",
                80,
                "The text is at its smallest, 8 pt",
            ),
        ] {
            let (result, _) = run(&mut editor, name, Args::numeric(isize::MAX));
            assert_eq!((result, editor.text_size()), (Ok(()), size));
            let (result, effects) = run(&mut editor, name, Args::NONE);
            assert_eq!(
                (result, effects.redraw),
                (Err(said.to_owned()), false),
                "{name}"
            );
        }
        let (result, _) = run(
            &mut editor,
            "text-scale-decrease",
            Args::numeric(isize::MIN),
        );
        assert_eq!((result, editor.text_size()), (Ok(()), 320));
    }
}
