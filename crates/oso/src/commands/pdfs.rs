//! pdf-view-mode's commands (ADR 0231, step 5b-2): going to the next, previous, first, last or a
//! numbered page of the PDF the selected window shows, zooming it and fitting it to the window,
//! as pdf-tools' pdf-view-mode does; and scrolling it on to the next or the previous page at its
//! edge, and turning its pages (step 5c); and walking the window's history of pages, as
//! `pdf-history-minor-mode` does, and keeping its place in a register of the buffer's and
//! showing it again (step 5c-2). Each asks the host, which keeps each window's view of a
//! PDF and knows its page count, so says at an edge that there is no such page.
//!
//! Must not depend on: the view helper or its client, or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Prefix, Reach};
use oso_core::editor::{ImageChange, ImageRequest, PdfChange};

use super::images::screen_or_lines;

/// The prompt history of `M-g g`.
const PAGE_HISTORY: &str = "pdf-page";

/// How much `+` and `-` zoom, as pdf-tools' `pdf-view-resize-factor`.
const RESIZE_FACTOR: f64 = 1.1;

/// A view command that takes nothing.
const fn view(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Look,
        run,
        state: None,
    }
}

/// A view command that takes a count.
const fn counted(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        args: ArgSpec::Count,
        ..view(name, doc, run)
    }
}

/// pdf-view-mode's commands.
pub const COMMANDS: &[Command] = &[
    counted(
        "pdf-view-next-page-command",
        "Show the PDF's next page.\n\nWith a numeric argument N, the page N after this one, or before it if N is negative. Past the last or the first page it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::Next(signed(args))),
    ),
    counted(
        "pdf-view-previous-page-command",
        "Show the PDF's previous page.\n\nWith a numeric argument N, the page N before this one, or after it if N is negative. Past the first or the last page it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::Next(signed(args).saturating_neg())),
    ),
    view(
        "pdf-view-first-page",
        "Show the PDF's first page.",
        |ctx, _| ask(ctx, PdfChange::First),
    ),
    view(
        "pdf-view-last-page",
        "Show the PDF's last page.",
        |ctx, _| ask(ctx, PdfChange::Last),
    ),
    Command {
        name: "pdf-view-goto-page",
        doc: "Show the PDF's page of a number read in a prompt, or given as a numeric argument, counted from 1.",
        args: ArgSpec::Number {
            prompt: "Goto page: ",
            history: PAGE_HISTORY,
        },
        reach: Reach::Look,
        run: goto_page,
        state: None,
    },
    view(
        "pdf-view-enlarge",
        "Show the PDF's page 10% larger.\n\nThe page is then shown at that scale, whatever the window's size.",
        |ctx, _| ask(ctx, PdfChange::Zoom(RESIZE_FACTOR)),
    ),
    view(
        "pdf-view-shrink",
        "Show the PDF's page 10% smaller.\n\nThe page is then shown at that scale, whatever the window's size.",
        |ctx, _| ask(ctx, PdfChange::Zoom(1.0 / RESIZE_FACTOR)),
    ),
    view(
        "pdf-view-scale-reset",
        "Show the PDF's page as it first showed: the whole page, as large as the window takes.",
        |ctx, _| ask(ctx, PdfChange::Reset),
    ),
    view(
        "pdf-view-fit-page-to-window",
        "Show the whole of the PDF's page, as large as the window takes, larger or smaller.",
        |ctx, _| ask(ctx, PdfChange::FitPage),
    ),
    view(
        "pdf-view-fit-width-to-window",
        "Show the PDF's page as wide as the window, larger or smaller.",
        |ctx, _| ask(ctx, PdfChange::FitWidth),
    ),
    view(
        "pdf-view-fit-height-to-window",
        "Show the PDF's page as tall as the window, larger or smaller.",
        |ctx, _| ask(ctx, PdfChange::FitHeight),
    ),
    counted(
        "pdf-view-scroll-up-or-next-page",
        "Scroll the PDF's page up by a window less two lines, or at its bottom show the next page from its top.\n\nWith a numeric argument N, by N lines (down if N is negative), and with `M--` alone a window down. Past the last page it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::ScrollOrPage(screen_or_lines(args, 1))),
    ),
    counted(
        "pdf-view-scroll-down-or-previous-page",
        "Scroll the PDF's page down by a window less two lines, or at its top show the previous page from its bottom.\n\nWith a numeric argument N, by N lines (up if N is negative), and with `M--` alone a window up. Past the first page it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::ScrollOrPage(screen_or_lines(args, -1))),
    ),
    counted(
        "pdf-view-next-line-or-next-page",
        "Scroll the PDF's page up by a line, or at its bottom show the next page from its top.\n\nWith a numeric argument N, by N lines, down if N is negative. Past the last page it stays.",
        |ctx, args| ask(ctx, PdfChange::LineOrPage(signed(args))),
    ),
    counted(
        "pdf-view-previous-line-or-previous-page",
        "Scroll the PDF's page down by a line, or at its top show the previous page from its bottom.\n\nWith a numeric argument N, by N lines, up if N is negative. Past the first page it stays.",
        |ctx, args| ask(ctx, PdfChange::LineOrPage(signed(args).saturating_neg())),
    ),
    counted(
        "pdf-view-rotate",
        "Turn the PDF's pages a quarter clockwise, in every window that shows it.\n\nWith a prefix argument, a quarter anticlockwise.",
        |ctx, args| {
            ask(
                ctx,
                PdfChange::Rotate(if args.raw().is_some() { -1 } else { 1 }),
            )
        },
    ),
    counted(
        "pdf-history-backward",
        "Show the page shown before in this window's history of pages.\n\nWith a numeric argument N, N pages back, or forward if N is negative. Past the oldest it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::Back(signed(args))),
    ),
    counted(
        "pdf-history-forward",
        "Show the page shown after in this window's history of pages, once gone back.\n\nWith a numeric argument N, N pages forward, or back if N is negative. Past the newest it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::Back(signed(args).saturating_neg())),
    ),
    register(
        "pdf-view-position-to-register",
        "Keep the PDF's page shown, its fit and its scroll in a register, read as one character.\n\nEach PDF buffer has registers of its own, kept until oso exits.",
        "Position to register: ",
        |ctx, _| {
            let name = register_name(ctx)?;
            ask(ctx, PdfChange::ToRegister(name))
        },
    ),
    register(
        "pdf-view-jump-to-register",
        "Show the page, the fit and the scroll kept in the PDF buffer's register, read as one character.",
        "Jump to register: ",
        |ctx, _| {
            let name = register_name(ctx)?;
            ask(ctx, PdfChange::JumpToRegister(name))
        },
    ),
];

