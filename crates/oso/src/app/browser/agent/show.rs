//! An agent's `browser_show` (ADR 0206, "An agent shows the person a page", the author's
//! choices, as amended 2026-12-05): it asks the person to open an address in a page of their
//! own, with their cookies, sign-ins, history and extensions, as an agent's own pages never are
//! and show in no window. The person is asked `y` or `n`, and shown the whole address as it
//! will load, as the site gets it with their cookies; `y` opens it in a window split off the
//! selected one, the selection staying, and lets agents show them its host from now on
//! (`remembered`'s `SHOW_SITES`), or opens it in Brave for a site the person sends there.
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
//! - A host the person let agents show them opens unasked, once the browser runs, at most one
//!   page each [`UNASKED_EVERY`] across every connection: a call sooner is refused, to try
//!   again, so agents cannot split the person's windows as fast as they call. Only that host,
//!   not its subdomains; a site for Brave, and the browser's start, are asked about every time.
//!   `n` keeps nothing: the same address is asked about again.
//! - A host on the person's own machine is never kept (`keepable`), as it is kept with no
//!   port: a `y` to one local server would let every other one.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::json;

use super::super::super::App;
use super::super::Echo;
use super::super::Phase;
use super::super::sites::Label;
use super::start::{Asked, Wants};
use crate::channel::{Connection, Reply};

/// The verbs after `y` and `n` when the host is not kept.
pub(super) const VERBS: [&str; 2] = ["open", "refuse"];

/// The verbs after `y` and `n` when `y` keeps the host.
pub(super) const KEEP_VERBS: [&str; 2] = ["remember", "refuse"];

/// The least time between two pages shown unasked, by any connection (the author,
/// 2026-12-05).
const UNASKED_EVERY: Duration = Duration::from_secs(2);

/// The most characters of an address's host and port.
const MOST_HOST: usize = 100;

/// The most characters of an address after its host and port.
const MOST_AFTER_HOST: usize = 120;

/// What the agent is told when the question would not show the whole address.
const TOO_LONG: &str = "the address is too long for the person's window to show it whole in the question: give a shorter one";

/// What the agent is told when it showed a page unasked a moment ago.
const TOO_SOON: &str = "you showed the person a page a moment ago: try again in a moment";

/// What the agent is told once the person's page opened.
const THEIRS: &str = "Shown to the person in a page of theirs. It is theirs, not yours: you cannot read, act on or close it. If you need to, ask them to lend it (browser-lend-page).";

