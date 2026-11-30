//! The browser's commands (ADR 0206), in builds with the `browser` feature: looking for a new
//! CEF build, and, in a dev build, opening and closing one page (B1d). The commands only ask:
//! the host's updater fetches and verifies off the UI thread, and the host loads and starts CEF.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
#[cfg(feature = "dev")]
use oso_core::editor::BrowserRequest;

/// The browser's commands.
pub const COMMANDS: &[Command] = &[Command {
    name: "browser-update-check",
    doc: "Look for a new build of CEF, the browser's engine, now.\n\nFetches the list of builds from oso's repository with /usr/bin/curl and, if a newer build serves this oso, fetches it from Spotify's host, checks its size and SHA-256 against the list, and keeps it under the state directory's browser/cef/, waiting to be installed. *Messages* says what it found, also when there is nothing new. oso also looks about once a day unless [browser] update is \"off\" in config.toml.",
    args: ArgSpec::None,
    // It starts curl and tar.
    reach: Reach::Person,
    run: update_check,
    state: None,
}];

/// The dev build's commands: one page over the selected window, to check CEF's life in oso.
#[cfg(feature = "dev")]
pub const DEV_COMMANDS: &[Command] = &[
    Command {
        name: "browser-dev-open",
        doc: "Open an address in a page over the selected window (dev builds only).\n\nLoads and starts CEF the first time, which says \"Starting the browser…\". Takes http:, https:, data: and about:blank only. A page opened before closes. The page has no keyboard, and nothing of it is kept. For checking the browser's life in oso (ADR 0206, B1d); page buffers come later.",
        args: ArgSpec::Text {
            prompt: "Open (dev): ",
            history: "browser-dev-open",
        },
        // It loads CEF, which starts helpers and reaches the network.
        reach: Reach::Person,
        run: dev_open,
        state: None,
    },
    Command {
        name: "browser-dev-close",
        doc: "Close the page `browser-dev-open` opened (dev builds only).\n\nCEF stays started until oso ends.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: dev_close,
        state: None,
    },
];

#[cfg(feature = "dev")]
fn dev_open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(address) = ctx.answer().map(str::trim) else {
        return Err(CommandError::new("No address was read"));
    };
    if !dev_address(address) {
        return Err(CommandError::new(
            "browser-dev-open takes http:, https:, data: and about:blank only",
        ));
    }
    ctx.editor
        .request_browser(BrowserRequest::DevOpen(address.to_owned()));
    ctx.request_redraw();
    Ok(())
}

#[cfg(feature = "dev")]
fn dev_close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::DevClose);
    ctx.request_redraw();
    Ok(())
}

/// Whether the dev command takes `address`: a web address, an inline page or a blank one,
/// which keep the checks off the network but for one page. The host asks it again before it
/// opens one. This is the dev command's rule alone; which schemes a page buffer takes, and what
/// it does with others, is B4's (ADR 0206, "Browsing").
pub(crate) fn dev_address(address: &str) -> bool {
    let scheme = address
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("http" | "https") => address.contains("://"),
        Some("data") => true,
        Some("about") => address.eq_ignore_ascii_case("about:blank"),
        _ => false,
    }
}

fn update_check(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser_update_check();
    ctx.editor.echo("Looking for a new CEF build…");
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;

    #[cfg(feature = "dev")]
    #[test]
    fn the_dev_page_takes_web_inline_and_blank_addresses_only() {
        use super::dev_address;
        for taken in [
            "https://example.com/",
            "HTTP://example.com",
            "data:text/html,<p>hi</p>",
            "about:blank",
        ] {
            assert!(dev_address(taken), "{taken}");
        }
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "about:settings",
            "chrome://version",
            "mailto:a@b",
            "example.com",
            "https:example.com",
            "",
        ] {
            assert!(!dev_address(refused), "{refused}");
        }
    }

    #[test]
    fn the_check_is_asked_of_the_host() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-update-check", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_browser_update_check());
    }
}
