//! `[browser]`: whether oso looks for a new CEF build about once a day (ADR 0206, "Updates and
//! signing"), how many hidden pages stay open (ADR 0206, "Pages", B2b), the search engine
//! words typed for an address go to (B4a), which of oso's extensions load (B5), the sites
//! that open in Brave rather than in oso (B4f), the sites the agent's pages may load (B6a),
//! the sites whose pages of the person's every agent may read (ADR 0293),
//! whether CEF starts ahead of the first page ("Starting ahead"), the calendar's address
//! (ADR 0253), and the person's own extensions (`own`, ADR 0311). Read in every
//! build, so that one file serves builds with and without the `browser` feature; only a build
//! with it acts on it.
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

mod own;

pub use own::OwnExtension;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(crate) use own::{is_id, is_package};

/// `[browser]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browser {
    /// `update`: `Some(true)` for `"daily"`, the default, which looks for a new CEF build and
    /// new versions of the extensions about once a day; `Some(false)` for `"off"`, which never
    /// looks on its own, while `browser-update-check` still does when asked.
    pub update: Option<bool>,
    /// `hidden_pages`: how many pages shown in no window stay open, from 0 to
    /// [`MOST_HIDDEN_PAGES`]; past it, the one hidden longest closes, to load again when shown.
    pub hidden_pages: Option<usize>,
    /// `search`: the search engine's address, `https://` with `%s` once where the words go.
    pub search: Option<String>,
    /// `extensions`: which of [`EXTENSIONS`] load, each once, in the file's order; an empty
    /// list loads none.
    pub extensions: Option<Vec<String>>,
    /// `brave_sites`: the hosts that open in Brave, not in oso, each with its subdomains, in
    /// ASCII and lowercased, each once, at most [`MOST_BRAVE_SITES`].
    pub brave_sites: Option<Vec<String>>,
    /// `agent_sites`: the hosts an agent's pages may load, each with its subdomains, in ASCII
    /// and lowercased, each once, at most [`MOST_BRAVE_SITES`] (B6a). None, unless listed.
    pub agent_sites: Option<Vec<String>>,
    /// `agent_read_sites`: the sites whose pages of the person's every agent let in may read,
    /// and take a picture of, unlent (ADR 0293): each `"*"` alone, for every `https:` site but
    /// the person's own machine, or a host with its subdomains, perhaps with a port, as
    /// [`read_site_entry`] takes it, each once, at most [`MOST_BRAVE_SITES`]. None, unless
    /// listed. Applied only from oso's start, once the person said `y` to it.
    pub agent_read_sites: Option<Vec<String>>,
    /// `start`: whether CEF starts ahead of the first page, once oso has had no input for a
    /// while; unless it says, it does for a person who uses the browser.
    pub start: Option<BrowserStart>,
    /// `calendar`: the address `browser-calendar` shows, `https://` (ADR 0253).
    pub calendar: Option<String>,
    /// `[[browser.own_extensions]]`: the person's own extensions (ADR 0311), each once, at most
    /// [`own::MOST_OWN`]. None, unless named. Applied only from oso's start, each once the person
    /// said `y` to it.
    pub own_extensions: Option<Vec<OwnExtension>>,
}

/// `[browser] start` (ADR 0206, "Starting ahead").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserStart {
    /// `"ahead"`: CEF starts ahead whether the browser was used lately or not.
    Ahead,
    /// `"first-page"`: CEF starts only when a page asks for it.
    FirstPage,
}

/// The extensions oso may load, by their names in `extensions` (ADR 0206, Q12): oso-browser's
/// list, which a test in builds with the browser checks this against.
pub const EXTENSIONS: &[&str] = &["ublock-origin-lite", "1password"];

/// oso's dev-only probe (ADR 0206, B5b), which only a dev build's `extensions` takes; a
/// release build does not hold its name, which `just release-safety` checks.
#[cfg(feature = "dev")]
const PROBE: &str = "oso-probe";

/// Whether `name` is the dev-only probe's, in a dev build.
fn is_probe(name: &str) -> bool {
    #[cfg(feature = "dev")]
    return name == PROBE;
    #[cfg(not(feature = "dev"))]
    {
        let _ = name;
        false
    }
}

/// The extensions that load unless `extensions` says (the author's choice, 2026-12-01).
pub const DEFAULT_EXTENSIONS: &[&str] = &["ublock-origin-lite"];

