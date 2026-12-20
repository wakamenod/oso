//! What opening an address a person asked for does, for a native session's reply (ADR 0198)
//! and a terminal's OSC 8 link (ADR 0120, "OSC 52 writes and links, as amended"): one rule for
//! both, so neither drifts from the other.
//!
//! Must not depend on: where the address was found; the caller says whether its text showed
//! it, where a process would start, and how the echo area may say it.
//!
//! - In a build with the browser, a plain `https` or `http` address opens in oso's browser
//!   (ADR 0206), in a new page buffer in a window split off the selected one, the selection
//!   staying (ADR 0198, as amended); a site for Brave opens there. Else a plain `https` one
//!   opens with the system's opener, kept out of the spawn line's log, as what it came from is
//!   withheld from agents, and a plain `http` one is copied.
//! - A hidden target (a link's, not its text), when `http`, could reach this machine or its
//!   network with no address shown first, and an address whose host a browser reads as another
//!   than it shows ([`unclear_host`]), are copied. One that is not plain is only said, or, for
//!   a terminal's link, said and copied ([`Others`]).
//! - The echo area shows the address with its scheme and host whole ([`shown_address`]).

use std::path::Path;

use crate::app::App;
#[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
use crate::app::UserEvent;
use crate::git::printable;

/// The longest address the echo area shows, a host apart, which shows whole.
pub(in crate::app) const MAX_SHOWN: usize = 200;

/// An address a person asked to open, and what came with it.
#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct Asked<'a> {
    pub address: &'a str,
    /// A link's target, which its text did not show.
    pub hidden: bool,
    /// Where the system's opener starts.
    #[cfg_attr(
        all(feature = "browser", target_os = "macos", target_arch = "aarch64"),
        expect(dead_code, reason = "oso's browser opens it; no process starts")
    )]
    pub directory: Option<&'a Path>,
    /// What it was found in is secret: a copy of it is too.
    pub secret: bool,
    /// What the echo area says of it stays out of what the control socket and the agent
    /// channel read.
    pub withheld: bool,
    pub others: Others,
}

/// What becomes of an address that is not plain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Others {
    /// Only said, as a reply's (ADR 0198).
    Said,
    /// Said and copied, as a terminal's link (ADR 0120, Q7b as amended).
    Copied,
}

/// What opening an address does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Act {
    /// Opens it, a plain one of this scheme.
    Open(Plain),
    /// Copies it, which opening is not for, and says why.
    Copy(&'static str),
    /// Only says it: not a plain address.
    Say,
}

/// A plain address's scheme: `https`, or `http`, which is plain as its `https` twin would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Plain {
    Https,
    Http,
}

impl App {
    /// Opens `asked`'s address as [`act`] says: as `open_address` does, else copies it, or
    /// says it.
    pub(in crate::app) fn open_asked_address(&mut self, asked: Asked<'_>) {
        let shown = shown_address(asked.address);
        match act(asked.address, asked.hidden) {
            Act::Open(plain) => self.open_address(asked, shown, plain),
            Act::Copy(why) => self.copy_address(asked, &format!("{why}; copied {shown}")),
            Act::Say if asked.others == Others::Copied => {
                let said = format!("Not opened, not a plain https address; copied {shown}");
                self.copy_address(asked, &said);
            }
            Act::Say => self.say_address(
                format!("Not opened, not a plain address: {shown}"),
                asked.withheld,
            ),
        }
    }

    /// Puts `asked`'s address in the kill ring and the clipboard, secret if what it came from
    /// is, and says `said`.
    pub(in crate::app) fn copy_address(&mut self, asked: Asked<'_>, said: &str) {
        self.editor.kill_new(asked.address, asked.secret);
        self.write_clipboard();
        self.say_address(said.to_owned(), asked.withheld);
    }

    /// Says `said` in the echo area, out of what agents read if `withheld`.
    pub(in crate::app) fn say_address(&mut self, said: String, withheld: bool) {
        if withheld {
            self.editor.echo_withheld_text(said);
        } else {
            self.editor.echo(said);
        }
    }

