//! Addresses and searches (ADR 0206, "Browsing", B4a): the prompt that reads an address or
//! words, completing over the browser's history, and what is made of what was typed: an
//! address taken as it is, a host opened over `https://`, or words sent to the search engine
//! `[browser] search` names. Then it opens in a new page, or in the page the prompt was opened
//! for (`go_page`, here as it acts on what was typed, beside `pages`' `open_page`).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - Only `http:`, `https:`, `data:` and `about:blank` open ([`page_address`], the one rule,
//!   which `pages` asks again before it opens a page); another scheme is refused, and the echo
//!   area, which agents do not read here, names it only if it is a plain one.
//! - What was typed is at most [`MAX_TYPED`] bytes, and a search's words are encoded whole into
//!   the engine's address, so that they are never read as more of it.
//! - The prompt gives what is typed, while anything is, until the person moves to a row: a
//!   row a site's address made never stands in for typed text unasked. It keeps no history of
//!   its own. Its rows are three groups, each under its title (ADR 0313): the person's open
//!   pages, the most recently used first, then the bookmarks, then the browser's history, each
//!   address once, in its first group. An agent's page and one withheld from agents are not
//!   among them, nor, for `o`, the page it goes in.
//! - An open page's address, chosen or typed whole, shows that page's buffer: it does not load
//!   again, for `o` or `O`.

use std::collections::HashSet;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::{BrowserRequest, CompletionStyle};

use super::super::App;
use super::names::scheme_of;
use super::tld::{in_root_zone, is_reserved};
use crate::commands::browser::page::GO_ANSWER;
use crate::commands::browser::{ADDRESS_HISTORY, OPEN_ANSWER};

/// The most bytes of an address or a search that open.
const MAX_TYPED: usize = 4096;
/// The address prompt's groups' titles (ADR 0313).
const OPEN_PAGES: &str = "Open pages";
const BOOKMARKS: &str = "Bookmarks";
const HISTORY: &str = "History";

/// Whether a page may open `address`: a web address, an inline page or a blank one (ADR 0206,
/// "Browsing").
pub(super) fn page_address(address: &str) -> bool {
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

/// The page address oso makes of `typed`, with `search`, the engine's address with `%s` where
/// the words go, or why it opens nothing.
pub(super) fn resolve(typed: &str, search: &str) -> Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("No address was read".into());
    }
    if typed.len() > MAX_TYPED {
        return Err(format!(
            "An address or a search is at most {MAX_TYPED} bytes"
        ));
    }
    let lower = typed.to_ascii_lowercase();
    let taken = ["http://", "https://", "data:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
        || lower == "about:blank";
    if taken {
        return Ok(typed.to_owned());
    }
    let words = typed.contains(char::is_whitespace);
    if !words && let Some(local) = host_like(typed) {
        let scheme = if local { "http" } else { "https" };
        return Ok(format!("{scheme}://{typed}"));
    }
    if !words && let Some(scheme) = scheme_of(typed) {
        return Err(if plain_scheme(scheme) {
            format!(
                "The browser does not open {}: addresses",
                scheme.to_ascii_lowercase()
            )
        } else {
            "The browser opens http:, https:, data: and about:blank only".into()
        });
    }
    Ok(search.replacen("%s", &encoded(typed), 1))
}

/// Whether `typed` reads as a host, with a port and a path or not, as `example.com`,
/// `localhost:8080/a` or `192.168.0.1`: `Some(true)` for this machine's own, opened over
/// `http://`, `Some(false)` for another, and `None` for anything else. A name's last label is a
/// top-level domain (`tld`), or, with a port, any word: a port says that it is an address. One
/// under a private or special-use domain may have `_` and a final `.`, as it must not be searched
/// for.
fn host_like(typed: &str) -> Option<bool> {
    let authority = typed.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '\\']) {
        return None;
    }
    let (host, has_port) = match authority.rsplit_once(':') {
        Some((host, port)) if !authority.starts_with('[') => {
            let port_ok =
                !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit());
            port_ok.then_some((host, true))?
        }
        _ => (authority, false),
    };
    let lower = host.to_ascii_lowercase();
    if matches!(lower.as_str(), "localhost" | "127.0.0.1") || lower.starts_with("[::1]") {
        return Some(true);
    }
    if is_ipv4(host) {
        return Some(false);
    }
    let name = lower.strip_suffix('.').unwrap_or(&lower);
    let labels: Vec<&str> = name.split('.').collect();
    let last = labels.last()?;
    let reserved = is_reserved(last);
    if name != lower && !reserved {
        return None;
    }
    let label_ok = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || (c == '_' && reserved))
    };
    let word = last.starts_with("xn--")
        || (last.chars().count() >= 2 && last.chars().all(char::is_alphabetic));
    let top_ok = reserved || in_root_zone(last) || (has_port && word);
    (labels.len() >= 2 && labels.iter().all(|label| label_ok(label)) && top_ok).then_some(false)
}

/// Whether `host` is four dotted numbers, each at most 255.
fn is_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.len() <= 3 && part.parse::<u8>().is_ok())
}

/// The rows of `rows`, an address, its title and its group's title each, in their order: each
/// address once, in its first group, and none empty.
fn grouped<'a>(rows: impl Iterator<Item = (&'a str, &'a str, &'static str)>) -> Arc<[Candidate]> {
    let mut seen = HashSet::new();
    rows.filter(|(address, ..)| !address.is_empty() && seen.insert(*address))
        .map(|(address, title, group)| Candidate::new(address, "", title).in_group(group))
        .collect()
}