/// The most `hidden_pages` may be.
pub const MOST_HIDDEN_PAGES: usize = 64;

/// The search engine unless `search` says: Brave Search (the author's choice, 2026-12-01).
pub const SEARCH: &str = "https://search.brave.com/search?q=%s";

/// The longest `search` taken, in bytes.
const MOST_SEARCH: usize = 2048;

/// The calendar unless `calendar` says: Google Calendar (the author's choice, ADR 0253).
pub const CALENDAR: &str = "https://calendar.google.com/";

/// The longest `calendar` taken, in bytes.
const MOST_CALENDAR: usize = 2048;

/// The most `brave_sites`, or `agent_sites`, taken; past them, the rest are skipped.
pub const MOST_BRAVE_SITES: usize = 256;

/// The longest host in `brave_sites`, in bytes, as DNS allows.
const MOST_HOST: usize = 253;

/// `[browser]`.
pub(super) fn browser(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Browser {
    let mut browser = Browser::default();
    let Some(entries) = table(value, "[browser]", found) else {
        return browser;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "update" => browser.update = update(value, found).or(browser.update),
            "hidden_pages" => {
                browser.hidden_pages = hidden_pages(value, found).or(browser.hidden_pages);
            }
            "search" => browser.search = search(value, found).or(browser.search),
            "extensions" => {
                browser.extensions = extensions(value, found).or(browser.extensions);
            }
            "brave_sites" => {
                browser.brave_sites = sites(value, found, "brave_sites").or(browser.brave_sites);
            }
            "agent_sites" => {
                browser.agent_sites = sites(value, found, "agent_sites").or(browser.agent_sites);
            }
            "agent_read_sites" => {
                browser.agent_read_sites = read_sites(value, found).or(browser.agent_read_sites);
            }
            "start" => browser.start = start(value, found).or(browser.start),
            "calendar" => browser.calendar = calendar(value, found).or(browser.calendar),
            "own_extensions" => {
                browser.own_extensions =
                    own::own_extensions(value, found).or(browser.own_extensions);
            }
            other => unknown(found, name.span().start, other, "[browser]"),
        }
    }
    browser
}

