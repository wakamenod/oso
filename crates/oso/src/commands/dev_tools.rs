//! Commands only a dev build has, for the end-to-end flows (ADR 0062, ADR 0279).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use std::time::Duration;

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::frame::{Bound, FloatPlace, Percent};

/// The stand-in buffer `dev-buffer-float` shows.
const DEV_FLOAT: &str = "*dev-float*";

/// The lines `dev-buffer-float` writes each time.
const DEV_FLOAT_LINES: usize = 40;

/// The dev commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "dev-panic",
        doc: "Panic under the command boundary, quoting the buffer's text in the message.\n\nFor testing that the panic is caught, that nothing is saved, and that the text reaches no output.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: dev_panic,
        state: None,
    },
    Command {
        name: "dev-read-passphrase",
        doc: "Read a passphrase, and say only that one was read.\n\nFor testing that a passphrase prompt stays out of history, logs and the control socket (ADR 0072). Nothing uses what was typed.",
        args: ArgSpec::Passphrase {
            prompt: "Passphrase (dev): ",
        },
        reach: Reach::Person,
        run: dev_read_passphrase,
        state: None,
    },
    Command {
        name: "dev-read-date",
        doc: "Read a date in a date prompt, and say which.\n\nFor the end-to-end flows of ADR 0193, as enghi's `s` will read one: today is the default, and the echo area says `Date: YYYY-MM-DD`.",
        args: ArgSpec::Date {
            prompt: "Date (dev): ",
        },
        reach: Reach::Person,
        run: dev_read_date,
        state: None,
    },
    Command {
        name: "dev-buffer-float",
        doc: "Show `*dev-float*`, a stand-in buffer of numbered lines, then a long line and a long line of wide characters, which wrap, in a float that shows a buffer.\n\nFor the end-to-end flows of ADR 0193. Centred, at most 100 columns and 75%, 30 rows and 60%, written once it shows and followed at its end, as jejeje's results; with a prefix argument, at the completion float's place with 28 rows, written first, as enghi's list. While it shows `*dev-float*`, it adds 40 lines at the end instead, as an owner writing it would.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: dev_buffer_float,
        state: None,
    },
    Command {
        name: "dev-stall",
        doc: "Keep the UI thread busy for the prefix argument's milliseconds, at most 20 s.\n\nFor the end-to-end flows of ADR 0279: a stall of 250 ms or more is logged, and one past the watchdog's limit writes emergency copies, which go once the UI thread is back. Only this may block the UI thread on purpose.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: dev_stall,
        state: None,
    },
];

/// The longest stall `dev-stall` makes, below the end-to-end harness's wait for an answer.
const LONGEST_STALL: Duration = Duration::from_secs(20);

fn dev_read_date(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(date) = ctx.answer().map(str::to_owned) else {
        return Err(CommandError::new("No date was read"));
    };
    ctx.editor.message(format!("Date: {date}"));
    Ok(())
}

/// `DEV_FLOAT_LINES` numbered lines from `start`.
fn dev_lines(start: usize) -> String {
    (start..start + DEV_FLOAT_LINES)
        .map(|n| format!("dev float line {n}\n"))
        .collect()
}

/// The stand-in's first lines, then a long line and a long line of wide characters, each
/// wider than any float, so that a check sees them wrap inside it (ADR 0193).
fn dev_first_lines() -> String {
    let ascii = "the quick brown fox jumps over the lazy dog ".repeat(8);
    let wide = "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}".repeat(30);
    format!(
        "{}dev float line long: {ascii}\ndev float line wide: {wide}\n",
        dev_lines(0)
    )
}

fn dev_buffer_float(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let editor = &mut *ctx.editor;
    // While it shows, more comes at its end.
    let shown = editor
        .buffer_float()
        .filter(|&id| editor.buffer(id).is_some_and(|b| b.name() == DEV_FLOAT));
    if let Some(id) = shown {
        let held = editor
            .buffer(id)
            .map(|b| b.text().to_string())
            .unwrap_or_default();
        let start = held.lines().count();
        editor.set_internal_text(id, &format!("{held}{}", dev_lines(start)));
        ctx.request_redraw();
        return Ok(());
    }
    let id = editor.add_internal_buffer(DEV_FLOAT, Mode::Fundamental);
    // As the floats of prose do, its long lines wrap at the float's width (ADR 0193).
    editor.set_wraps(id, true);
    // As jejeje's results, written once it shows, so that it follows them; with an argument as
    // enghi's list, written first, its cursor at the top.
    let (place, before) = if args.raw().is_some() {
        (FloatPlace::CompletionPlace { rows: 28 }, true)
    } else {
        let place = FloatPlace::Centred {
            columns: Bound {
                max: 100,
                share: Percent::new(75),
                least: 0,
            },
            rows: Bound {
                max: 30,
                share: Percent::new(60),
                least: 0,
            },
        };
        (place, false)
    };
    if before {
        editor.set_internal_text(id, &dev_first_lines());
    }
    editor
        .open_buffer_float(id, place)
        .map_err(|why| CommandError::new(why.to_string()))?;
    if !before {
        editor.set_internal_text(id, &dev_first_lines());
    }
    ctx.request_redraw();
    Ok(())
}

fn dev_read_passphrase(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.answer().is_none() {
        return Err(CommandError::new("No passphrase was read"));
    }
    ctx.editor.message("Read a passphrase");
    Ok(())
}

fn dev_stall(_: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let millis = u64::try_from(args.count()).unwrap_or(0);
    std::thread::sleep(Duration::from_millis(millis).min(LONGEST_STALL));
    Ok(())
}

fn dev_panic(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    panic!("a deliberate panic: {}", ctx.editor.current().1.text());
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, ExecuteError};

    use crate::commands::registry;
    use crate::commands::tests::editor;

    #[test]
    fn dev_panic_panics_at_the_command_boundary_and_the_error_quotes_nothing() {
        let mut editor = editor("text");
        let registry = registry();
        let id = registry.lookup("dev-panic").unwrap();
        let mut ctx = Ctx::new(&mut editor);
        let error = registry.execute(id, &mut ctx, Args::NONE).unwrap_err();
        assert_eq!(
            error,
            ExecuteError::Panicked {
                command: "dev-panic"
            }
        );
    }

    #[test]
    fn dev_buffer_float_s_stand_in_wraps_as_the_floats_of_prose_do() {
        let mut editor = editor("text");
        let registry = registry();
        let id = registry.lookup("dev-buffer-float").unwrap();
        let mut ctx = Ctx::new(&mut editor);
        registry.execute(id, &mut ctx, Args::NONE).unwrap();
        let shown = editor.buffer_float().unwrap();
        assert!(editor.buffer(shown).unwrap().wraps());
    }
}
