//! The browser's commands (ADR 0206), in builds with the `browser` feature: opening a page in a
//! buffer of its own (B2), looking for a new CEF build, and installing a build or rolling it
//! back (step B7b). The commands only ask: the host's threads fetch, verify, sign and swap off
//! the UI thread, load and start CEF, and say what they did in `*Messages*`. Each is `Person`:
//! they load CEF, start curl, tar and codesign, use the keychain, or restart oso.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.

pub(crate) mod page;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The command the host's question runs with the person's answer.
pub const INSTALL_ANSWER: &str = "browser-update-install-answer";

/// The command `y` to `browser-rollback`'s question runs.
const ROLLBACK_CONFIRMED: &str = "browser-rollback-confirmed";

/// The browser's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-open",
        doc: "Open an address in a new web page buffer, in the selected window.\n\nTakes http:// and https:// addresses, data: and about:blank. The buffer is named *web: HOST*, after the host of the address the page shows, and follows it when the page moves to another host. The page shows over the window's text wherever the buffer is shown; C-x k closes it. The first page loads and starts the browser, which says \"Starting the browser…\".",
        args: ArgSpec::Text {
            prompt: "Open address: ",
            history: "browser-open",
        },
        // It loads CEF, which starts helpers and reaches the network.
        reach: Reach::Person,
        run: open,
        state: None,
    },
    Command {
        name: "browser-update-check",
        doc: "Look for a new build of CEF, the browser's engine, now.\n\nFetches the list of builds from oso's repository with /usr/bin/curl and, if a newer build serves this oso, fetches it from Spotify's host, checks its size and SHA-256 against the list, and keeps it under the state directory's browser/cef/, waiting to be installed. *Messages* says what it found, also when there is nothing new. oso also looks about once a day unless [browser] update is \"off\" in config.toml.",
        args: ArgSpec::None,
        // It starts curl and tar.
        reach: Reach::Person,
        run: update_check,
        state: None,
    },
    Command {
        name: "browser-update-install",
        doc: "Ask whether to install the CEF build that waits, and restart.\n\noso also asks on its own once a build is verified, when you have typed nothing for a few seconds. Answer `yes` or `no` and RET. On `yes`, oso fetches the list of builds again, checks the kept download against it, copies oso.app to oso.app.new, puts the framework in, signs the copy with the identity that signed this oso (the keychain may ask), checks it, and restarts with oso-restart, which swaps the copy in. The build before stays in oso.app.new for browser-rollback.",
        args: ArgSpec::None,
        // It signs with the person's identity and restarts oso.
        reach: Reach::Person,
        run: install,
        state: None,
    },
    Command {
        name: INSTALL_ANSWER,
        doc: "Answer the question browser-update-install asks: `yes` installs the CEF build it names and restarts, `no` leaves it waiting.\n\nOnly the question's own prompt answers: run by itself, it does nothing.",
        args: ArgSpec::Text {
            prompt: "Install the CEF build that waits and restart? (yes or no) ",
            history: "browser-install",
        },
        reach: Reach::Person,
        run: install_answer,
        state: None,
    },
    Command {
        name: "browser-rollback",
        doc: "Roll back from the CEF build oso installed last, and restart.\n\nAsks first. On `y`, that build is marked never to be installed again, and oso-restart swaps back the oso.app kept in oso.app.new, which holds the build before.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: rollback,
        state: None,
    },
    Command {
        name: ROLLBACK_CONFIRMED,
        doc: "Roll back from the CEF build oso installed last, as `y` to browser-rollback's question does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: rollback_confirmed,
        state: None,
    },
];

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(address) = ctx.answer().map(str::trim) else {
        return Err(CommandError::new("No address was read"));
    };
    if !page_address(address) {
        return Err(CommandError::new(
            "browser-open takes http:, https:, data: and about:blank only",
        ));
    }
    ctx.editor
        .request_browser(BrowserRequest::Open(address.to_owned()));
    ctx.request_redraw();
    Ok(())
}

/// Whether `browser-open` takes `address`: a web address, an inline page or a blank one. The
/// host asks it again before it opens one. Addresses, searches and what is done with other
/// schemes are B4's (ADR 0206, "Browsing").
pub(crate) fn page_address(address: &str) -> bool {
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
    ctx.editor.request_browser(BrowserRequest::UpdateCheck);
    ctx.editor.echo("Looking for a new CEF build…");
    ctx.request_redraw();
    Ok(())
}

fn install(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::InstallQuestion);
    ctx.request_redraw();
    Ok(())
}

/// `yes` and `no`, typed out: anything else, RET alone included, answers nothing and asks
/// again.
fn install_answer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    match ctx.answer().map(str::trim) {
        Some("yes") => ctx
            .editor
            .request_browser(BrowserRequest::InstallAnswer(true)),
        Some("no") => ctx
            .editor
            .request_browser(BrowserRequest::InstallAnswer(false)),
        _ => {
            ctx.editor.request_browser(BrowserRequest::InstallQuestion);
            ctx.editor.message("Please answer yes or no");
        }
    }
    ctx.request_redraw();
    Ok(())
}

fn rollback(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .ask(
            "Roll back from the CEF build oso installed last, never install it again, and restart?",
            ROLLBACK_CONFIRMED,
        )
        .map_err(|e| CommandError::new(e.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn rollback_confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "Nothing was rolled back: browser-rollback asks first",
        ));
    }
    ctx.editor.request_browser(BrowserRequest::RollBack);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    #[test]
    fn a_page_takes_web_inline_and_blank_addresses_only() {
        use super::page_address;
        for taken in [
            "https://example.com/",
            "HTTP://example.com",
            "data:text/html,<p>hi</p>",
            "about:blank",
        ] {
            assert!(page_address(taken), "{taken}");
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
            assert!(!page_address(refused), "{refused}");
        }
    }

    #[test]
    fn the_check_is_asked_of_the_host() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-update-check", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::UpdateCheck]
        );
    }

    #[test]
    fn installing_asks_the_host_and_a_rollback_needs_its_question() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-update-install", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::InstallQuestion]
        );
        let (result, _) = run(&mut editor, "browser-rollback-confirmed", Args::NONE);
        assert!(result.is_err());
        assert!(editor.take_browser_requests().is_empty());
        let (result, _) = run(&mut editor, "browser-rollback", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.prompt().is_some_and(|p| p.kind().is_question()));
    }
}