/// `hidden_pages`'s value: a whole number from 0 to [`MOST_HIDDEN_PAGES`].
fn hidden_pages(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<usize> {
    let refuse = |found: &mut Found, what: &dyn std::fmt::Display| {
        found.at(
            value.span().start,
            format_args!(
                "[browser] hidden_pages takes a whole number of pages from 0 to {MOST_HIDDEN_PAGES}, not {what}"
            ),
        );
        None
    };
    let DeValue::Integer(n) = value.get_ref() else {
        return refuse(found, &type_name(value.get_ref()));
    };
    match i64::from_str_radix(n.as_str(), n.radix())
        .ok()
        .and_then(|pages| usize::try_from(pages).ok())
    {
        Some(pages) if pages <= MOST_HIDDEN_PAGES => Some(pages),
        _ => refuse(found, &cut(n)),
    }
}

/// `search`'s value: an `https://` address of printable ASCII with `%s` once, where the words
/// go, at most [`MOST_SEARCH`] bytes.
fn search(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<String> {
    let taken = match value.get_ref() {
        DeValue::String(text) => {
            let text: &str = text.as_ref();
            let fits = text.len() <= MOST_SEARCH
                && text.starts_with("https://")
                && text.bytes().all(|b| b.is_ascii_graphic())
                && text.matches("%s").count() == 1;
            if fits {
                return Some(text.to_owned());
            }
            quoted(cut(text)).to_string()
        }
        other => type_name(other).to_owned(),
    };
    found.at(
        value.span().start,
        format_args!(
            "[browser] search takes an https:// address with %s once where the words go, not {taken}"
        ),
    );
    None
}

/// `calendar`'s value: an `https://` address of printable ASCII, at most [`MOST_CALENDAR`]
/// bytes.
fn calendar(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<String> {
    let taken = match value.get_ref() {
        DeValue::String(text) => {
            let text: &str = text.as_ref();
            let fits = text.len() <= MOST_CALENDAR
                && text.len() > "https://".len()
                && text.starts_with("https://")
                && text.bytes().all(|b| b.is_ascii_graphic());
            if fits {
                return Some(text.to_owned());
            }
            quoted(cut(text)).to_string()
        }
        other => type_name(other).to_owned(),
    };
    found.at(
        value.span().start,
        format_args!("[browser] calendar takes an https:// address, not {taken}"),
    );
    None
}

/// `extensions`' value: a list of names of [`EXTENSIONS`]. A name oso does not know is said and
/// skipped; one given twice counts once. A value that is no list is said, and loads none: the
/// person meant to change the default.
fn extensions(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Vec<String>> {
    let known = || {
        EXTENSIONS
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let DeValue::Array(names) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "[browser] extensions takes a list of {}, not {}",
                known(),
                type_name(value.get_ref())
            ),
        );
        return Some(Vec::new());
    };
    let mut kept: Vec<String> = Vec::new();
    for name in names {
        match name.get_ref() {
            DeValue::String(text) if EXTENSIONS.contains(&text.as_ref()) || is_probe(text) => {
                if !kept.iter().any(|k| k == text.as_ref()) {
                    kept.push(text.to_string());
                }
            }
            other => {
                let what = match other {
                    DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                    other => type_name(other).to_owned(),
                };
                found.at(
                    name.span().start,
                    format_args!(
                        "[browser] extensions takes {}, not {what}, which is skipped",
                        known()
                    ),
                );
            }
        }
    }
    Some(kept)
}

/// The value of `key`, `brave_sites` or `agent_sites`: a list of hosts, each letters, digits,
/// `-` and `.` in ASCII, with no empty label, at most [`MOST_HOST`] bytes, lowercased and kept
/// once. One that is not is said and skipped, as are those past [`MOST_BRAVE_SITES`]; a value
/// that is no list is said, and lists none.
fn sites(value: &Spanned<DeValue<'_>>, found: &mut Found, key: &str) -> Option<Vec<String>> {
    let DeValue::Array(hosts) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "[browser] {key} takes a list of hosts, as \"example.com\", not {}",
                type_name(value.get_ref())
            ),
        );
        return Some(Vec::new());
    };
    let mut kept: Vec<String> = Vec::new();
    for host in hosts {
        let taken = match host.get_ref() {
            DeValue::String(text) if is_host(text) => Ok(text.to_ascii_lowercase()),
            DeValue::String(text) => Err(quoted(cut(text.as_ref())).to_string()),
            other => Err(type_name(other).to_owned()),
        };
        match taken {
            Ok(_) if kept.len() == MOST_BRAVE_SITES => {
                found.at(
                    host.span().start,
                    format_args!(
                        "[browser] {key} takes at most {MOST_BRAVE_SITES} hosts; the rest are skipped"
                    ),
                );
                break;
            }
            Ok(host) if !kept.contains(&host) => kept.push(host),
            Ok(_) => {}
            Err(what) => found.at(
                host.span().start,
                format_args!(
                    "[browser] {key} takes hosts, as \"example.com\", not {what}, which is skipped"
                ),
            ),
        }
    }
    Some(kept)
}

/// Every site, in `agent_read_sites`: every `https:` one but the person's own machine's.
pub const EVERY_SITE: &str = "*";

/// `agent_read_sites`' value: a list of [`read_site_entry`]'s, each once, at most
/// [`MOST_BRAVE_SITES`]; [`EVERY_SITE`] only alone. One that is not is said and skipped; a
/// value that is no list is said, and lists none, so that a mistake never widens it.
fn read_sites(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Vec<String>> {
    let key = "[browser] agent_read_sites";
    let DeValue::Array(entries) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "{key} takes a list of hosts, as \"example.com\", or [\"*\"], not {}",
                type_name(value.get_ref())
            ),
        );
        return Some(Vec::new());
    };
    let mut kept: Vec<String> = Vec::new();
    let mut every = None;
    for entry in entries {
        let taken = match entry.get_ref() {
            DeValue::String(text) => {
                read_site_entry(text).ok_or_else(|| quoted(cut(text)).to_string())
            }
            other => Err(type_name(other).to_owned()),
        };
        match taken {
            Ok(entry) if entry == EVERY_SITE => every = Some(entry),
            Ok(_) if kept.len() == MOST_BRAVE_SITES => {
                found.at(
                    entry.span().start,
                    format_args!(
                        "{key} takes at most {MOST_BRAVE_SITES} hosts; the rest are skipped"
                    ),
                );
                break;
            }
            Ok(site) if !kept.contains(&site) => kept.push(site),
            Ok(_) => {}
            Err(what) => found.at(
                entry.span().start,
                format_args!(
                    "{key} takes hosts, as \"example.com\" or \"127.0.0.1:8765\", or \"*\", not {what}, which is skipped"
                ),
            ),
        }
    }
    match every {
        Some(every) if kept.is_empty() => Some(vec![every]),
        Some(_) => {
            found.at(
                value.span().start,
                format_args!("{key} takes \"*\" only alone; with hosts beside it, it is skipped"),
            );
            Some(kept)
        }
        None => Some(kept),
    }
}

