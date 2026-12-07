//! A PDF's search (ADR 0231, step 6b), as pdf-tools' isearch: `C-s` and `C-r` in pdf-view-mode
//! search the PDF's pages' texts for a string as it is typed, forward and backward; in their
//! prompt, `C-s` and `C-r` go to the next match and the one before, or with nothing typed take
//! the last string searched for, and `RET` ends the search where it is. Each is `Person`: it
//! reads a prompt as it is typed, which agents never answer.
//!
//! Must not depend on: the view helper or its client, or `bindings`; a command asks the host,
//! which keeps the search, through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{ImageChange, ImageRequest, PdfChange, PdfSearch};

use super::pdfs::ask;

/// The command `RET` in the host's prompt of a PDF's search runs with what was typed.
pub const PDF_SEARCH_ANSWER: &str = "pdf-isearch-done";

/// The history of the strings searched for in PDFs, which `M-p` walks in the search's prompt.
pub const PDF_SEARCH_HISTORY: &str = "pdf-isearch";

/// The keys of a PDF's search's prompt, above the minibuffer's: the next match and the one
/// before, or with nothing typed, the last string searched for; and the lines the string
/// matches listed (step 6c).
pub const PDF_SEARCH_KEYS: &[(&str, &str)] = &[
    ("C-s", "pdf-isearch-repeat-forward"),
    ("C-r", "pdf-isearch-repeat-backward"),
    ("M-s o", "pdf-isearch-occur"),
];

/// A PDF's search's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "pdf-isearch-forward",
        doc: "Search the PDF in the selected window for a string as it is typed, as isearch searches a buffer.\n\nThe page shows the match nearest the window's top left, marked apart from the others on it; past the page's last match, the search goes on to the next page that has one. Romaji also finds its kana and, with a migemo dictionary, its words, as isearch does with migemo on; case is ignored unless an upper-case letter is typed, and a space matches any run of white space. C-s goes to the next match and C-r to the one before, or with nothing typed, they search for the last string. Past the last match the search fails, and C-s again goes round from the first page. RET ends the search there, and C-g ends it as the window was. Only the text the PDF has is searched, not that of scanned pages.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: search_forward,
        state: None,
    },
    Command {
        name: "pdf-isearch-backward",
        doc: "Search the PDF in the selected window backward for a string as it is typed, from the last match before the window's bottom right, as pdf-isearch-forward does forward.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: search_backward,
        state: None,
    },
    Command {
        name: "pdf-isearch-repeat-forward",
        doc: "Go to the next match of the PDF's search under way, or with nothing typed, search for the last string.\n\nC-s in pdf-isearch-forward's prompt; once the search failed past the last match, it goes round from the first page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: repeat_forward,
        state: None,
    },
    Command {
        name: "pdf-isearch-repeat-backward",
        doc: "Go to the match before of the PDF's search under way, or with nothing typed, search for the last string.\n\nC-r in pdf-isearch-forward's prompt; once the search failed before the first match, it goes round from the last page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: repeat_backward,
        state: None,
    },
    Command {
        name: PDF_SEARCH_ANSWER,
        doc: "End the PDF's search under way where it is, as RET in pdf-isearch-forward's prompt does; the page it began on stays in the window's history.\n\nRun by itself, with no search under way, it does nothing.",
        args: ArgSpec::Text {
            prompt: "I-search: ",
            history: PDF_SEARCH_HISTORY,
        },
        reach: Reach::Person,
        run: done,
        state: None,
    },
];

fn search_forward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, PdfChange::Search(PdfSearch::Start { backward: false }))
}

fn search_backward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, PdfChange::Search(PdfSearch::Start { backward: true }))
}

/// Asks the host for `search` of the search under way, in the PDF's window beneath its prompt.
fn ask_beneath(ctx: &mut Ctx<'_>, search: PdfSearch) {
    let (window, _) = ctx.editor.tiled();
    let request = ImageRequest {
        window: window.id(),
        buffer: window.buffer(),
        change: ImageChange::Pdf(PdfChange::Search(search)),
    };
    ctx.editor.request_image(request);
    ctx.request_redraw();
}