/// Whether a scheme is short and plain enough to name in the echo area.
fn plain_scheme(scheme: &str) -> bool {
    scheme.len() <= 32
}

/// `words` encoded for a query: letters, digits and `-._~` as they are, a space as `+`, every
/// other byte as `%XX`.
fn encoded(words: &str) -> String {
    let mut out = String::with_capacity(words.len() * 3);
    for byte in words.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

impl App {
    /// What the address commands asked (B4a).
    pub(super) fn address_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::AddressPrompt { page } => self.read_address(page),
            BrowserRequest::Open(typed) => {
                self.browser.reading_for = None;
                if let Some(buffer) = self.open_page_at(&typed, None) {
                    return self.go_to_page(buffer);
                }
                if let Some(address) = self.page_address_typed(&typed) {
                    self.open_page(address);
                }
            }
            BrowserRequest::Go { page, typed } => {
                // The prompt was opened for another page than the one selected now.
                if self
                    .browser
                    .reading_for
                    .take()
                    .is_some_and(|read| read != page)
                {
                    self.editor
                        .echo("Another page is selected now: nothing was opened");
                    return;
                }
                if let Some(buffer) = self.open_page_at(&typed, Some(page)) {
                    return self.go_to_page(buffer);
                }
                if let Some(address) = self.page_address_typed(&typed) {
                    self.go_page(page, address);
                }
            }
            BrowserRequest::ClearHistory => {
                if self.browser.history.clear() {
                    self.editor.echo("Forgot the browser's history");
                } else {
                    self.editor.echo(
                        "Forgot the browser's history here; its file could not be read and is left as it is",
                    );
                }
            }
            _ => {}
        }
    }

    /// Opens the prompt for an address, completing over the history, for a new page with
    /// `None`, or for `page`, whose address `M-n` gives.
    fn read_address(&mut self, page: Option<BufferId>) {
        self.browser.history.take_read();
        let items = self.address_items(page);
        let (answer, label) = match page {
            Some(_) => (GO_ANSWER, "Go to URL or search: "),
            None => (OPEN_ANSWER, "Open URL or search: "),
        };
        let current = (page.and_then(|page| self.page_address_of(page)))
            .filter(|address| address.len() <= MAX_TYPED);
        let style = CompletionStyle {
            given_order: true,
            takes_input: true,
            ..CompletionStyle::default()
        };
        let opened = self
            .dispatcher
            .read_for_host(&mut self.editor, answer, |editor| {
                let prompt = editor.open_completion_as(label, ADDRESS_HISTORY, items, style)?;
                editor.prefer_typed_input();
                Ok(prompt)
            });
        if opened.is_some() {
            self.browser.reading_for = page;
        }
        if let (Some(prompt), Some(current)) = (opened, current) {
            self.editor.offer_prompt_default(prompt, current);
        }
        self.request_redraw();
    }

    /// The address prompt's rows, in their three groups, but the page of `except` (ADR 0313).
    fn address_items(&self, except: Option<BufferId>) -> Arc<[Candidate]> {
        let open = self.open_pages_by_recency();
        let open = (open.iter())
            .filter(|(buffer, ..)| Some(*buffer) != except)
            .map(|(_, address, title)| (address.as_str(), title.as_str(), OPEN_PAGES));
        let bookmarks =
            (self.browser.bookmarks.entries()).map(|(address, title)| (address, title, BOOKMARKS));
        let history = self.browser.history.candidates();
        let history =
            (history.iter()).map(|candidate| (candidate.text(), candidate.annotation(), HISTORY));
        grouped(open.chain(bookmarks).chain(history))
    }

    /// The person's open page, but `except`'s, whose address is what was typed, if one is.
    fn open_page_at(&self, typed: &str, except: Option<BufferId>) -> Option<BufferId> {
        let typed = typed.trim();
        (self.open_pages_by_recency().into_iter())
            .find(|(buffer, address, _)| Some(*buffer) != except && address == typed)
            .map(|(buffer, ..)| buffer)
    }

    /// Opens `address` in `buffer`'s page: at once if its browser is open, else once it opens.
    /// A site for Brave opens there, the page staying.
    fn go_page(&mut self, buffer: BufferId, address: String) {
        if self.sent_to_brave(&address) {
            return;
        }
        let found = {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let page = (engine.pages.iter_mut())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing);
            match (page, &engine.cef) {
                (Some(page), Some(cef)) if let Some(id) = page.id => {
                    cef.load(id, &address);
                    true
                }
                (Some(page), _) => {
                    page.aim(address);
                    true
                }
                (None, _) => false,
            }
        };
        if !found {
            self.editor.echo("The page is not open");
        }
        self.write_page_placeholders();
        self.request_redraw();
    }

    /// The address `buffer`'s page shows, if it has one.
    pub(super) fn page_address_of(&self, buffer: BufferId) -> Option<String> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.buffer == buffer && !page.gone)
            .map(|page| page.address().to_owned())
            .filter(|address| !address.is_empty())
    }

    /// The page address `typed` makes, or `None` once the echo area said why it opens nothing.
    /// What it says may hold what was typed, so agents do not read it.
    fn page_address_typed(&mut self, typed: &str) -> Option<String> {
        match resolve(typed, self.configuration.browser_search()) {
            Ok(address) if page_address(&address) => Some(address),
            Ok(_) => {
                self.editor
                    .message("The browser's search engine gave no page address");
                None
            }
            Err(why) => {
                self.editor.echo_withheld_text(why);
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
