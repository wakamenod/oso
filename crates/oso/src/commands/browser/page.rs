//! A page's own commands (ADR 0206, B3a), on the letter keys oso takes from a page while its
//! focus is outside a field one types in, as eww and Vimium name them (Q11): `g` loads it
//! again, `l` and `r` go back and forward, `w` copies its address, and `C-q` sends the next key
//! to it as it is; `o` reads an address for it, and `O` one for a new page (B4a). Link hints
//! and opening a page in Brave are B4's: their keys say so until then. Each is `Person`: it
//! acts on a page, which agents never get.
//!
//! Must not depend on: CEF or the host's pages; a command asks the host through the editor.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

use super::{ADDRESS_HISTORY, typed};

/// The command the host's address prompt for a page runs with what was typed.
pub const GO_ANSWER: &str = "browser-go-address";

/// The keys of a page buffer, above the global ones. The letters are oso's only while the
/// page's focus is outside a field; `C-q` always is.
pub const KEYS: &[(&str, &str)] = &[
    ("f", "browser-link-hints"),
    ("F", "browser-link-hints-new-page"),
    ("l", "browser-back"),
    ("r", "browser-forward"),
    ("g", "browser-reload"),
    ("&", "browser-open-in-brave"),
    ("w", "browser-copy-address"),
    ("o", "browser-go"),
    ("O", "browser-open"),
    ("C-q", "browser-quote-key"),
];

/// A page buffer's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-reload",
        doc: "Load the selected web page again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: reload,
        state: None,
    },
    Command {
        name: "browser-back",
        doc: "Go back to the page before in the selected web page's history.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: back,
        state: None,
    },
    Command {
        name: "browser-forward",
        doc: "Go forward in the selected web page's history, after browser-back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: forward,
        state: None,
    },
    Command {
        name: "browser-go",
        doc: "Open an address, or words to search for, in the selected web page, as browser-open reads them.\n\nReads them with the browser's history as its completion; M-n gives the address the page shows.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: go,
        state: None,
    },
    Command {
        name: GO_ANSWER,
        doc: "Open what browser-go read, an address or words to search for, in the selected web page.\n\nbrowser-go reads it with the history as its completion; run by itself, this reads it with none.",
        args: ArgSpec::Text {
            prompt: "Go to URL or search: ",
            history: ADDRESS_HISTORY,
        },
        reach: Reach::Person,
        run: go_typed,
        state: None,
    },
    Command {
        name: "browser-stop",
        doc: "Stop loading the selected web page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: stop,
        state: None,
    },
    Command {
        name: "browser-copy-address",
        doc: "Copy the address the selected web page shows, to the kill ring and the clipboard.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_address,
        state: None,
    },
    Command {
        name: "browser-quote-key",
        doc: "Send the next key to the selected web page as it is, though oso keeps it, as C-x or f outside a field.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quote_key,
        state: None,
    },
    Command {
        name: "browser-link-hints",
        doc: "Label the links and fields in view, to follow one by typing its label. Not built yet: it comes in B4.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: link_hints,
        state: None,
    },
    Command {
        name: "browser-link-hints-new-page",
        doc: "Label the links in view, to open one in a new page by typing its label. Not built yet: it comes in B4.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: link_hints,
        state: None,
    },
    Command {
        name: "browser-open-in-brave",
        doc: "Open the selected web page's address in Brave. Not built yet: it comes in B4.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open_in_brave,
        state: None,
    },
];

/// The selected window's buffer, if it is a page's.
fn selected_page(ctx: &Ctx<'_>) -> Result<BufferId, CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.is_page() {
        Ok(window.buffer())
    } else {
        Err(CommandError::new("Not a web page"))
    }
}

/// Asks the host for `request` on the selected page.
fn ask(ctx: &mut Ctx<'_>, request: fn(BufferId) -> BrowserRequest) -> Result<(), CommandError> {
    let page = selected_page(ctx)?;
    ctx.editor.request_browser(request(page));
    ctx.request_redraw();
    Ok(())
}

fn reload(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::Reload)
}

fn back(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::Back)
}

fn forward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::Forward)
}

fn go(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let page = selected_page(ctx)?;
    ctx.editor
        .request_browser(BrowserRequest::AddressPrompt { page: Some(page) });
    ctx.request_redraw();
    Ok(())
}

fn go_typed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let page = selected_page(ctx)?;
    let typed = typed(ctx)?.to_owned();
    ctx.editor
        .request_browser(BrowserRequest::Go { page, typed });
    ctx.request_redraw();
    Ok(())
}

fn stop(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::Stop)
}

fn copy_address(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::CopyAddress)
}

fn quote_key(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    selected_page(ctx)?;
    ctx.editor.request_browser(BrowserRequest::QuoteNext);
    ctx.editor.echo("C-q: the next key goes to the page");
    ctx.request_redraw();
    Ok(())
}

fn link_hints(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    selected_page(ctx)?;
    Err(CommandError::new(
        "Link hints are not built yet: they come in B4",
    ))
}

fn open_in_brave(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    selected_page(ctx)?;
    Err(CommandError::new(
        "Opening a page in Brave is not built yet: it comes in B4",
    ))
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    #[test]
    fn a_page_s_commands_ask_the_host_for_the_selected_page_only() {
        let mut editor = editor("text");
        for name in [
            "browser-reload",
            "browser-copy-address",
            "browser-quote-key",
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert!(result.is_err(), "{name} outside a page");
        }
        assert!(editor.take_browser_requests().is_empty());
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, asked) in [
            ("browser-reload", BrowserRequest::Reload(page)),
            ("browser-back", BrowserRequest::Back(page)),
            ("browser-forward", BrowserRequest::Forward(page)),
            ("browser-copy-address", BrowserRequest::CopyAddress(page)),
            ("browser-stop", BrowserRequest::Stop(page)),
            (
                "browser-go",
                BrowserRequest::AddressPrompt { page: Some(page) },
            ),
            ("browser-quote-key", BrowserRequest::QuoteNext),
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(editor.take_browser_requests(), [asked], "{name}");
        }
        for name in [
            "browser-link-hints",
            "browser-link-hints-new-page",
            "browser-open-in-brave",
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains("comes in B4") || error.contains("come in B4"),
                "{error}"
            );
        }
        assert!(editor.take_browser_requests().is_empty());
    }
}
