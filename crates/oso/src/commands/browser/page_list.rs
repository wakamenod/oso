//! The list of the open web pages (ADR 0206, "The list of pages"): `browser-list-pages` shows
//! `*Pages*` in a float, and its own keys choose a row, go to its page, close it, or write the
//! list again. The commands only ask: the host knows the pages.
//!
//! Must not depend on: CEF, processes or `bindings`; a command asks the host through the
//! editor.
//!
//! Each is `Person`: the list shows the addresses of pages withheld from agents (ADR 0198).

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, PageListAct};

/// The list's keys in `*Pages*`, above the float's and the global ones. `q`, `C-g` and the
/// scrolling keys are the float's.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "browser-pages-go"),
    ("k", "browser-pages-close"),
    ("g", "browser-pages-refresh"),
    ("n", "browser-pages-next"),
    ("p", "browser-pages-previous"),
    ("C-n", "browser-pages-next"),
    ("C-p", "browser-pages-previous"),
    ("<down>", "browser-pages-next"),
    ("<up>", "browser-pages-previous"),
];

/// The list's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-list-pages",
        doc: "Show the web pages of the space in front, or of spaces off, in a float, a row each: a mark for its icon, its title and its address, the most recently used first, then the agents' pages of the space, marked agent. With C-u, every page, grouped: the space in front's first, then each open space's, spaces off's and no space's, each group under its name; a page of more than one is listed once, with its others after it.\n\nA page lent to an agent is marked lent, one shown in the selected window here, and one shown in another window shown. RET goes to the chosen page: to the window that shows it, else it shows in the browser area; a page of another space becomes this one's too. k takes the chosen page from this space's list, and closes it once no space has it; in the C-u list it closes it everywhere. g writes the list again, n and p choose, and q closes the float. C-c w t, and T and C-c t on a page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list,
        state: None,
    },
    Command {
        name: "browser-pages-go",
        doc: "Go to the page the list of web pages has chosen: to the window that shows it, else show it in the window beneath the list. The list closes.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: go,
        state: None,
    },
    Command {
        name: "browser-pages-close",
        doc: "Close the page the list of web pages has chosen, as killing its buffer does, and choose the next.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: close,
        state: None,
    },
    Command {
        name: "browser-pages-refresh",
        doc: "Write the list of web pages again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: refresh,
        state: None,
    },
    Command {
        name: "browser-pages-next",
        doc: "Choose the next page in the list of web pages.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next,
        state: None,
    },
    Command {
        name: "browser-pages-previous",
        doc: "Choose the page before in the list of web pages.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous,
        state: None,
    },
];

fn list(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let all = args.raw().is_some();
    ctx.editor
        .request_browser(BrowserRequest::ListPages { all });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to do `act` in the list, from `*Pages*` only.
fn act(ctx: &mut Ctx<'_>, act: PageListAct) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() != Mode::PageList {
        return Err(CommandError::new("Not in the list of web pages"));
    }
    ctx.editor.request_browser(BrowserRequest::PageList(act));
    ctx.request_redraw();
    Ok(())
}

fn go(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, PageListAct::Visit)
}

fn close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, PageListAct::Close)
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, PageListAct::Refresh)
}

fn next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, PageListAct::Next)
}

fn previous(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, PageListAct::Previous)
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::Args;
    use oso_core::editor::{BrowserRequest, PageListAct};

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_list_is_asked_for_from_any_buffer() {
        let mut editor = editor("text");
        assert_eq!(run(&mut editor, "browser-list-pages", Args::NONE).0, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ListPages { all: false }]
        );
        let all = Args::with_prefix(Some(oso_core::command::Prefix::Universal(1)));
        assert_eq!(run(&mut editor, "browser-list-pages", all).0, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ListPages { all: true }]
        );
    }

    #[test]
    fn the_list_s_keys_ask_only_in_the_list() {
        let mut editor = editor("text");
        for name in [
            "browser-pages-go",
            "browser-pages-close",
            "browser-pages-refresh",
            "browser-pages-next",
            "browser-pages-previous",
        ] {
            assert!(run(&mut editor, name, Args::NONE).0.is_err(), "{name}");
        }
        assert_eq!(editor.take_browser_requests(), []);
        let list = editor.add_internal_buffer("*Pages*", Mode::PageList);
        editor.show(list);
        for name in [
            "browser-pages-go",
            "browser-pages-close",
            "browser-pages-refresh",
            "browser-pages-next",
            "browser-pages-previous",
        ] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        assert_eq!(
            editor.take_browser_requests(),
            [
                BrowserRequest::PageList(PageListAct::Visit),
                BrowserRequest::PageList(PageListAct::Close),
                BrowserRequest::PageList(PageListAct::Refresh),
                BrowserRequest::PageList(PageListAct::Next),
                BrowserRequest::PageList(PageListAct::Previous),
            ]
        );
    }
}