    /// Opens `asked`'s address, a plain `http` or `https` one, in oso's browser, in the browser
    /// area, the selection staying (ADR 0206, ADR 0234); a site for Brave opens there.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    fn open_address(&mut self, asked: Asked<'_>, shown: String, _: Plain) {
        let echo = if asked.withheld {
            crate::app::browser::Echo::Withheld
        } else {
            crate::app::browser::Echo::Shown
        };
        self.open_page_in_area(
            asked.address.to_owned(),
            echo,
            Some(
                crate::app::browser::Label::default()
                    .say("Opening ")
                    .address(&shown),
            ),
        );
    }

    /// Opens `asked`'s address, a plain `https` one, with the system's opener, on a thread of
    /// its own; copies a plain `http` one.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    fn open_address(&mut self, asked: Asked<'_>, shown: String, plain: Plain) {
        if plain == Plain::Http {
            return self.copy_address(asked, &format!("Not https, so not opened; copied {shown}"));
        }
        let url = asked.address.to_owned();
        let directory = asked.directory.map(Path::to_path_buf);
        let (waker, withheld) = (self.waker.clone(), asked.withheld);
        let said = shown.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-address-open".into())
            .spawn(move || {
                let child = oso_platform::process::open_link_unlogged(&url, directory.as_deref());
                let said = crate::app::opener::opened(child, &said);
                waker.send(UserEvent::AddressOpened { said, withheld });
            });
        match spawned {
            Ok(_) => self.say_address(format!("Opening {shown}"), withheld),
            Err(e) => self.say_address(format!("Cannot open {shown}: {e}"), withheld),
        }
    }
}

/// What opening `address` does, a link's hidden target if `hidden`: a plain one opens, but a
/// hidden `http` target, and one whose host a browser would read as another than it shows,
/// are copied.
pub(in crate::app) fn act(address: &str, hidden: bool) -> Act {
    let Some(plain) = plain(address) else {
        return Act::Say;
    };
    if hidden && plain == Plain::Http {
        Act::Copy("A link's hidden http target is not opened")
    } else if unclear_host(address) {
        Act::Copy("Its host does not read plainly, so not opened")
    } else {
        Act::Open(plain)
    }
}

/// Whether the host of `address`, a plain one, is one a browser reads as another than it
/// shows: one with a `%` escape, or a number but four decimal parts each at most 255 with no
/// leading zero, as `http://2130706433/` or `http://0x7f.1/`, which are `127.0.0.1`.
pub(in crate::app) fn unclear_host(address: &str) -> bool {
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    if host.contains('%') {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let parts: Vec<&str> = host.split('.').collect();
    // A browser reads a host as an IPv4 address when its last part is a number: decimal, octal
    // or `0x` hexadecimal.
    let number = |part: &str| {
        part.bytes().all(|b| b.is_ascii_digit()) && !part.is_empty()
            || part.get(..2).is_some_and(|x| x.eq_ignore_ascii_case("0x"))
    };
    if !parts.last().is_some_and(|last| number(last)) {
        return false;
    }
    let decimal = |part: &&str| {
        (1..=3).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part.len() == 1 || !part.starts_with('0'))
            && part.parse::<u16>().is_ok_and(|n| n <= 255)
    };
    !(parts.len() == 4 && parts.iter().all(decimal))
}

/// Whether `address` is a plain one, as `open_link` takes it, and of which scheme.
pub(in crate::app) fn plain(address: &str) -> Option<Plain> {
    if crate::vcs::pr::is_plain_link(address) {
        return Some(Plain::Https);
    }
    address
        .strip_prefix("http://")
        .is_some_and(|rest| crate::vcs::pr::is_plain_link(&format!("https://{rest}")))
        .then_some(Plain::Http)
}

/// `address` for the echo area: its scheme and host whole, which say where it leads, and of
/// the rest what fits in [`MAX_SHOWN`].
pub(in crate::app) fn shown_address(address: &str) -> String {
    let after = address.find("://").map_or(0, |at| at + 3);
    let host = address[after..]
        .find(['/', '?', '#'])
        .map_or(address.len(), |at| after + at);
    let head = printable(&address[..host], usize::MAX);
    let room = MAX_SHOWN.saturating_sub(head.chars().count()).max(16);
    head + &printable(&address[host..], room)
}

#[cfg(test)]
mod tests;