impl App {
    /// `browser_show` of `address`: shows it unasked if the person let agents show its host,
    /// else asks the person, once they are free, unless it is refused.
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
                _ => Ok((host, brave)),
            }
        });
        let (host, brave) = match judged {
            Ok(judged) => judged,
            Err(why) => {
                // Only its host, as ASCII: the rest is the agent's own text.
                let host =
                    super::super::names::host_of(&address).unwrap_or_else(|| "an address".into());
                self.editor.browser_log(&format!(
                    "{}  browser_show refused  {host}",
                    self.agent_log_time()
                ));
                let _ = reply.send(Err(why));
                return;
            }
        };
        self.browser.agent.shown.take_read();
        let keepable = keepable(&host);
        let kept = keepable && self.browser.agent.shown.holds(&host);
        let off = matches!(self.browser.engine.borrow().phase, Phase::Off);
        match route(kept, keepable, brave, off) {
            Route::Ask { keep } => self.ask_to_start_for_agent(Asked {
                connection,
                address,
                reply,
                wants: Wants::Show { host, brave, keep },
            }),
            Route::Unasked => {
                let now = Instant::now();
                if too_soon(self.browser.agent.shown_unasked, now) {
                    self.agent_log(&format!(
                        "browser_show: {host} refused, as a page was shown unasked a moment ago"
                    ));
                    let _ = reply.send(Err(TOO_SOON.into()));
                    return;
                }
                self.browser.agent.shown_unasked = Some(now);
                self.agent_shown(connection, address, &host, Shown::Unasked, reply);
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

    /// The person said `y` to showing `address`, of `host`, or let agents show `host` before:
    /// it opens as their page, or in Brave. The page goes to the area of `connection`'s
    /// session's space while that space is away (ADR 0253), else to the side in front.
    pub(super) fn agent_shown(
        &mut self,
        connection: Connection,
        address: String,
        host: &str,
        how: Shown,
        reply: Sender<Reply>,
    ) {
        let brave = how == Shown::InBrave;
        let away = if brave {
            None
        } else {
            self.session_space_away(connection)
        };
        let opened = match (brave, away.clone()) {
            (true, _) => self.sent_to_brave(&address),
            // In its space's area, the front left as it is.
            (false, Some((side, at))) => self.open_page_in_space(address, side, at),
            // A person's page, named as theirs are, the echo area naming its host.
            (false, None) => self.open_page_in_area(address, Echo::Shown, None),
        };
        if !opened {
            self.agent_log(&format!("browser_show: {host} did not open"));
            let _ = reply.send(Err("the page did not open".into()));
            return;
        }
        if how == Shown::Keep {
            let kept = self.browser.agent.shown.add(host);
            self.agent_log(&format!("browser_show: the person let agents show {host}"));
            self.editor.browser_log(&format!(
                "{}  agents may show you {host} from now on",
                self.agent_log_time()
            ));
            if !kept {
                let said = (Label::default().site(host))
                    .say(" is shown, but agents are not let show it from now on: too many hosts");
                self.editor.message(self.noticed(&said));
            }
        }
        let place = match how {
            Shown::InBrave => " in Brave",
            Shown::Unasked => ", unasked, as they let agents show it",
            Shown::Keep | Shown::Once => "",
        };
        let place = match away {
            Some((_, at)) => {
                let space = super::super::names::one_line(&self.space_label(at));
                format!("{place} in space {space}")
            }
            None => place.to_owned(),
        };
        self.agent_log(&format!("browser_show: {host} shown to the person{place}"));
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

/// How a `browser_show` the judge let goes.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// The person let agents show its host, and the browser runs: it opens unasked.
    Unasked,
    /// The person is asked, and `y` lets agents show its host from now on if `keep`.
    Ask { keep: bool },
}

/// How a `browser_show` of a host goes: `kept` if the person let agents show it, `keepable`
/// if it may be kept, `brave` if it is a site for Brave, `off` if the browser has not started.
fn route(kept: bool, keepable: bool, brave: bool, off: bool) -> Route {
    // A site for Brave is asked about every time, and kept for nothing; the browser's start
    // is the person's every time (B6a), so a kept host asks while it has not started.
    if brave || (kept && off) {
        Route::Ask { keep: false }
    } else if kept && keepable {
        Route::Unasked
    } else {
        Route::Ask { keep: keepable }
    }
}

/// Whether agents may be let show the person `host`, as `oso_browser::agent_host` gives it,
/// from now on: not a host on the person's own machine (the author, 2026-12-05), which is kept
/// with no port. Read as Chromium would: any name under `localhost`, every address of
/// `127.0.0.0/8`, the unspecified ones, and an IPv4 address in a form other than four decimal
/// parts, which Chromium reads (`127.1`, `0x7f.1`, `2130706433`), are never kept. In a dev
/// build, `OSO_DEV_SHOW_KEEP_HOST` names one such host that is, for a check in the app.
fn keepable(host: &str) -> bool {
    #[cfg(feature = "dev")]
    if std::env::var("OSO_DEV_SHOW_KEEP_HOST").is_ok_and(|kept| kept == host) {
        return true;
    }
    !on_this_machine(host)
}

/// Whether `host`, in ASCII and lowercased, is on the person's own machine as Chromium reads
/// hosts: any name under `localhost`, every address of `127.0.0.0/8` and `::1`, the
/// unspecified ones, an IPv4 address mapped into IPv6, and an IPv4 address in a form other
/// than four decimal parts (`127.1`, `0x7f.1`, `2130706433`). A name a resolver maps there is
/// not known.
pub(super) fn on_this_machine(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    let local_v4 = |ip: Ipv4Addr| ip.is_loopback() || ip.is_unspecified();
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        // One that is no address is taken as the machine's, as before: never kept or read.
        return inner.parse::<Ipv6Addr>().ok().is_none_or(|ip| {
            ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4().is_some_and(local_v4)
        });
    }
    // A host whose last part is a number is an IPv4 address to Chromium (WHATWG URL).
    if is_numeric(host) {
        return host.parse::<Ipv4Addr>().ok().is_none_or(local_v4);
    }
    false
}

/// Whether Chromium reads `host` as an IPv4 address: its last part is a number, decimal or
/// `0x` hexadecimal (WHATWG URL).
pub(super) fn is_numeric(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or(host);
    !last.is_empty()
        && (last.bytes().all(|b| b.is_ascii_digit())
            || last
                .strip_prefix("0x")
                .or_else(|| last.strip_prefix("0X"))
                .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit())))
}

