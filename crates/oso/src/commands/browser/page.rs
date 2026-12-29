//! A page's own commands (ADR 0206, B3a), on the letter keys oso takes from a page while its
//! focus is outside a field one types in, as Vimium names them (Q11, and "Vimium's keys"): `j`
//! and `k` scroll a step down and up, `d` and `u` half the view, `g g` to the top and `G` to the
//! bottom; `H` and `L` go back and forward, `r` loads it again, `w` copies its address, and
//! `C-q` sends the next key to it as it is; `o` reads an address for it, and `O` one for a new
//! page (B4a). `f` and `F` label its links for link hints (B4b), whose own keys follow while
//! they are up. `t` reads its text into a buffer of its own (B4c), whose `RET` follows a link
//! mark. `&` opens it in Brave (B4f). `a` lends the page to an agent, or ends its loan (B6c).
//! `D` bookmarks it (ADR 0253, whose commands are in [`super::bookmarks`]). `C-+` (and `C-=`),
//! `C--` and `C-0` zoom it in, out and back to 100%, in a field too (ADR 0313, whose commands
//! are in [`super::zoom`]).
//! `/` and `C-s` find a string in it as it is typed, `C-r` backward, `C-s` and `C-r` in a field
//! too ("Find in a page", whose commands are in [`super::find`]).
//! The Edit menu's items have the Mac's keys, Command being Meta, in a field or not: `M-c`
//! copies, `M-v` pastes, `M-a` selects all, `M-z` undoes and `M-Z` redoes; `C-w` cuts, as `M-x`
//! is oso's. Each is `Person`: it acts on a page, which agents never get.
//!
//! Must not depend on: CEF or the host's pages; a command asks the host through the editor.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, PageEdit, PageScroll};

use super::{ADDRESS_HISTORY, typed};

/// The keys of link hints while they are up, in place of every other keymap; a key that types
/// a character runs [`HINT_TEXT`], and any other key ends them.
pub const HINT_KEYS: &[(&str, &str)] = &[
    ("DEL", "browser-hint-back"),
    ("C-g", "browser-hint-cancel"),
    ("ESC", "browser-hint-cancel"),
];

/// The keys of a web page's text (B4c), above the global ones.
pub const TEXT_KEYS: &[(&str, &str)] = &[("RET", "browser-page-text-follow")];

/// The command a typed character runs at link hints.
pub const HINT_TEXT: &str = "browser-hint-key";

/// The command the host's address prompt for a page runs with what was typed.
pub const GO_ANSWER: &str = "browser-go-address";

/// The command the host's prompt of which agent to lend a page to runs with the row chosen.
pub const LEND_ANSWER: &str = "browser-lend-to";

/// What that prompt says.
pub const LEND_PROMPT: &str = "Lend this page to: ";

/// The command `y` to the host's question whether to lend a page runs.
pub const LEND_YES: &str = "browser-lend-page-confirmed";

