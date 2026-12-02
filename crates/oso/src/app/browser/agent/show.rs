//! An agent's `browser_show` (ADR 0206, "An agent shows the person a page", the author's
//! choices): it asks the person to open an address in a page of their own, with their cookies,
//! sign-ins, history and extensions, as an agent's own pages never are and show in no window.
//! The person is asked every time, `y` or `n`, and shown the whole address as it will load, as
//! the site gets it with their cookies; `y` opens it in a window split off the selected one,
//! the selection staying, or in Brave for a site the person sends there.
//!
//! Must not depend on: CEF's own types; the page is the person's, opened as theirs are.
//!
//! - Only an `https:` address, or `http:` on the person's own machine, with no user or password
//!   and a host of plain ASCII (`oso_browser::agent_host`), is shown; the host and port are at
//!   most [`MOST_HOST`] characters, and what comes after them at most [`MOST_AFTER_HOST`], each
//!   printable ASCII with no space or backslash, so the question shows all of it, with nothing
//!   of the agent's that reads as oso's words. `[browser] agent_sites` plays no part.
//! - The question waits as `browser_open`'s do (`start`), one at a time with them. When it
//!   would open, it is not asked if the frame as it is would cut it: the agent is told to give
//!   a shorter address.
//! - The agent gets no page: it cannot read, act on or close it, unless the person lends it.
//! - Nothing is remembered of an answer: the next `browser_show` asks again.

use std::sync::mpsc::Sender;

use serde_json::json;

use super::super::super::App;
use super::super::Echo;
use super::start::{Asked, Wants};
use crate::channel::{Connection, Reply};

/// The verbs after `y` and `n`.
pub(super) const VERBS: [&str; 2] = ["open", "refuse"];

/// The most characters of an address's host and port.
const MOST_HOST: usize = 100;

/// The most characters of an address after its host and port.
const MOST_AFTER_HOST: usize = 120;

/// What the agent is told when the question would not show the whole address.
const TOO_LONG: &str = "the address is too long for the person's window to show it whole in the question: give a shorter one";

/// What the agent is told once the person's page opened.
const THEIRS: &str = "Shown to the person in a page of theirs. It is theirs, not yours: you cannot read, act on or close it. If you need to, ask them to lend it (browser-lend-page).";

impl App {
    /// `browser_show` of `address`: asks the person, once they are free, unless it is refused.
    pub(super) fn agent_show(
        &mut self,
        connection: Connection,
        address: String,
        reply: Sender<Reply>,
    ) {
        let judged = shown_host(&address).and_then(|host| {
            let sites = self.configuration.brave_sites();
            let brave = oso_browser::brave_site(&address, sites).is_some();
            match self.browser_off_for_agents() {
                Some(why) if !brave => Err(why),
                _ => Ok(Wants::Show { host, brave }),
            }
        });
        match judged {
            Ok(wants) => self.ask_to_start_for_agent(Asked {
                connection,
                address,
                reply,
                wants,
            }),
            Err(why) => {
                // Only its host, as ASCII: the rest is the agent's own text.
                let host =
                    super::super::names::host_of(&address).unwrap_or_else(|| "an address".into());
                self.editor.browser_log(&format!(
                    "{}  browser_show refused  {host}",
                    self.agent_log_time()
                ));
                let _ = reply.send(Err(why));
            }
        }
    }

    /// `asked`'s question would be cut in the frame as it is: it is not asked, and the agent is
    /// told to give a shorter address.
    pub(super) fn agent_show_too_long(&mut self, asked: Asked) {
        let host = match &asked.wants {
            Wants::Show { host, .. } => host.as_str(),
            Wants::Open { .. } => "an address",
        };
        self.agent_log(&format!(
            "browser_show: {host} not asked, as its question would not show whole"
        ));
        let _ = asked.reply.send(Err(TOO_LONG.into()));
    }

