//! `[browser]`: whether oso looks for a new CEF build about once a day (ADR 0206, "Updates and
//! signing"), how many hidden pages stay open (ADR 0206, "Pages", B2b), and the search engine
//! words typed for an address go to (B4a). Read in every
//! build, so that one file serves builds with and without the `browser` feature; only a build
//! with it acts on it.
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

/// `[browser]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browser {
    /// `update`: `Some(true)` for `"daily"`, the default, which looks for a new CEF build about
    /// once a day; `Some(false)` for `"off"`, which never looks on its own, while
    /// `browser-update-check` still does when asked.
    pub update: Option<bool>,
    /// `hidden_pages`: how many pages shown in no window stay open, from 0 to
    /// [`MOST_HIDDEN_PAGES`]; past it, the one hidden longest closes, to load again when shown.
    pub hidden_pages: Option<usize>,
    /// `search`: the search engine's address, `https://` with `%s` once where the words go.
    pub search: Option<String>,
}

/// The most `hidden_pages` may be.
pub const MOST_HIDDEN_PAGES: usize = 64;

/// The search engine unless `search` says: Brave Search (the author's choice, 2026-12-01).
pub const SEARCH: &str = "https://search.brave.com/search?q=%s";

/// The longest `search` taken, in bytes.
const MOST_SEARCH: usize = 2048;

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

#[cfg(test)]
mod tests {
    use super::Browser;
    use crate::config::tests::{Fixture, messages};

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