/// Whether the page last shown unasked, at `last`, is too recent for another `now`.
fn too_soon(last: Option<Instant>, now: Instant) -> bool {
    last.is_some_and(|at| now.saturating_duration_since(at) < UNASKED_EVERY)
}

/// How a page is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    /// The person said `y`, and agents may show its host from now on.
    Keep,
    /// The person said `y` to it alone.
    Once,
    /// The person said `y`, and it opens in Brave.
    InBrave,
    /// The person let agents show its host before.
    Unasked,
}

impl Shown {
    /// How a page the person said `y` to is shown.
    pub(super) fn answered(brave: bool, keep: bool) -> Self {
        match (brave, keep) {
            (true, _) => Self::InBrave,
            (false, true) => Self::Keep,
            (false, false) => Self::Once,
        }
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

/// The question about showing `address`, of `host`, which [`shown_host`] let, for the agent
/// `name`: to start the browser too if `start`, to let agents show `host` from now on if
/// `keep`, or to open it in Brave if `brave`.
pub(super) fn question(
    name: &str,
    address: &str,
    host: &str,
    start: bool,
    brave: bool,
    keep: bool,
) -> String {
    // In few words, to fit a frame 800 pixels wide (the author, 2026-12-05): "signed in as
    // you" says the page is the person's.
    match (brave, start, keep) {
        (true, ..) => format!("{name} wants to open {address} in Brave. Open it?"),
        (false, true, true) => format!(
            "{name} wants to show you {address}, signed in as you. Start the browser, open it, and let agents show you {host} from now on?"
        ),
        (false, true, false) => format!(
            "{name} wants to show you {address}, signed in as you. Start the browser and open it?"
        ),
        (false, false, true) => format!(
            "{name} wants to show you {address}, signed in as you. Open it, and let agents show you {host} from now on?"
        ),
        (false, false, false) => {
            format!("{name} wants to show you {address}, signed in as you. Open it?")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        KEEP_VERBS, MOST_AFTER_HOST, MOST_HOST, Route, Shown, UNASKED_EVERY, VERBS, keepable,
        question, route, shown_host, too_soon,
    };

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
        let host = "github.com";
        let asked = question("\"claude\" (pid 1)", address, host, false, false, true);
        assert_eq!(
            asked,
            "\"claude\" (pid 1) wants to show you https://github.com/o/r/pull/1, signed in as you. Open it, and let agents show you github.com from now on?"
        );
        assert_eq!(
            question("a", address, host, false, false, false),
            "a wants to show you https://github.com/o/r/pull/1, signed in as you. Open it?"
        );
        assert_eq!(
            question("a", address, host, true, false, true),
            "a wants to show you https://github.com/o/r/pull/1, signed in as you. Start the browser, open it, and let agents show you github.com from now on?"
        );
        assert_eq!(
            question("a", address, host, true, false, false),
            "a wants to show you https://github.com/o/r/pull/1, signed in as you. Start the browser and open it?"
        );
        assert_eq!(
            question("a", address, host, true, true, false),
            "a wants to open https://github.com/o/r/pull/1 in Brave. Open it?"
        );
    }

    /// In the frame an 800 pixel window gives, 99 columns, whose question float is 68 columns
    /// wide, every question shows whole, the longest address `shown_host` lets included, as a
    /// question takes the rows it needs, for the longest name an agent outside oso is given and
    /// the longest a session's is cut to.
    #[test]
    fn every_question_fits_an_800_pixel_frame() {
        let mut editor = oso_core::editor::Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 37,
            columns: 99,
        });
        let host = format!("{}.example", "a".repeat(MOST_HOST - 8));
        let address = format!("https://{host}/{}", "x".repeat(MOST_AFTER_HOST - 1));
        assert!(shown_host(&address).is_ok(), "{address}");
        let session = crate::channel::question::session(&"s".repeat(50));
        for name in ["\"claude\" (pid 99999)", session.as_str()] {
            for (start, brave, keep) in [
                (false, false, true),
                (true, false, true),
                (false, false, false),
                (true, false, false),
                (false, true, false),
            ] {
                let asked = question(name, &address, &host, start, brave, keep);
                let verbs = if keep { KEEP_VERBS } else { VERBS };
                assert!(editor.agent_question_fits(&asked, verbs), "{asked}");
            }
        }
        let keeps = question(session.as_str(), &address, &host, true, false, true);
        editor
            .ask_for_agent(&keeps, "exit-now", KEEP_VERBS)
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        let layout = editor.prompt_layout().unwrap();
        assert_eq!(layout.regions.outer.columns, 68);
        assert!(!layout.label_cut);
    }