/// The keys of a page buffer, above the global ones. The letters and `/` are oso's only while
/// the page's focus is outside a field; `C-q`, `C-s`, `C-r` and the Edit menu's keys always are
/// (`dispatch::page`).
pub const KEYS: &[(&str, &str)] = &[
    ("f", "browser-link-hints"),
    ("F", "browser-link-hints-new-page"),
    ("j", "browser-scroll-down"),
    ("k", "browser-scroll-up"),
    ("d", "browser-scroll-half-down"),
    ("u", "browser-scroll-half-up"),
    ("g g", "browser-scroll-top"),
    ("G", "browser-scroll-bottom"),
    ("H", "browser-back"),
    ("L", "browser-forward"),
    ("r", "browser-reload"),
    ("&", "browser-open-in-brave"),
    ("w", "browser-copy-address"),
    ("o", "browser-go"),
    ("O", "browser-open"),
    ("t", "browser-page-text"),
    ("a", "browser-lend-page"),
    ("T", "browser-list-pages"),
    // The side's pages, in place of the toggles, on any page (ADR 0253).
    ("C-c t", "browser-list-pages"),
    ("D", "browser-bookmark-page"),
    ("J", "browser-downloads"),
    ("/", "browser-find"),
    ("C-s", "browser-find"),
    ("C-r", "browser-find-backward"),
    ("C-q", "browser-quote-key"),
    // Zoom, in a field or not (ADR 0313, "Zoom"; whose commands are in [`super::zoom`]).
    ("C-+", "browser-zoom-in"),
    ("C-=", "browser-zoom-in"),
    ("C--", "browser-zoom-out"),
    ("C-0", "browser-zoom-reset"),
    ("M-c", "browser-copy"),
    ("C-w", "browser-cut"),
    ("M-v", "browser-paste"),
    ("M-a", "browser-select-all"),
    ("M-z", "browser-undo"),
    ("M-Z", "browser-redo"),
    // The browser area's border, as the author's window hydra moves it (ADR 0234).
    ("C-H", "browser-area-wider"),
    ("C-L", "browser-area-narrower"),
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
        name: "browser-scroll-down",
        doc: "Scroll the selected web page down a step, about three lines, as Vimium's j does.\n\nWhat scrolls is what is under the middle of the page's view, as the mouse wheel would scroll it there: a part of the page that scrolls of its own, or the page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_down,
        state: None,
    },
    Command {
        name: "browser-scroll-up",
        doc: "Scroll the selected web page up a step, about three lines, as Vimium's k does.\n\nWhat scrolls is what is under the middle of the page's view, as for browser-scroll-down.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_up,
        state: None,
    },
    Command {
        name: "browser-scroll-half-down",
        doc: "Scroll the selected web page down by half its view's height, as Vimium's d does.\n\nWhat scrolls is what is under the middle of the page's view, as for browser-scroll-down.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_half_down,
        state: None,
    },
    Command {
        name: "browser-scroll-half-up",
        doc: "Scroll the selected web page up by half its view's height, as Vimium's u does.\n\nWhat scrolls is what is under the middle of the page's view, as for browser-scroll-down.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_half_up,
        state: None,
    },
    Command {
        name: "browser-scroll-top",
        doc: "Scroll the selected web page to its top, as Vimium's gg does.\n\nWhat scrolls is what is under the middle of the page's view, as for browser-scroll-down.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_top,
        state: None,
    },
    Command {
        name: "browser-scroll-bottom",
        doc: "Scroll the selected web page to its bottom, as Vimium's G does.\n\nWhat scrolls is what is under the middle of the page's view, as for browser-scroll-down.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: scroll_bottom,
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
        name: "browser-copy",
        doc: "Copy what is selected in the selected web page to the clipboard, as a browser's Edit menu does.\n\nNothing is copied from a password field. M-c, Command-C on a Mac, in a field or not. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy,
        state: None,
    },
    Command {
        name: "browser-cut",
        doc: "Cut what is selected in the selected web page's field to the clipboard, as a browser's Edit menu does.\n\nNothing is cut from a password field. C-w, as M-x, Command-X on a Mac, is oso's. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: cut,
        state: None,
    },
    Command {
        name: "browser-paste",
        doc: "Paste the clipboard's text into the selected web page's field, as a browser's Edit menu does.\n\nM-v, Command-V on a Mac, in a field or not. As in a browser, the page reads what is pasted, also outside a field. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: paste,
        state: None,
    },
    Command {
        name: "browser-select-all",
        doc: "Select all of the selected web page's field, or of the page outside a field, as a browser's Edit menu does.\n\nM-a, Command-A on a Mac. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: select_all,
        state: None,
    },
    Command {
        name: "browser-undo",
        doc: "Undo the last change in the selected web page's field, as a browser's Edit menu does.\n\nM-z, Command-Z on a Mac. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: undo,
        state: None,
    },
    Command {
        name: "browser-redo",
        doc: "Redo the change browser-undo undid in the selected web page's field, as a browser's Edit menu does.\n\nM-Z, Command-Shift-Z on a Mac. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: redo,
        state: None,
    },
    Command {
        name: "browser-link-hints",
        doc: "Label the links, buttons and fields of the selected web page in view, to follow one by typing its label.\n\nThe labels are upper-case letters on yellow. Typing narrows them; once one is left, a link or a button is clicked at its middle and a field gets the keyboard. DEL takes a letter back, and C-g or any other key takes the labels away. If the page moved the element since it was labelled, nothing is clicked.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: link_hints,
        state: None,
    },
    Command {
        name: "browser-link-hints-new-page",
        doc: "Label the links to web pages in view, to open one in a new page in the other window by typing its label.\n\nAs browser-link-hints, but only http and https links are labelled, and the one typed opens in a new web page buffer shown in the other window, which a frame with one window gets by splitting; the selected window stays on this page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: link_hints_new_page,
        state: None,
    },
    Command {
        name: "browser-page-text",
        doc: "Show the selected web page's text, as it shows, in its text buffer in the other window.\n\nThe buffer, *Page: TITLE*, is read-only and agents do not read it. Its links are marked [n] after their text and listed at its end; RET on a mark or a listed line opens that link in a new page. The text is cut at 4 MiB. Run again on the same page, it reads the page anew into the same buffer.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: page_text,
        state: None,
    },
    Command {
        name: "browser-page-text-follow",
        doc: "Open the link whose mark, [n] in a web page's text or its line in the list at its end, point is on, in a new web page buffer in the other window.\n\nOnly http and https links of at most 2 KiB open.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: page_text_follow,
        state: None,
    },
    Command {
        name: HINT_TEXT,
        doc: "Narrow the link hints to the labels that start with what was typed, and follow the one left.\n\nRun by the keys that type a character while link hints are up.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hint_key,
        state: None,
    },
    Command {
        name: "browser-hint-back",
        doc: "Take the last letter typed at the link hints back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hint_back,
        state: None,
    },
    Command {
        name: "browser-hint-cancel",
        doc: "Take the link hints away, following nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: hint_cancel,
        state: None,
    },
    Command {
        name: "browser-open-in-brave",
        doc: "Open the address the selected web page shows in Brave, the person's own browser.\n\nOnly an http or https address opens there. The sites [browser] brave_sites lists open in Brave whenever oso is asked to open one.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: in_brave,
        state: None,
    },
    Command {
        name: "browser-lend-page",
        doc: "Lend the selected web page to an agent the agent channel let in, to read and act on it as the person; on a lent page, end its loan.\n\nA prompt reads which when there are several: the session on the screen first, then those of this space, of other spaces, and agents from outside oso. A running session that has not connected its tools yet is listed too, and choosing it lends nothing and says what to do. oso asks first, y or n. The agent reads the page's text and tree, with the fields' values left out, and its picture, which shows what the page shows; it clicks, types and scrolls, but types in no password or payment card field, opens no other address in the page and never closes it. For a second after each of its acts, the page opens no window or download and asks nothing. The loan ends when the page goes to another host or port, when the agent leaves, when the page closes, at a restart and with browser-end-loan; *Browser log* lists what the agent did.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: lend,
        state: None,
    },
    Command {
        name: "browser-end-loan",
        doc: "End the loan of the selected web page to an agent: the agent reads and acts on it no more.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: end_loan,
        state: None,
    },
    Command {
        name: LEND_ANSWER,
        doc: "Lend the selected web page to the agent chosen, which browser-lend-page reads when there are several.\n\nRun by itself, it reads the agent with no completion; oso asks y or n first.",
        args: ArgSpec::Text {
            prompt: LEND_PROMPT,
            history: "",
        },
        reach: Reach::Person,
        run: lend_to,
        state: None,
    },
    Command {
        name: LEND_YES,
        doc: "Say yes to lending the selected web page to an agent, as y to browser-lend-page's question does; n and C-g say no.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: lend_confirmed,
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
pub(super) fn ask(
    ctx: &mut Ctx<'_>,
    request: impl FnOnce(BufferId) -> BrowserRequest,
) -> Result<(), CommandError> {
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

/// Asks the host to scroll the selected page `by`.
fn scroll(ctx: &mut Ctx<'_>, by: PageScroll) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Scroll { page, by })
}

fn scroll_down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::Down)
}