/// `text` as `agent_read_sites` keeps it, if it takes it: [`EVERY_SITE`], or a host as
/// `brave_sites` takes one, lowercased, perhaps with a port of 1 to 65535 after a `:`, as an
/// address shows it, with no leading zero. The state directory's record of what the person
/// said `y` to keeps the same (ADR 0293).
pub fn read_site_entry(text: &str) -> Option<String> {
    if text == EVERY_SITE {
        return Some(text.to_owned());
    }
    let (host, port) = match text.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (text, None),
    };
    if !is_host(host) {
        return None;
    }
    let host = host.to_ascii_lowercase();
    match port {
        None => Some(host),
        Some(port)
            if !port.is_empty()
                && !port.starts_with('0')
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok() =>
        {
            Some(format!("{host}:{port}"))
        }
        Some(_) => None,
    }
}

/// Whether `text` is a host `brave_sites` and `agent_sites` take: dot-separated labels of ASCII letters, digits
/// and `-`, none empty, at most [`MOST_HOST`] bytes in all.
fn is_host(text: &str) -> bool {
    text.len() <= MOST_HOST
        && text.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// `update`'s value: true for `"daily"`, false for `"off"`.
fn update(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<bool> {
    match value.get_ref() {
        DeValue::String(text) if text == "daily" => Some(true),
        DeValue::String(text) if text == "off" => Some(false),
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[browser] update takes \"daily\" or \"off\", not {what}"),
            );
            None
        }
    }
}