    #[test]
    fn only_a_kept_host_shows_unasked_and_only_once_the_browser_runs() {
        // (kept, keepable, brave, off)
        assert_eq!(route(true, true, false, false), Route::Unasked);
        assert_eq!(route(true, true, false, true), Route::Ask { keep: false });
        assert_eq!(route(true, true, true, false), Route::Ask { keep: false });
        assert_eq!(route(true, false, false, false), Route::Ask { keep: false });
        assert_eq!(route(false, true, true, false), Route::Ask { keep: false });
        assert_eq!(route(false, true, false, false), Route::Ask { keep: true });
        assert_eq!(route(false, true, false, true), Route::Ask { keep: true });
        assert_eq!(
            route(false, false, false, false),
            Route::Ask { keep: false }
        );
        assert_eq!(route(false, false, false, true), Route::Ask { keep: false });
        assert_eq!(Shown::answered(true, false), Shown::InBrave);
        assert_eq!(Shown::answered(false, true), Shown::Keep);
        assert_eq!(Shown::answered(false, false), Shown::Once);
    }

    #[test]
    fn a_host_on_the_persons_own_machine_is_never_kept() {
        for host in [
            "localhost",
            "localhost.",
            "app.localhost",
            "127.0.0.1",
            "127.8.9.10",
            "0.0.0.0",
            "127.1",
            "0x7f.1",
            "2130706433",
            "0x7f000001",
            "999",
            "[::1]",
            "[::]",
            "[0:0:0:0:0:0:0:1]",
            "[::ffff:127.0.0.1]",
            "[not-an-address]",
        ] {
            assert!(!keepable(host), "{host}");
        }
        for host in [
            "github.com",
            "gist.github.com",
            "localhost.example",
            "example.com.",
            "93.184.216.34",
            "[2001:db8::1]",
            "1.example",
        ] {
            assert!(keepable(host), "{host}");
        }
    }

    #[test]
    fn a_page_shows_unasked_at_most_once_each_two_seconds() {
        let at = Instant::now();
        assert!(!too_soon(None, at));
        assert!(too_soon(Some(at), at));
        assert!(too_soon(
            Some(at),
            at + UNASKED_EVERY - Duration::from_millis(1)
        ));
        assert!(!too_soon(Some(at), at + UNASKED_EVERY));
        // A clock that seems to go back counts as no time.
        assert!(too_soon(Some(at + Duration::from_secs(1)), at));
        assert_eq!(UNASKED_EVERY, Duration::from_secs(2));
    }
}