/// A view command that reads a register's name in a prompt that says `prompt`.
const fn register(
    name: &'static str,
    doc: &'static str,
    prompt: &'static str,
    run: CommandFn,
) -> Command {
    Command {
        args: ArgSpec::CountAndChar { prompt },
        ..view(name, doc, run)
    }
}

/// The register's name the prompt read.
fn register_name(ctx: &Ctx<'_>) -> Result<char, CommandError> {
    ctx.char_answer()
        .ok_or_else(|| CommandError::new("No register given"))
}

/// Asks the host for `change` to the selected window's view of its PDF, or says it shows none.
pub(super) fn ask(ctx: &mut Ctx<'_>, change: PdfChange) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if !buffer.is_pdf() {
        return Err(CommandError::new("Not a PDF shown in pdf-view-mode"));
    }
    let request = ImageRequest {
        window: window.id(),
        buffer: window.buffer(),
        change: ImageChange::Pdf(change),
    };
    ctx.editor.request_image(request);
    ctx.request_redraw();
    Ok(())
}

/// The number `args` give, negative too, 1 with none, as Emacs's `p` reads one.
fn signed(args: Args) -> i64 {
    let value = args.raw().map_or(1, Prefix::value);
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn goto_page(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let page = ctx
        .number()
        .ok_or_else(|| CommandError::new("No page number given"))?;
    ask(ctx, PdfChange::Goto(page))
}

#[cfg(test)]
mod tests;