fn scroll_up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::Up)
}

fn scroll_half_down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::HalfDown)
}

fn scroll_half_up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::HalfUp)
}

fn scroll_top(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::Top)
}

fn scroll_bottom(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    scroll(ctx, PageScroll::Bottom)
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

/// Asks the host to do `edit` in the selected page.
fn edit(ctx: &mut Ctx<'_>, edit: PageEdit) -> Result<(), CommandError> {
    let page = selected_page(ctx)?;
    ctx.editor
        .request_browser(BrowserRequest::Edit { page, edit });
    ctx.request_redraw();
    Ok(())
}

fn copy(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::Copy)
}

fn cut(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::Cut)
}

fn paste(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::Paste)
}

fn select_all(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::SelectAll)
}

fn undo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::Undo)
}

fn redo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    edit(ctx, PageEdit::Redo)
}

fn quote_key(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    selected_page(ctx)?;
    ctx.editor.request_browser(BrowserRequest::QuoteNext);
    ctx.editor.echo("C-q: the next key goes to the page");
    ctx.request_redraw();
    Ok(())
}

fn link_hints(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Hints {
        page,
        new_page: false,
    })
}

fn link_hints_new_page(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Hints {
        page,
        new_page: true,
    })
}

fn page_text(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::PageText)
}

