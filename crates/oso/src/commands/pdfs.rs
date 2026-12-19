//! pdf-view-mode's commands (ADR 0231, step 5b-2): going to the next, previous, first, last or a
//! numbered page of the PDF the selected window shows, zooming it and fitting it to the window,
//! as pdf-tools' pdf-view-mode does; and scrolling it on to the next or the previous page at its
//! edge, and turning its pages (step 5c); and walking the window's history of pages, as
//! `pdf-history-minor-mode` does, and keeping its place in a register of the buffer's and
//! showing it again (step 5c-2); and its outline, in a buffer of its own whose keys show an
//! entry's page, as `pdf-outline` does, and going to a page by its label (step 5d); and opening
//! its file in the system's viewer where oso does not show it (ADR 0249); and colouring its
//! pages again, dark or in the theme's colours, as pdf-tools' midnight and themed modes do (step
//! 5e-2). Each asks
//! the host, which keeps each window's view of a PDF and knows its page count, so says at an
//! edge that there is no such page.
//!
//! Must not depend on: the view helper or its client, or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Prefix, Reach};
use oso_core::editor::{ImageChange, ImageRequest, OutlineAct, PdfChange, Recolour};

use super::images::screen_or_lines;

/// The prompt history of `M-g g`.
const PAGE_HISTORY: &str = "pdf-page";

/// The host's list of the selected PDF's page labels, which `M-g l` completes.
pub const PDF_LABELS: &str = "pdf-labels";

/// The prompt history of `M-g l`.
const LABEL_HISTORY: &str = "pdf-label";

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
        "Scroll the PDF's page up by a window less two lines, or at its bottom show the next page from its top.\n\nWith a numeric argument N, by N lines (down if N is negative), and with `C-u -` alone a window down. Past the last page it stays and says so.",
        |ctx, args| ask(ctx, PdfChange::ScrollOrPage(screen_or_lines(args, 1))),
    ),
    counted(
        "pdf-view-scroll-down-or-previous-page",
        "Scroll the PDF's page down by a window less two lines, or at its top show the previous page from its bottom.\n\nWith a numeric argument N, by N lines (up if N is negative), and with `C-u -` alone a window up. Past the first page it stays and says so.",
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
    Command {
        name: "pdf-view-goto-label",
        doc: "Show the PDF's page of a label read in a prompt, which completes the PDF's page labels.\n\nA page's label is what the PDF names it, such as `iv`, or its number from 1 where it names none. Of pages with the same label, the first.",
        args: ArgSpec::Listed {
            list: PDF_LABELS,
            prompt: "Goto label: ",
            history: LABEL_HISTORY,
        },
        reach: Reach::Look,
        run: goto_label,
        state: None,
    },
    counted(
        "pdf-outline",
        "Show the PDF's outline in a buffer of its own in another window, and select it.\n\nWith a prefix argument, show it but stay in the PDF's window. In the outline, RET shows an entry's page and selects the PDF's window, M-RET does too and quits the outline, SPC shows the page and stays, and `.` goes to the entry of the page shown.",
        |ctx, args| {
            let select = args.raw().is_none();
            ask(ctx, PdfChange::Outline(OutlineAct::Show { select }))
        },
    ),
    view(
        "pdf-outline-follow-link",
        "Show the page of the outline's entry at point in the PDF's window, and select that window.",
        |ctx, _| in_outline(ctx, OutlineAct::Follow),
    ),
    view(
        "pdf-outline-follow-link-and-quit",
        "Show the page of the outline's entry at point in the PDF's window, select it, and quit the outline's window.",
        |ctx, _| in_outline(ctx, OutlineAct::FollowAndQuit),
    ),
    view(
        "pdf-outline-display-link",
        "Show the page of the outline's entry at point in the PDF's window, staying in the outline.",
        |ctx, _| in_outline(ctx, OutlineAct::Display),
    ),
    view(
        "pdf-outline-select-pdf-window",
        "Select the window of the PDF the outline lists, showing it in another window if none does.",
        |ctx, _| in_outline(ctx, OutlineAct::SelectPdf),
    ),
    view(
        "pdf-outline-move-to-current-page",
        "Move to the outline's entry of the page its PDF shows: the first entry of that page or one after it.",
        |ctx, _| in_outline(ctx, OutlineAct::ToCurrentPage),
    ),
    view(
        "pdf-outline-quit-and-kill",
        "Quit the outline's window and kill its buffer, selecting the PDF's window if one shows it.",
        |ctx, _| in_outline(ctx, OutlineAct::QuitAndKill),
    ),
    view(
        "pdf-view-midnight-minor-mode",
        "Show the PDF's pages dark, for reading at night, or as they are if they show so.\n\n\
         Each colour keeps its hue and has its lightness turned round between `#839496` and \
         `#002b36`, pdf-tools' midnight colours: white paper shows dark and black ink light. It \
         turns themed mode off, and is the buffer's, in every window that shows it.",
        |ctx, _| ask(ctx, PdfChange::Recolour(Recolour::Midnight)),
    ),
    view(
        "pdf-view-themed-minor-mode",
        "Show the PDF's pages in the theme's text colours, or as they are if they show so.\n\n\
         Each colour takes its place between the theme's foreground and background by its \
         lightness, losing its hue, and follows a change of theme. It turns midnight mode off, \
         and is the buffer's, in every window that shows it.",
        |ctx, _| ask(ctx, PdfChange::Recolour(Recolour::Themed)),
    ),
    Command {
        name: "pdf-view-open-externally",
        doc: "Open the PDF's file in the system's viewer, where oso does not show PDFs: on Linux and Windows.\n\n\
              Only a regular file whose name ends in `.pdf`, a link followed to where it leads. \
              On macOS, where oso shows the PDF, it opens nothing and says so.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, PdfChange::OpenExternally),
        state: None,
    },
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

/// `M-g l`: the first page whose label the prompt read, as the host listed them with their
/// pages from 1.
fn goto_label(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let label = ctx.answer().unwrap_or_default();
    let listed = ctx.editor.listed_candidates(PDF_LABELS);
    // Every page has a label, or its number: none listed is none read yet.
    if listed.is_empty() {
        return Err(CommandError::new(
            "The PDF's page labels are not read yet: try again",
        ));
    }
    let page = listed
        .iter()
        .find(|candidate| candidate.text() == label)
        .and_then(|candidate| candidate.annotation().parse::<i64>().ok())
        .ok_or_else(|| CommandError::new(format!("No such label: {label}")))?;
    ask(ctx, PdfChange::Goto(page))
}

/// Asks the host for `act` on the outline the selected window shows, or says it shows none.
fn in_outline(ctx: &mut Ctx<'_>, act: OutlineAct) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::PdfOutline {
        return Err(CommandError::new("Not in a PDF's outline"));
    }
    let request = ImageRequest {
        window: window.id(),
        buffer: window.buffer(),
        change: ImageChange::Pdf(PdfChange::Outline(act)),
    };
    ctx.editor.request_image(request);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