/// `C-s` or `C-r` in the search's prompt: the last string with nothing typed, as isearch takes
/// it, else the next match that way.
fn repeat(ctx: &mut Ctx<'_>, backward: bool) -> Result<(), CommandError> {
    let empty = ctx.editor.prompt().is_some_and(|prompt| {
        (ctx.editor.buffer(prompt.buffer())).is_some_and(|buffer| buffer.text().is_empty())
    });
    if empty {
        if ctx.editor.walk_history(true).is_err() {
            ctx.editor.prompt_says("No string was searched for before");
        }
        ctx.request_redraw();
    } else {
        ask_beneath(ctx, PdfSearch::Step { backward });
    }
    Ok(())
}

fn repeat_forward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    repeat(ctx, false)
}

fn repeat_backward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    repeat(ctx, true)
}

fn done(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask_beneath(ctx, PdfSearch::Done);
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::command::{Args, Reach};
    use oso_core::editor::{ImageChange, ImageRequest, PdfChange, PdfSearch};
    use oso_core::minibuffer::Kind;

    use super::{COMMANDS, PDF_SEARCH_ANSWER, PDF_SEARCH_HISTORY};
    use crate::commands::tests::{editor, run};

    fn searches(requests: Vec<ImageRequest>) -> Vec<PdfSearch> {
        requests
            .into_iter()
            .filter_map(|request| match request.change {
                ImageChange::Pdf(PdfChange::Search(search)) => Some(search),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_is_a_person_s() {
        assert!(
            COMMANDS
                .iter()
                .all(|command| command.reach == Reach::Person)
        );
    }

    #[test]
    fn a_search_starts_in_a_pdf_and_its_prompt_s_keys_step_take_the_last_string_or_end_it() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "pdf-isearch-forward", Args::NONE);
        assert!(result.is_err(), "outside a PDF");
        assert!(editor.take_image_requests().is_empty());
        // A buffer of no file in pdf-view-mode: one being opened counts as secret until its
        // path is resolved, and a prompt over it walks no history.
        let mut buffer = Buffer::from_text("a.pdf", "");
        assert!(buffer.set_mode(Mode::Pdf));
        let pdf = editor.add_buffer(buffer);
        editor.show(pdf);
        for (name, backward) in [
            ("pdf-isearch-forward", false),
            ("pdf-isearch-backward", true),
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(
                searches(editor.take_image_requests()),
                [PdfSearch::Start { backward }],
                "{name}"
            );
        }
        // With nothing typed, C-s takes the last string, as isearch does.
        editor.carry_history(PDF_SEARCH_HISTORY, ["needle".to_owned()]);
        let kind = Kind::Text {
            history: Some(PDF_SEARCH_HISTORY),
        };
        editor.open_prompt("I-search: ", kind).unwrap();
        let (result, _) = run(&mut editor, "pdf-isearch-repeat-forward", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_image_requests().is_empty());
        let buffer = editor.prompt().map(|p| p.buffer()).unwrap();
        let typed = editor.buffer(buffer).map(|b| b.text().to_string());
        assert_eq!(typed.as_deref(), Some("needle"));
        // Then C-s and C-r step, in the PDF's window beneath the prompt.
        for (name, backward) in [
            ("pdf-isearch-repeat-forward", false),
            ("pdf-isearch-repeat-backward", true),
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            let requests = editor.take_image_requests();
            assert!(requests.iter().all(|request| request.buffer == pdf));
            assert_eq!(searches(requests), [PdfSearch::Step { backward }]);
        }
        let (result, _) = run(&mut editor, PDF_SEARCH_ANSWER, Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(searches(editor.take_image_requests()), [PdfSearch::Done]);
    }
}