    /// The person said `y` to showing `address`, of `host`: it opens as their page, or in
    /// Brave if `brave`.
    pub(super) fn agent_shown(
        &mut self,
        address: String,
        host: &str,
        brave: bool,
        reply: Sender<Reply>,
    ) {
        let opened = if brave {
            self.sent_to_brave(&address)
        } else {
            // A person's page, named as theirs are, the echo area naming its host.
            self.open_page_in_split(address, Echo::Shown, None)
        };
        if !opened {
            self.agent_log(&format!("browser_show: {host} did not open"));
            let _ = reply.send(Err(
                "the page did not open: the selected window had no room to split".into(),
            ));
            return;
        }
        let place = if brave { " in Brave" } else { "" };
        self.agent_log(&format!("browser_show: the person opened {host}{place}"));
        self.editor.browser_log(&format!(
            "{}  {host} shown to the person{place}",
            self.agent_log_time()
        ));
        let mut answer = json!({ "shown": true, "host": host, "note": THEIRS });
        if brave {
            answer["in"] = json!("Brave");
        }
        let _ = reply.send(Ok(answer));
    }
}

/// The host of `address`, an address `browser_show` may show, or why it is refused.
pub(super) fn shown_host(address: &str) -> Result<String, String> {
    let host = oso_browser::agent_host(address).ok_or(
        "only an https address, or http on the person's own machine, is shown, with no user or password and a host of plain ASCII: give a host in other letters in its xn-- form",
    )?;
    let plain = |c: char| c.is_ascii_graphic() && c != '\\';
    if !address.chars().all(plain) {
        return Err("an address is shown only in printable ASCII, with no space or backslash: percent-encode the rest".into());
    }
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let after = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if after > MOST_HOST {
        return Err(format!(
            "a host and port are at most {MOST_HOST} characters"
        ));
    }
    if rest.len() - after > MOST_AFTER_HOST {
        return Err(format!(
            "what comes after the host is at most {MOST_AFTER_HOST} characters: give a shorter address"
        ));
    }
    Ok(host)
}

/// The question about showing `address`, which [`shown_host`] let, for the agent `name`: to
/// start the browser too if `start`, or to open it in Brave if `brave`.
pub(super) fn question(name: &str, address: &str, start: bool, brave: bool) -> String {
    if brave {
        format!("{name} wants to open {address} in Brave. Open it?")
    } else if start {
        format!(
            "{name} wants to start the browser and show you {address} as your page, signed in as you. Start it and open it in a new window?"
        )
    } else {
        format!(
            "{name} wants to show you {address} as your page, signed in as you. Open it in a new window?"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST_AFTER_HOST, MOST_HOST, question, shown_host};

    #[test]
    fn only_a_plain_address_the_question_shows_whole_is_shown() {
        for (address, host) in [
            ("https://github.com/o/r/pull/1", "github.com"),
            ("HTTPS://GitHub.com/o/r/pull/1?tab=files#x", "github.com"),
            ("http://127.0.0.1:8000/a%20b", "127.0.0.1"),
            ("http://localhost/", "localhost"),
            ("https://xn--bcher-kva.example/", "xn--bcher-kva.example"),
        ] {
            assert_eq!(shown_host(address).as_deref(), Ok(host), "{address}");
        }
        let long_path = format!("https://a.example/{}", "x".repeat(MOST_AFTER_HOST - 1));
        assert!(shown_host(&long_path).is_ok());
        let long_host = format!("https://{}.example/", "a".repeat(MOST_HOST));
        for address in [
            "http://example.com/",
            "https://user:pass@example.com/",
            "https://bücher.example/",
            "https://example.com/a b",
            "https://example.com/\u{202e}x",
            "https://example.com/a\\b",
            "https://example.com/\nOpen it?",
            "file:///etc/hosts",
            "data:text/html,x",
            "javascript:alert(1)",
            &format!("{long_path}x"),
            &long_host,
        ] {
            assert!(shown_host(address).is_err(), "{address}");
        }
    }

    #[test]
    fn the_question_names_the_agent_and_the_whole_address() {
        let address = "https://github.com/o/r/pull/1";
        let asked = question("\"claude\" (pid 1)", address, false, false);
        assert_eq!(
            asked,
            "\"claude\" (pid 1) wants to show you https://github.com/o/r/pull/1 as your page, signed in as you. Open it in a new window?"
        );
        assert!(question("a", address, true, false).contains("start the browser"));
        assert_eq!(
            question("a", address, true, true),
            "a wants to open https://github.com/o/r/pull/1 in Brave. Open it?"
        );
    }
}
