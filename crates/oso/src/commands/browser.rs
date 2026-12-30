//! The browser's commands (ADR 0206), in builds with the `browser` feature: opening an address,
//! or words to search for, in a page buffer of its own (B2, B4a), an extension's page (B5),
//! forgetting the history,
//! looking for a new CEF build, and installing a build or rolling it back (step B7b). The
//! commands only ask: the host's threads fetch, verify, sign and swap off the UI thread, load
//! and start CEF, and say what they did in `*Messages*`. Each is `Person`: they load CEF, start
//! curl, tar and codesign, use the keychain, or restart oso.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.

pub(crate) mod answers;
pub(crate) mod bookmarks;
pub(crate) mod calendar;
pub(crate) mod downloads;
pub(crate) mod find;
pub(crate) mod page;
pub(crate) mod page_list;
pub(crate) mod theme_font;
pub(crate) mod zoom;

use oso_core::buffer::EditError;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The command the host's question runs with the person's answer.
pub const INSTALL_ANSWER: &str = "browser-update-install-answer";

/// The command the host's address prompt for a new page runs with what was typed (B4a).
pub const OPEN_ANSWER: &str = "browser-open-address";

/// The command the host's prompt over the extensions' pages runs with the row chosen (B5).
pub const EXTENSION_ANSWER: &str = "browser-extension-page";

/// The extensions' prompt keeps no history: its rows are few, and the same each time.
pub const EXTENSION_HISTORY: &str = "";

/// The command the host's prompt over the hosts agents may open runs with the one chosen.
pub const AGENT_SITE_ANSWER: &str = "browser-agent-site-forget-host";

/// That prompt keeps no history: its rows are the hosts themselves.
pub const AGENT_SITE_HISTORY: &str = "";

/// The command the host's prompt over the hosts agents may show the person runs with the one
/// chosen.
pub const SHOW_SITE_ANSWER: &str = "browser-show-site-forget-host";

/// That prompt keeps no history: its rows are the hosts themselves.
pub const SHOW_SITE_HISTORY: &str = "";

/// The address prompts keep no history of their own: the browser's history is their
/// completion, and `browser-history-clear` forgets it whole.
pub const ADDRESS_HISTORY: &str = "";

/// The command `y` to `browser-history-clear`'s question runs.
const CLEAR_CONFIRMED: &str = "browser-history-clear-confirmed";

/// The command `y` to `browser-rollback`'s question runs.
pub(crate) const ROLLBACK_CONFIRMED: &str = "browser-rollback-confirmed";

