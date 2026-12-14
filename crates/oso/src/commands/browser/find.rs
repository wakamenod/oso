//! A page's find (ADR 0206, "Find in a page"): `/` and `C-s` find a string in the selected
//! page as it is typed, `C-r` backward; in their prompt, `C-s` and `C-r` go to the next match
//! and the one before, or with nothing typed take the last string found, and `RET` ends the
//! find where it is. Each is `Person`: it acts on a page, which agents never get.
//!
//! Must not depend on: CEF or the host's pages; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

use super::page::ask;

/// The command `RET` in the host's prompt of a page's find runs with what was typed.
pub const FIND_ANSWER: &str = "browser-find-done";

/// The history of the strings found in pages, which `M-p` walks in the find's prompt.
pub const FIND_HISTORY: &str = "browser-find";

/// The keys of a page's find's prompt, above the minibuffer's: the next match and the one
/// before, or with nothing typed, the last string found.
pub const FIND_KEYS: &[(&str, &str)] = &[
    ("C-s", "browser-find-next"),
    ("C-r", "browser-find-previous"),
];

/// A page's find's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-find",
        doc: "Find a string in the selected web page as it is typed, as isearch finds one in a buffer.\n\nThe matches are marked, and the page scrolls to the first at or after the top of its view, which is marked apart; the prompt says which it is of how many. Romaji also finds its kana and, with a migemo dictionary, its words, as isearch does with migemo on; case is ignored unless an upper-case letter is typed. C-s goes to the next match and C-r to the one before, or with nothing typed, they find the last string found. RET ends the find there, the match selected, and C-g ends it as the page was, scrolled back. A frame of the page's own site is searched too, its matches where it is in the page; a frame of another site and closed shadow roots are not searched yet. Not on an agent's page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find,
        state: None,
    },
    Command {
        name: "browser-find-backward",
        doc: "Find a string in the selected web page as it is typed, from the last match before the bottom of its view, as browser-find does forward.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find_backward,
        state: None,
    },
    Command {
        name: "browser-find-next",
        doc: "Go to the next match of the web page's find under way, or with nothing typed, find the last string found.\n\nC-s in browser-find's prompt; after the last match, it goes round to the first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find_next,
        state: None,
    },
    Command {
        name: "browser-find-previous",
        doc: "Go to the match before of the web page's find under way, or with nothing typed, find the last string found.\n\nC-r in browser-find's prompt; before the first match, it goes round to the last.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find_previous,
        state: None,
    },
    Command {
        name: FIND_ANSWER,
        doc: "End the web page's find under way where it is, its match selected, as RET in browser-find's prompt does.\n\nRun by itself, with no find under way, it does nothing.",
        args: ArgSpec::Text {
            prompt: "Find in page: ",
            history: FIND_HISTORY,
        },
        reach: Reach::Person,
        run: find_done,
        state: None,
    },
];

fn find(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Find {
        page,
        backward: false,
    })
}

fn find_backward(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Find {
        page,
        backward: true,
    })
}

/// `C-s` or `C-r` in the find's prompt: the last string found with nothing typed, as isearch
/// takes it, else the next match that way.
fn find_step(ctx: &mut Ctx<'_>, backward: bool) -> Result<(), CommandError> {
    let empty = ctx.editor.prompt().is_some_and(|prompt| {
        (ctx.editor.buffer(prompt.buffer())).is_some_and(|buffer| buffer.text().is_empty())
    });
    if empty {
        if ctx.editor.walk_history(true).is_err() {
            ctx.editor.prompt_says("No string was found before");
        }
    } else {
        ctx.editor
            .request_browser(BrowserRequest::FindStep { backward });
    }
    ctx.request_redraw();
    Ok(())
}

fn find_next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    find_step(ctx, false)
}

fn find_previous(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    find_step(ctx, true)
}

fn find_done(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let typed = ctx.answer().unwrap_or_default().to_owned();
    ctx.editor.request_browser(BrowserRequest::FindDone(typed));
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    #[test]
    fn a_find_starts_on_the_selected_page_and_its_prompt_s_keys_step_or_take_the_last_string() {
        let mut editor = editor("text");
        for name in ["browser-find", "browser-find-backward"] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert!(result.is_err(), "{name} outside a page");
        }
        assert!(editor.take_browser_requests().is_empty());
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        for (name, backward) in [("browser-find", false), ("browser-find-backward", true)] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Find { page, backward }],
                "{name}"
            );
        }
        // With nothing typed, C-s takes the last string found, as isearch does.
        editor.carry_history(super::FIND_HISTORY, ["needle".to_owned()]);
        let kind = oso_core::minibuffer::Kind::Text {
            history: Some(super::FIND_HISTORY),
        };
        let prompt = editor.open_prompt("Find in page: ", kind).unwrap();
        let (result, _) = run(&mut editor, "browser-find-next", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_browser_requests().is_empty());
        let buffer = editor.prompt().map(|p| p.buffer()).unwrap();
        let typed = editor.buffer(buffer).map(|b| b.text().to_string());
        assert_eq!(typed.as_deref(), Some("needle"));
        // Then C-s and C-r step.
        for (name, backward) in [
            ("browser-find-next", false),
            ("browser-find-previous", true),
        ] {
            let (result, _) = run(&mut editor, name, Args::NONE);
            assert_eq!(result, Ok(()), "{name}");
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::FindStep { backward }],
                "{name}"
            );
        }
        assert_eq!(editor.prompt().map(|p| p.id()), Some(prompt));
        let (result, _) = run(&mut editor, super::FIND_ANSWER, Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::FindDone(String::new())]
        );
    }
}