/// `start`'s value: `"ahead"` or `"first-page"`.
fn start(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<BrowserStart> {
    match value.get_ref() {
        DeValue::String(text) if text == "ahead" => Some(BrowserStart::Ahead),
        DeValue::String(text) if text == "first-page" => Some(BrowserStart::FirstPage),
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[browser] start takes \"ahead\" or \"first-page\", not {what}"),
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Browser, BrowserStart};
    use crate::config::tests::{Fixture, messages};

    #[test]
    fn extensions_are_known_names_each_once() {
        assert_eq!(parsed("").0.extensions, None);
        let (browser, said) = parsed(
            "[browser]\nextensions = [\"ublock-origin-lite\", \"adblock\", 3, \"ublock-origin-lite\"]\n",
        );
        assert_eq!(
            browser.extensions,
            Some(vec!["ublock-origin-lite".to_owned()])
        );
        assert!(
            said.contains(
                "[browser] extensions takes \"ublock-origin-lite\", \"1password\", not \"adblock\", which is skipped"
            ),
            "{said}"
        );
        assert!(said.contains("not a number, which is skipped"), "{said}");
        assert_eq!(
            parsed("[browser]\nextensions = []\n").0.extensions,
            Some(vec![])
        );
        let (browser, said) = parsed("[browser]\nextensions = false\n");
        assert_eq!(browser.extensions, Some(vec![]));
        assert!(
            said.contains("[browser] extensions takes a list of"),
            "{said}"
        );
    }

    /// The names here are oso-browser's, which only a build with the browser has.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn the_names_are_oso_browsers() {
        let theirs: Vec<&str> = (oso_browser::extensions::EXTENSIONS.iter())
            .map(|extension| extension.name)
            .collect();
        assert_eq!(theirs, super::EXTENSIONS);
        for name in super::DEFAULT_EXTENSIONS {
            assert!(super::EXTENSIONS.contains(name));
        }
    }

    #[test]
    fn brave_sites_are_hosts_lowercased_each_once() {
        assert_eq!(parsed("").0.brave_sites, None);
        let (browser, said) = parsed(
            "[browser]\nbrave_sites = [\"Example.COM\", \"mail.example.com\", \"example.com\", \"localhost\", \"127.0.0.1\", \"https://x.test/\", \"a..b\", \".x\", \"\", \"例え.jp\", 3]\n",
        );
        assert_eq!(
            browser.brave_sites,
            Some(
                ["example.com", "mail.example.com", "localhost", "127.0.0.1"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
        for skipped in [
            "not \"https://x.test/\", which is skipped",
            "not \"a..b\", which is skipped",
            "not \".x\", which is skipped",
            "not \"\", which is skipped",
            "not a number, which is skipped",
        ] {
            assert!(said.contains(skipped), "{skipped} in:\n{said}");
        }
        let (browser, said) = parsed("[browser]\nbrave_sites = \"example.com\"\n");
        assert_eq!(browser.brave_sites, Some(vec![]));
        assert!(
            said.contains("[browser] brave_sites takes a list of hosts"),
            "{said}"
        );
        let many: Vec<String> = (0..=super::MOST_BRAVE_SITES)
            .map(|n| format!("\"h{n}.test\""))
            .collect();
        let (browser, said) = parsed(&format!("[browser]\nbrave_sites = [{}]\n", many.join(", ")));
        assert_eq!(browser.brave_sites.map(|sites| sites.len()), Some(256));
        assert!(said.contains("at most 256 hosts"), "{said}");
        let long = format!("{}.test", "a".repeat(super::MOST_HOST - 5));
        assert!(super::is_host(&long));
        assert!(!super::is_host(&format!("a{long}")));
    }

    #[test]
    fn agent_sites_are_hosts_as_brave_sites_are_and_none_unless_listed() {
        assert_eq!(parsed("").0.agent_sites, None);
        let (browser, said) = parsed(
            "[browser]\nagent_sites = [\"Docs.RS\", \"127.0.0.1\", \"docs.rs\", \"https://x.test/\"]\n",
        );
        assert_eq!(
            browser.agent_sites,
            Some(vec!["docs.rs".to_owned(), "127.0.0.1".to_owned()])
        );
        assert!(
            said.contains(
                "[browser] agent_sites takes hosts, as \"example.com\", not \"https://x.test/\""
            ),
            "{said}"
        );
        assert_eq!(browser.brave_sites, None);
        let (browser, said) = parsed("[browser]\nagent_sites = true\n");
        assert_eq!(browser.agent_sites, Some(vec![]));
        assert!(
            said.contains("[browser] agent_sites takes a list of hosts"),
            "{said}"
        );
    }

    #[test]
    fn agent_read_sites_take_hosts_ports_or_every_site_alone() {
        assert_eq!(parsed("").0.agent_read_sites, None);
        let (browser, said) = parsed(
            "[browser]\nagent_read_sites = [\"GitHub.com\", \"127.0.0.1:8765\", \"github.com\", \"https://x.test/\", \"a:0\", \"a:080\", \"a:65536\", \"a:\"]\n",
        );
        assert_eq!(
            browser.agent_read_sites,
            Some(vec!["github.com".to_owned(), "127.0.0.1:8765".to_owned()])
        );
        for skipped in ["https://x.test/", "a:0", "a:080", "a:65536", "a:"] {
            assert!(
                said.contains(&format!("not \"{skipped}\"")),
                "{skipped}: {said}"
            );
        }
        let (browser, said) = parsed("[browser]\nagent_read_sites = [\"*\"]\n");
        assert_eq!(browser.agent_read_sites, Some(vec!["*".to_owned()]));
        assert_eq!(said, "");
        // Beside hosts, every site is skipped: a mistake never widens it.
        let (browser, said) = parsed("[browser]\nagent_read_sites = [\"*\", \"docs.rs\"]\n");
        assert_eq!(browser.agent_read_sites, Some(vec!["docs.rs".to_owned()]));
        assert!(said.contains("takes \"*\" only alone"), "{said}");
        let (browser, said) = parsed("[browser]\nagent_read_sites = \"*\"\n");
        assert_eq!(browser.agent_read_sites, Some(vec![]));
        assert!(said.contains("agent_read_sites takes a list"), "{said}");
        assert_eq!(
            super::read_site_entry("Docs.RS:443").as_deref(),
            Some("docs.rs:443")
        );
        assert_eq!(super::read_site_entry("*.docs.rs"), None);
        assert_eq!(super::read_site_entry("[::1]"), None);
    }

    fn parsed(text: &str) -> (Browser, String) {
        let loaded = Fixture::new().parse(text);
        let said = messages(&loaded).join("\n");
        (loaded.settings.browser, said)
    }

    #[test]
    fn update_is_daily_or_off_and_anything_else_is_a_problem() {
        assert_eq!(parsed(""), (Browser::default(), String::new()));
        assert_eq!(
            parsed("[browser]\nupdate = \"off\"\n"),
            (
                Browser {
                    update: Some(false),
                    ..Browser::default()
                },
                String::new()
            )
        );
        assert_eq!(
            parsed("[browser]\nupdate = \"daily\"\n").0.update,
            Some(true)
        );
        let (browser, said) = parsed("[browser]\nupdate = \"weekly\"\nother = 1\n");
        assert_eq!(browser.update, None);
        for part in [
            "[browser] update takes \"daily\" or \"off\", not \"weekly\"",
            "unknown name \"other\" in [browser]",
        ] {
            assert!(said.contains(part), "{part:?} in:\n{said}");
        }
        let (browser, said) = parsed("[browser]\nupdate = 1\n");
        assert_eq!(browser.update, None);
        assert!(said.contains("not a number"), "{said}");
    }

    #[test]
    fn start_is_ahead_or_first_page_and_anything_else_is_a_problem() {
        assert_eq!(parsed("").0.start, None);
        assert_eq!(
            parsed("[browser]\nstart = \"ahead\"\n"),
            (
                Browser {
                    start: Some(BrowserStart::Ahead),
                    ..Browser::default()
                },
                String::new()
            )
        );
        assert_eq!(
            parsed("[browser]\nstart = \"first-page\"\n").0.start,
            Some(BrowserStart::FirstPage)
        );
        let (browser, said) = parsed("[browser]\nstart = \"early\"\n");
        assert_eq!(browser.start, None);
        assert!(
            said.contains("[browser] start takes \"ahead\" or \"first-page\", not \"early\""),
            "{said}"
        );
        let (browser, said) = parsed("[browser]\nstart = true\n");
        assert_eq!(browser.start, None);
        assert!(said.contains("not true or false"), "{said}");
    }

    #[test]
    fn calendar_is_an_https_address_of_printable_ascii_up_to_2048_bytes() {
        let long = format!("https://example.com/{}", "a".repeat(2048 - 20));
        for given in [
            "https://calendar.example.com/",
            "https://127.0.0.1:8123/c.html",
            &long,
        ] {
            let (browser, said) = parsed(&format!("[browser]\ncalendar = \"{given}\"\n"));
            assert_eq!(browser.calendar.as_deref(), Some(given), "{said}");
        }
        let too_long = format!("{long}a");
        for bad in [
            "\"http://calendar.example.com/\"".to_owned(),
            "\"https://\"".to_owned(),
            "\"https://a b/\"".to_owned(),
            "\"https://例え.jp/\"".to_owned(),
            format!("\"{too_long}\""),
            "3".to_owned(),
        ] {
            let (browser, said) = parsed(&format!("[browser]\ncalendar = {bad}\n"));
            assert_eq!(browser.calendar, None, "{bad}");
            assert!(
                said.contains("[browser] calendar takes an https:// address, not"),
                "{bad}: {said}"
            );
        }
    }

    #[test]
    fn hidden_pages_is_a_number_from_0_to_64() {
        assert_eq!(
            parsed("[browser]\nhidden_pages = 0\n").0.hidden_pages,
            Some(0)
        );
        assert_eq!(
            parsed("[browser]\nhidden_pages = 64\n").0.hidden_pages,
            Some(64)
        );
        for bad in ["65", "-1", "\"8\"", "2.5"] {
            let (browser, said) = parsed(&format!("[browser]\nhidden_pages = {bad}\n"));
            assert_eq!(browser.hidden_pages, None, "{bad}");
            assert!(
                said.contains("[browser] hidden_pages takes a whole number of pages from 0 to 64"),
                "{bad}: {said}"
            );
        }
    }

    #[test]
    fn search_is_an_https_address_with_one_place_for_the_words() {
        let given = "https://duckduckgo.com/?q=%s";
        assert_eq!(
            parsed(&format!("[browser]\nsearch = \"{given}\"\n"))
                .0
                .search,
            Some(given.to_owned())
        );
        for bad in [
            "\"http://example.com/?q=%s\"",
            "\"https://example.com/?q=\"",
            "\"https://example.com/?q=%s&r=%s\"",
            "\"https://example.com/ ?q=%s\"",
            "\"https://例え.jp/?q=%s\"",
            "1",
        ] {
            let (browser, said) = parsed(&format!("[browser]\nsearch = {bad}\n"));
            assert_eq!(browser.search, None, "{bad}");
            assert!(
                said.contains("[browser] search takes an https:// address with %s once"),
                "{bad}: {said}"
            );
        }
    }
}