/// The browser's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-open",
        doc: "Open an address, or words to search for, in a new web page buffer, in the selected window.\n\nReads it with the browser's history as its completion, the newest first, each address with its page's title. An address with a scheme is taken as it is: http://, https://, data: and about:blank open, any other is refused. A host, such as example.com or localhost:8080 with or without a path, opens over https://, or http:// for localhost and 127.0.0.1. Anything else, such as words with spaces, goes to the search engine [browser] search names in config.toml, Brave Search unless it says. The buffer is named *web: HOST*, after the host of the address the page shows. The first page starts the browser, which says \"Starting the browser…\". C-c w w, and O on a page.",
        args: ArgSpec::None,
        // It loads CEF, which starts helpers and reaches the network.
        reach: Reach::Person,
        run: open,
        state: None,
    },
    Command {
        name: OPEN_ANSWER,
        doc: "Open what browser-open read, an address or words to search for, in a new web page buffer.\n\nbrowser-open reads it with the history as its completion; run by itself, this reads it with none.",
        args: ArgSpec::Text {
            prompt: "Open URL or search: ",
            history: ADDRESS_HISTORY,
        },
        reach: Reach::Person,
        run: open_typed,
        state: None,
    },
    Command {
        name: "browser-extension",
        doc: "Open a page of one of the browser's extensions, its popup or its settings, in a new web page buffer, in the selected window.\n\nOnly the extensions [browser] extensions names in config.toml load, uBlock Origin Lite unless it says, each verified from its Chrome Web Store package at each start of the browser; they load with the browser, so open a page first. There is no toolbar: a popup opened as a page does not know which page is yours, so set a site's filtering in uBlock Origin Lite's settings.",
        args: ArgSpec::None,
        // It opens an extension's own page, which may change what the extension does.
        reach: Reach::Person,
        run: extension,
        state: None,
    },
    Command {
        name: "browser-extensions",
        doc: "List the browser's extensions in *Browser extensions*: each one's version, ID, where its package came from and what it may reach.\n\nThose the Chrome Web Store gave, and your own, loaded from a package your key signed, named in [[browser.own_extensions]] in config.toml (ADR 0311). Before the browser starts, it lists what would load, and each own extension refused, with why.",
        args: ArgSpec::None,
        // It shows, and changes nothing.
        reach: Reach::Look,
        run: extension_list,
        state: None,
    },
    Command {
        name: "browser-extensions-reload",
        doc: "Verify the packages of your own extensions now, and restart oso if every one does, so that the browser loads them afresh.\n\nThe browser loads extensions only when it starts, so a new pack loads at the next start of oso. This checks every package [[browser.own_extensions]] in config.toml names, as at each start, then runs oso-restart, which keeps your pages, terminals and sessions, and asks first as it does. If one does not verify, *Messages* says why and nothing restarts. An extension you have not said y to yet is asked about after the restart.",
        args: ArgSpec::None,
        // It restarts oso.
        reach: Reach::Person,
        run: extensions_reload,
        state: None,
    },
    Command {
        name: EXTENSION_ANSWER,
        doc: "Open the extension's page browser-extension read, as `uBlock Origin Lite: settings`.\n\nOnly browser-extension's own prompt gives one the browser loaded.",
        args: ArgSpec::Text {
            prompt: "Extension page: ",
            history: EXTENSION_HISTORY,
        },
        reach: Reach::Person,
        run: extension_page,
        state: None,
    },
    Command {
        name: "browser-agent-site-forget",
        doc: "Forget a host the person let agents open, so that an agent's browser_open of it asks again.\n\nWhen an agent opens a site [browser] agent_sites in config.toml does not list, oso asks the person; y lets agents open that host, only itself, from now on, kept in browser/agent-sites under the state directory. This reads which to forget, with those hosts as its completion. Pages already open stay; their next load of the host is stopped.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: agent_sites,
        state: None,
    },
    Command {
        name: AGENT_SITE_ANSWER,
        doc: "Forget the host browser-agent-site-forget read: agents are asked again before they open it.",
        args: ArgSpec::Text {
            prompt: "Forget agent site: ",
            history: AGENT_SITE_HISTORY,
        },
        reach: Reach::Person,
        run: forget_agent_site,
        state: None,
    },
    Command {
        name: "browser-show-site-forget",
        doc: "Forget a host the person let agents show them, so that an agent's browser_show of it asks again.\n\nWhen an agent asks to show the person a page, as theirs, signed in as them, y opens it and lets agents show that host, only itself, from now on, kept in browser/show-sites under the state directory, apart from the hosts agents may open as their own. This reads which to forget, with those hosts as its completion. Pages already shown stay.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show_sites,
        state: None,
    },
    Command {
        name: SHOW_SITE_ANSWER,
        doc: "Forget the host browser-show-site-forget read: an agent's browser_show of it asks again.",
        args: ArgSpec::Text {
            prompt: "Forget show site: ",
            history: SHOW_SITE_HISTORY,
        },
        reach: Reach::Person,
        run: forget_show_site,
        state: None,
    },
    Command {
        name: "browser-history-clear",
        doc: "Forget the browser's history: every address and title it keeps for browser-open's completion. Asks first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: clear_history,
        state: None,
    },
    Command {
        name: CLEAR_CONFIRMED,
        doc: "Forget the browser's history, as `y` to browser-history-clear's question does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: clear_history_confirmed,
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
        name: "dist-update-check",
        doc: "In a dist, look for a newer dist in the private repository of dists now.\n\nReads the token from the keychain (the item docs/user/daily-use.md says how to add), the index of dists with /usr/bin/curl, and, if a newer dist is listed, fetches it, checks its size and SHA-256 against the index, unpacks it, and checks that it is signed by this oso's team, notarized, and what the index says it is. It then waits, and oso asks whether to install it (dist-update-install). *Messages* says when a newer dist is being downloaded, and at the end what came of it, also when there is nothing new. Asked again while a check runs, it starts no second one. It looks for a new CEF build too, as browser-update-check does; oso also looks about once a day unless [browser] update is \"off\" in config.toml.",
        args: ArgSpec::None,
        // It reads the keychain and starts curl, tar, codesign and spctl.
        reach: Reach::Person,
        run: update_check,
        state: None,
    },
    Command {
        name: "dist-update-install",
        doc: "In a dist, ask whether to install the newer dist that waits, and restart.\n\noso also asks on its own once dist-update-check, or the daily look, verified one, when you have typed nothing for a few seconds. Answer `yes` or `no` and RET. On `yes`, oso checks the waiting dist again (signed by this oso's team, notarized, and what the index said it is), moves it to oso.app.new beside this oso.app, checks it there once more, and restarts with oso-restart, which swaps it in. oso.app must be where you can write and on the volume of oso's state, as ~/Applications is. The oso before stays in oso.app.new for browser-rollback, and opening it while the new dist has not started rolls the new one back.",
        args: ArgSpec::None,
        // It installs a new oso and restarts.
        reach: Reach::Person,
        run: install,
        state: None,
    },
    Command {
        name: "browser-update-install",
        doc: "Ask whether to install the CEF build that waits, and restart.\n\noso also asks on its own once a build is verified, when you have typed nothing for a few seconds. Answer `yes` or `no` and RET. On `yes`, oso fetches the list of builds again, checks the kept download against it, copies oso.app to oso.app.new, puts the framework in, signs the copy with the identity that signed this oso (the keychain may ask), checks it, and restarts with oso-restart, which swaps the copy in. The build before stays in oso.app.new for browser-rollback. In a dist, which installs no CEF build by itself, it asks about the newer dist that waits, as dist-update-install does.",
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
        doc: "Roll back from what oso installed last, a CEF build or, in a dist, a newer dist, and restart.\n\nAsks first, naming it. On `y`, it is marked never to be installed again, and oso-restart swaps back the oso.app kept in oso.app.new, which holds the build before.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: rollback,
        state: None,
    },
    Command {
        name: ROLLBACK_CONFIRMED,
        doc: "Roll back from what oso installed last, a CEF build or a dist, as `y` to browser-rollback's question does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: rollback_confirmed,
        state: None,
    },
    Command {
        name: "oso-version",
        doc: "Show oso's version and the versions of CEF and Chromium it runs, as Emacs's emacs-version.\n\nOne line in the echo area and *Messages*, such as `oso 0.1.0 (dist-3), CEF 160.0.2+g958fac9, Chromium 160.0.8195.7`: the dist's number if this oso is a dist, then the versions the loaded CEF library gives. Before the browser has loaded, it is the CEF that oso.app holds, marked (not loaded), and `CEF not loaded` when oso.app says none. It never loads CEF itself. With a prefix argument (C-u), the line is inserted at point instead.",
        args: ArgSpec::None,
        // The agent channel gives a command that reads no argument no prefix either, so from
        // there it only says the line.
        reach: Reach::Look,
        run: version,
        state: None,
    },
];

