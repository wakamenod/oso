//! A PDF's occur list (ADR 0231, step 6c), as pdf-tools' `pdf-occur`: `M-s o` in pdf-view-mode
//! reads a regexp, or with a prefix argument a string, and lists each line of the PDF's text
//! with a match in `*PDF-Occur*`, after its page; `M-s o` in a search's prompt lists the
//! search's string. In the list, `RET` shows a line's match in the PDF's window and selects it,
//! `C-o` and `SPC` show it and stay, and `g` lists again.
//!
//! Must not depend on: the view helper or its client, or `bindings`; a command asks the host,
//! which keeps the list, through the editor.
//!
//! - Reading the pattern and searching are `Person`'s: a prompt read as it is typed, and the
//!   PDF's whole text gone through. Acting on the list is `Look`'s, as the outline's keys are.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Reach};
use oso_core::editor::{ImageChange, ImageRequest, OccurAct, PdfChange};

use super::pdfs::ask;

/// The command `RET` in the host's prompt of `M-s o` runs with the pattern read.
pub const PDF_OCCUR_ANSWER: &str = "pdf-occur-done";

/// The history of the patterns listed, which `M-p` walks in `M-s o`'s prompt.
pub const PDF_OCCUR_HISTORY: &str = "pdf-occur";

/// A command that acts on the occur list the selected window shows.
const fn in_list(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Look,
        run,
        state: None,
    }
}

/// The occur list's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "pdf-occur",
        doc: "List each line of the PDF's text that matches a regexp, read in a prompt, in *PDF-Occur*, after its page.\n\nWith a prefix argument, a string is read and matched as it is. The prompt offers the last pattern, which RET with nothing typed takes. Case is ignored unless the pattern has an upper-case letter. The regexp is the regex crate's, much as Emacs's. The pages are searched one at a time while the list shows how many are left. In the list, RET shows a line's match in the PDF's window and selects it, C-o and SPC show it and stay, and g lists again. Only the text the PDF has is searched, not that of scanned pages.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: read,
        state: None,
    },
    Command {
        name: PDF_OCCUR_ANSWER,
        doc: "List each line of the PDF's text that matches the pattern read, as pdf-occur does with what its prompt read.\n\nRun by itself, it reads a regexp; an empty one stands for the last pattern listed.",
        args: ArgSpec::Text {
            prompt: "List lines matching regexp: ",
            history: PDF_OCCUR_HISTORY,
        },
        reach: Reach::Person,
        run: start,
        state: None,
    },
    Command {
        name: "pdf-isearch-occur",
        doc: "End the PDF's search under way where it is, and list each line its string matches, as pdf-occur does.\n\nM-s o in pdf-isearch-forward's prompt.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: from_search,
        state: None,
    },
    in_list(
        "pdf-occur-goto-occurrence",
        "Show the match of the occur list's line at point in the PDF's window, marked, and select that window.",
        |ctx, _| on_list(ctx, OccurAct::Goto),
    ),
    in_list(
        "pdf-occur-view-occurrence",
        "Show the match of the occur list's line at point in the PDF's window, marked, staying in the list.",
        |ctx, _| on_list(ctx, OccurAct::View),
    ),
    in_list(
        "pdf-occur-revert-buffer",
        "List the lines that match the occur list's pattern again.",
        |ctx, _| on_list(ctx, OccurAct::Again),
    ),
];

fn read(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let literal = args.raw().is_some();
    ask(ctx, PdfChange::Occur(OccurAct::Read { literal }))
}

fn start(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let pattern = ctx.answer().unwrap_or_default().to_owned();
    beneath(ctx, OccurAct::Start { pattern })
}

/// `M-s o` in a search's prompt: the list first, then the prompt ends as `RET` ends it, so that
/// the host lists the string before the search's end lets it go.
fn from_search(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    beneath(ctx, OccurAct::FromSearch)?;
    if ctx.editor.prompt().is_some() {
        ctx.editor
            .submit_prompt()
            .map_err(|error| CommandError::new(error.to_string()))?;
    }
    Ok(())
}

/// Asks the host for `act` in the window beneath the prompt, which shows the PDF, or says it
/// shows none.
fn beneath(ctx: &mut Ctx<'_>, act: OccurAct) -> Result<(), CommandError> {
    let (window, _) = ctx.editor.tiled();
    let id = window.id();
    let buffer = window.buffer();
    if !ctx
        .editor
        .buffer(buffer)
        .is_some_and(|shown| shown.is_pdf())
    {
        return Err(CommandError::new("Not a PDF shown in pdf-view-mode"));
    }
    let change = ImageChange::Pdf(PdfChange::Occur(act));
    ctx.editor.request_image(ImageRequest {
        window: id,
        buffer,
        change,
    });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host for `act` on the occur list the selected window shows, or says it shows none.
fn on_list(ctx: &mut Ctx<'_>, act: OccurAct) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::PdfOccur {
        return Err(CommandError::new("Not in a PDF's occur list"));
    }
    let request = ImageRequest {
        window: window.id(),
        buffer: window.buffer(),
        change: ImageChange::Pdf(PdfChange::Occur(act)),
    };
    ctx.editor.request_image(request);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
