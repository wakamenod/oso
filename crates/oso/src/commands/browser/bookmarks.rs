//! The bookmarks (ADR 0253, "Bookmarks"): `D` on a page adds it, `browser-list-bookmarks`
//! (`C-c w b`) shows `*Bookmarks*` in a float with the list of pages' keys, and `y` to its
//! question deletes the bookmark `k` chose. The commands only ask: the host keeps the bookmarks
//! and their file.
//!
//! Must not depend on: CEF, files or `bindings`; a command asks the host through the editor.
//!
//! Each is `Person`: the bookmarks are the person's addresses, which no agent reads.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The command `y` to the host's question whether to delete a bookmark runs.
pub const DELETE_YES: &str = "browser-bookmark-delete-confirmed";

/// The bookmarks' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-bookmark-page",
        doc: "Bookmark the selected web page: its address, without the part after #, and its title go first in the bookmarks, which C-c w b lists. A page bookmarked already takes its new title and goes first.\n\nRefused for an agent's page, a file's page, a page opened from text withheld from agents, and an address that is not http: or https:, has a user or a password, or is over 2 KiB. The bookmarks are kept in browser/bookmarks under the state directory, readable by you alone. D on a page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: bookmark_page,
        state: None,
    },
    Command {
        name: "browser-list-bookmarks",
        doc: "Show the bookmarks in a float, a row each: a mark for its icon, its title and its address, the newest first. They are the same in every space.\n\nRET opens the chosen bookmark in the browser area, or goes to a page of the space in front that shows its address already. k asks, then deletes it. g writes the list again, n and p choose, and q closes the float. C-c w b.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list_bookmarks,
        state: None,
    },
    Command {
        name: DELETE_YES,
        doc: "Delete the bookmark k chose in the list of bookmarks, as y to its question does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: delete_confirmed,
        state: None,
    },
];

fn bookmark_page(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::page::ask(ctx, BrowserRequest::Bookmark)
}

fn list_bookmarks(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_browser(BrowserRequest::ListBookmarks);
    ctx.request_redraw();
    Ok(())
}

fn delete_confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "Nothing was deleted: k in the list of bookmarks asks first",
        ));
    }
    ctx.editor
        .request_browser(BrowserRequest::BookmarkDeleteConfirmed);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn a_bookmark_is_asked_for_on_a_page_only() {
        let mut editor = editor("text");
        assert!(
            run(&mut editor, "browser-bookmark-page", Args::NONE)
                .0
                .is_err()
        );
        assert_eq!(editor.take_browser_requests(), []);
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        assert_eq!(
            run(&mut editor, "browser-bookmark-page", Args::NONE).0,
            Ok(())
        );
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::Bookmark(page)]
        );
    }

    #[test]
    fn the_list_is_asked_for_and_a_delete_only_as_an_answer() {
        let mut editor = editor("text");
        assert_eq!(
            run(&mut editor, "browser-list-bookmarks", Args::NONE).0,
            Ok(())
        );
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ListBookmarks]
        );
        assert!(run(&mut editor, super::DELETE_YES, Args::NONE).0.is_err());
        assert_eq!(editor.take_browser_requests(), []);
        let registry = crate::commands::registry();
        let id = registry.lookup(super::DELETE_YES).unwrap();
        let invocation = oso_core::command::Invocation {
            confirmed: true,
            ..oso_core::command::Invocation::default()
        };
        let mut ctx = oso_core::command::Ctx::invoked(&mut editor, invocation);
        assert!(registry.execute(id, &mut ctx, Args::NONE).is_ok());
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::BookmarkDeleteConfirmed]
        );
    }
}