/// `oso-version`: asks the host, which knows the bundle and the loaded CEF, for the line; with
/// a prefix argument, to insert it, refused first in a read-only buffer.
fn version(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let insert = args.raw().is_some();
    if insert && let Some(reason) = ctx.editor.current().1.read_only() {
        return Err(EditError::ReadOnly(reason).into());
    }
    ctx.editor
        .request_browser(BrowserRequest::Version { insert });
    Ok(())
}

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_browser(BrowserRequest::AddressPrompt { page: None });
    ctx.request_redraw();
    Ok(())
}

/// What was typed, if anything: the host decides whether it is an address or words. One that a
/// secret was yanked into is refused, as it would go to a site or a search engine.
pub(crate) fn typed<'a>(ctx: &Ctx<'a>) -> Result<&'a str, CommandError> {
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "An address holding what may be secret is not opened",
        ));
    }
    match ctx.answer().map(str::trim) {
        Some(typed) if !typed.is_empty() => Ok(typed),
        _ => Err(CommandError::new("No address was read")),
    }
}

fn open_typed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let typed = typed(ctx)?.to_owned();
    ctx.editor.request_browser(BrowserRequest::Open(typed));
    ctx.request_redraw();
    Ok(())
}

fn extension(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::ExtensionPrompt);
    ctx.request_redraw();
    Ok(())
}