fn page_text_follow(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != oso_core::buffer::Mode::PageText {
        return Err(CommandError::new("Not a web page's text"));
    }
    let request = BrowserRequest::FollowPageLink {
        buffer: window.buffer(),
        at: window.selections.primary().cursor,
    };
    ctx.editor.request_browser(request);
    ctx.request_redraw();
    Ok(())
}

fn hint_key(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(key) = ctx.input().chars().next() else {
        return Err(CommandError::new("No character typed"));
    };
    ctx.editor.request_browser(BrowserRequest::HintKey(key));
    ctx.request_redraw();
    Ok(())
}

fn hint_back(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::HintBack);
    ctx.request_redraw();
    Ok(())
}

fn hint_cancel(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::HintCancel);
    ctx.request_redraw();
    Ok(())
}

fn in_brave(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::OpenInBrave)
}

fn lend(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::Lend)
}

fn end_loan(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, BrowserRequest::EndLoan)
}

fn lend_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let row = match ctx.answer().map(str::trim) {
        Some(row) if !row.is_empty() => row.to_owned(),
        _ => return Err(CommandError::new("No agent was read")),
    };
    ctx.editor.request_browser(BrowserRequest::LendTo(row));
    ctx.request_redraw();
    Ok(())
}

fn lend_confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::LendConfirmed);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::{BrowserRequest, PageEdit, PageScroll};

    #[test]
    fn a_page_s_commands_ask_the_host_for_the_selected_page_only() {
        let mut editor = editor("text");
        for name in [
            "browser-reload",
            "browser-copy-address",
            "browser-quote-key",
            "browser-open-in-brave",
            "browser-lend-page",
            "browser-end-loan",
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
                "browser-link-hints",
                BrowserRequest::Hints {
                    page,
                    new_page: false,
                },
            ),
            (
                "browser-link-hints-new-page",
                BrowserRequest::Hints {
                    page,
                    new_page: true,
                },
            ),
            ("browser-hint-back", BrowserRequest::HintBack),
            ("browser-page-text", BrowserRequest::PageText(page)),
            ("browser-hint-cancel", BrowserRequest::HintCancel),
            (
                "browser-go",
                BrowserRequest::AddressPrompt { page: Some(page) },
            ),
            ("browser-quote-key", BrowserRequest::QuoteNext),
            ("browser-open-in-brave", BrowserRequest::OpenInBrave(page)),
            ("browser-lend-page", BrowserRequest::Lend(page)),
            ("browser-end-loan", BrowserRequest::EndLoan(page)),
            (super::LEND_YES, BrowserRequest::LendConfirmed),
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(editor.take_browser_requests(), [asked], "{name}");
        }
        // RET in a page's text asks for the link at point.
        let (result, _) = run(&mut editor, "browser-page-text-follow", Args::NONE);
        assert!(result.is_err());
        let text = editor.add_page_text_buffer("*Page: Example*");
        editor.set_internal_text(
            text,
            "Example\nhttps://example.com/\n\nLinks:\n[1] https://a/\n",
        );
        editor.show(text);
        let (result, _) = run(&mut editor, "browser-page-text-follow", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::FollowPageLink {
                buffer: text,
                at: 0
            }]
        );
        assert!(editor.take_browser_requests().is_empty());
    }

    #[test]
    fn the_scroll_commands_ask_the_host_for_the_selected_page_only() {
        let names = [
            ("browser-scroll-down", PageScroll::Down),
            ("browser-scroll-up", PageScroll::Up),
            ("browser-scroll-half-down", PageScroll::HalfDown),
            ("browser-scroll-half-up", PageScroll::HalfUp),
            ("browser-scroll-top", PageScroll::Top),
            ("browser-scroll-bottom", PageScroll::Bottom),
        ];
        let mut editor = editor("text");
        for (name, _) in names {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert!(result.is_err(), "{name} outside a page");
        }
        assert!(editor.take_browser_requests().is_empty());
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, by) in names {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Scroll { page, by }],
                "{name}"
            );
        }
    }

    #[test]
    fn the_edit_menu_s_commands_ask_the_host_for_the_selected_page_only() {
        let names = [
            ("browser-copy", PageEdit::Copy),
            ("browser-cut", PageEdit::Cut),
            ("browser-paste", PageEdit::Paste),
            ("browser-select-all", PageEdit::SelectAll),
            ("browser-undo", PageEdit::Undo),
            ("browser-redo", PageEdit::Redo),
        ];
        let mut editor = editor("text");
        for (name, _) in names {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert!(result.is_err(), "{name} outside a page");
        }
        assert!(editor.take_browser_requests().is_empty());
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, edit) in names {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Edit { page, edit }],
                "{name}"
            );
        }
    }
}
