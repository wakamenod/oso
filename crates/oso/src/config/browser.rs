//! `[browser]`: whether oso looks for a new CEF build about once a day (ADR 0206, "Updates and
//! signing"). Read in every build, so that one file serves builds with and without the
//! `browser` feature; only a build with it acts on it.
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
}

/// `[browser]`.
pub(super) fn browser(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Browser {
    let mut browser = Browser::default();
    let Some(entries) = table(value, "[browser]", found) else {
        return browser;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "update" => browser.update = update(value, found).or(browser.update),
            other => unknown(found, name.span().start, other, "[browser]"),
        }
    }
    browser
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
        assert_eq!(parsed(""), (Browser { update: None }, String::new()));
        assert_eq!(
            parsed("[browser]\nupdate = \"off\"\n"),
            (
                Browser {
                    update: Some(false)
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
}