fn extension_list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::ExtensionList);
    Ok(())
}

fn extensions_reload(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::ExtensionsReload);
    Ok(())
}

fn agent_sites(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::AgentSitesPrompt);
    ctx.request_redraw();
    Ok(())
}

fn forget_agent_site(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    forget_host(ctx, BrowserRequest::ForgetAgentSite)
}

fn show_sites(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::ShowSitesPrompt);
    ctx.request_redraw();
    Ok(())
}

fn forget_show_site(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    forget_host(ctx, BrowserRequest::ForgetShowSite)
}

/// Asks the host to forget the host the prompt read, as `request` names it.
fn forget_host(
    ctx: &mut Ctx<'_>,
    request: fn(String) -> BrowserRequest,
) -> Result<(), CommandError> {
    match ctx.answer().map(str::trim) {
        Some(host) if !host.is_empty() => {
            let host = host.to_owned();
            ctx.editor.request_browser(request(host));
            ctx.request_redraw();
            Ok(())
        }
        _ => Err(CommandError::new("No host was read")),
    }
}

fn extension_page(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    match ctx.answer().map(str::trim) {
        Some(row) if !row.is_empty() => {
            let row = row.to_owned();
            ctx.editor
                .request_browser(BrowserRequest::ExtensionPage(row));
            ctx.request_redraw();
            Ok(())
        }
        _ => Err(CommandError::new("No extension page was read")),
    }
}

fn clear_history(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .ask("Forget the browser's history?", CLEAR_CONFIRMED)
        .map_err(|e| CommandError::new(e.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn clear_history_confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "Nothing was forgotten: browser-history-clear asks first",
        ));
    }
    ctx.editor.request_browser(BrowserRequest::ClearHistory);
    ctx.request_redraw();
    Ok(())
}

/// The host says what it looks for, as only it knows whether this oso is a dist, and whether a
/// check already runs.
fn update_check(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::UpdateCheck);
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

/// The host asks, as only it knows whether oso installed a CEF build or a dist last, to name it.
fn rollback(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::RollBackQuestion);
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
    fn opening_reads_an_address_and_a_secret_one_is_refused() {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-open", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::AddressPrompt { page: None }]
        );
        let registry = crate::commands::registry();
        let id = registry.lookup(super::OPEN_ANSWER).unwrap();
        let mut typed = |answer: &str, secret: bool| {
            let invocation = Invocation {
                answer: Some(answer),
                answer_secret: secret,
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let result = registry.execute(id, &mut ctx, Args::NONE);
            result.map_err(|e| match e {
                ExecuteError::Failed { error, .. } => error.message().to_owned(),
                other => panic!("{other}"),
            })
        };
        assert_eq!(typed("  rust lifetimes ", false), Ok(()));
        assert_eq!(
            typed("example.com", true),
            Err("An address holding what may be secret is not opened".to_owned())
        );
        assert_eq!(typed("   ", false), Err("No address was read".to_owned()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::Open("rust lifetimes".into())]
        );
    }

    #[test]
    fn the_version_is_asked_of_the_host_and_a_prefix_inserts_it() {
        use oso_core::buffer::Buffer;
        use oso_core::command::Prefix;
        use oso_core::editor::Editor;

        let mut editor = editor("text");
        let (result, effects) = run(&mut editor, "oso-version", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.redraw, "the host draws once it said it");
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::Version { insert: false }]
        );
        for prefix in [Prefix::Universal(4), Prefix::Number(2), Prefix::Negative] {
            let (result, _) = run(&mut editor, "oso-version", Args::with_prefix(Some(prefix)));
            assert_eq!(result, Ok(()));
            assert_eq!(
                editor.take_browser_requests(),
                [BrowserRequest::Version { insert: true }]
            );
        }
        // An invalid byte makes a buffer read-only: nothing is asked to go in.
        let mut editor = Editor::with_buffer(Buffer::from_bytes("t", b"ab\xE9\n"));
        let universal = Args::with_prefix(Some(Prefix::Universal(4)));
        let (result, _) = run(&mut editor, "oso-version", universal);
        assert_eq!(result, Err("Buffer is read-only".to_owned()));
        assert!(editor.take_browser_requests().is_empty());
        let (result, _) = run(&mut editor, "oso-version", Args::NONE);
        assert_eq!(result, Ok(()), "only said: a read-only buffer is no matter");
    }

    #[test]
    fn forgetting_the_history_asks_first() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-history-clear-confirmed", Args::NONE);
        assert!(result.is_err());
        assert!(editor.take_browser_requests().is_empty());
        let (result, _) = run(&mut editor, "browser-history-clear", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.prompt().is_some_and(|p| p.kind().is_question()));
    }

    #[test]
    fn the_list_of_extensions_is_asked_of_the_host_and_draws_nothing_itself() {
        let mut editor = editor("text");
        let (result, effects) = run(&mut editor, "browser-extensions", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.redraw);
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ExtensionList]
        );
    }

    #[test]
    fn a_reload_of_the_own_extensions_is_asked_of_the_host() {
        let mut editor = editor("text");
        let (result, effects) = run(&mut editor, "browser-extensions-reload", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.redraw);
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ExtensionsReload]
        );
    }

    #[test]
    fn an_extensions_page_is_read_then_asked_of_the_host() {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-extension", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ExtensionPrompt]
        );
        let registry = crate::commands::registry();
        let id = registry.lookup(super::EXTENSION_ANSWER).unwrap();
        let mut chosen = |answer: &str| {
            let invocation = Invocation {
                answer: Some(answer),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let result = registry.execute(id, &mut ctx, Args::NONE);
            result.map_err(|e| match e {
                ExecuteError::Failed { error, .. } => error.message().to_owned(),
                other => panic!("{other}"),
            })
        };
        assert_eq!(chosen(" uBlock Origin Lite: settings "), Ok(()));
        assert_eq!(chosen(""), Err("No extension page was read".to_owned()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::ExtensionPage(
                "uBlock Origin Lite: settings".into()
            )]
        );
    }

    #[test]
    fn a_host_agents_may_open_or_show_is_read_then_forgotten_by_the_host() {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        /// A command, its prompt's answer command, what it asks, and what the answer asks.
        type Forget = (
            &'static str,
            &'static str,
            BrowserRequest,
            fn(String) -> BrowserRequest,
        );
        let forget: [Forget; 2] = [
            (
                "browser-agent-site-forget",
                super::AGENT_SITE_ANSWER,
                BrowserRequest::AgentSitesPrompt,
                BrowserRequest::ForgetAgentSite,
            ),
            (
                "browser-show-site-forget",
                super::SHOW_SITE_ANSWER,
                BrowserRequest::ShowSitesPrompt,
                BrowserRequest::ForgetShowSite,
            ),
        ];
        for (command, answer, prompt, forgotten) in forget {
            let mut editor = editor("text");
            let (result, _) = run(&mut editor, command, Args::NONE);
            assert_eq!(result, Ok(()));
            assert_eq!(editor.take_browser_requests(), [prompt]);
            let registry = crate::commands::registry();
            let id = registry.lookup(answer).unwrap();
            let mut chosen = |answer: &str| {
                let invocation = Invocation {
                    answer: Some(answer),
                    ..Invocation::default()
                };
                let mut ctx = Ctx::invoked(&mut editor, invocation);
                let result = registry.execute(id, &mut ctx, Args::NONE);
                result.map_err(|e| match e {
                    ExecuteError::Failed { error, .. } => error.message().to_owned(),
                    other => panic!("{other}"),
                })
            };
            assert_eq!(chosen(" localhost "), Ok(()));
            assert_eq!(chosen(""), Err("No host was read".to_owned()));
            assert_eq!(
                editor.take_browser_requests(),
                [forgotten("localhost".into())]
            );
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
        // The host asks, naming what it rolls back from, a CEF build or a dist.
        let (result, _) = run(&mut editor, "browser-rollback", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::RollBackQuestion]
        );
        let (result, _) = run(&mut editor, "dist-update-install", Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::InstallQuestion]
        );
    }
}
