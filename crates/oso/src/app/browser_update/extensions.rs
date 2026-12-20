//! The extensions' half of the updater's look (ADR 0206, B5): after each look for a CEF build,
//! the thread asks the Chrome Web Store for new versions of the extensions `[browser]
//! extensions` names, for the Chromium of the CEF build `oso.app` holds, and the UI says what
//! came of it. A version fetched loads from the browser's next start.
//!
//! Must not depend on: the app or the editor; the parent module sends what is found and says it.

use std::path::Path;
use std::time::SystemTime;

use oso_browser::extensions;

/// What a look at the extensions found.
#[derive(Debug)]
pub(super) struct ExtensionsChecked {
    /// Whether `browser-update-check` asked for it.
    pub(super) asked: bool,
    pub(super) result: Result<extensions::Report, String>,
}

/// Looks for new versions of the extensions `names` lists, in `browser`.
pub(super) fn check(
    browser: &Path,
    names: &[String],
    asked: bool,
    now: SystemTime,
) -> ExtensionsChecked {
    let result = extensions::check(browser, names, now);
    ExtensionsChecked { asked, result }
}

/// What the UI says of `checked`: each line, and whether it goes to the echo area as well as
/// `*Messages*`.
pub(super) fn said(checked: &ExtensionsChecked) -> Vec<(bool, String)> {
    let found = match &checked.result {
        Ok(found) => found,
        Err(why) => {
            return vec![(
                checked.asked,
                format!("Browser: looking for new versions of the extensions failed: {why}"),
            )];
        }
    };
    let mut said = Vec::new();
    for title in &found.withdrawn {
        said.push((
            true,
            format!(
                "Browser: the Chrome Web Store no longer has {title}, so it is not loaded from the browser's next start"
            ),
        ));
    }
    for why in &found.failed {
        said.push((
            checked.asked,
            format!("Browser: an extension's update failed: {why}"),
        ));
    }
    for fetched in &found.fetched {
        said.push((
            true,
            format!(
                "Browser: {} {} was fetched and verified; it loads from the browser's next start",
                fetched.title, fetched.version
            ),
        ));
        match &fetched.added_permissions {
            Some(added) if !added.is_empty() => said.push((
                true,
                format!(
                    "Browser: {} {} asks for more than the version before: {}",
                    fetched.title,
                    fetched.version,
                    added.join(", ")
                ),
            )),
            Some(_) => {}
            None => said.push((
                true,
                format!(
                    "Browser: {} {} could not be compared with the version before, so what more it asks for is not known",
                    fetched.title, fetched.version
                ),
            )),
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use oso_browser::extensions::{Fetched, Report};

    use super::{ExtensionsChecked, said};

    #[test]
    fn a_version_fetched_is_said_with_what_it_adds_and_failures_loudly_only_when_asked() {
        let found = Report {
            fetched: vec![Fetched {
                title: "uBlock Origin Lite",
                version: "2026.1124.1811".into(),
                added_permissions: Some(vec!["tabs".into(), "<all_urls>".into()]),
            }],
            failed: vec!["1Password: the host could not be reached (curl 6)".into()],
            withdrawn: vec![],
        };
        let checked = ExtensionsChecked {
            asked: false,
            result: Ok(found),
        };
        assert_eq!(
            said(&checked),
            [
                (false, "Browser: an extension's update failed: 1Password: the host could not be reached (curl 6)".to_owned()),
                (true, "Browser: uBlock Origin Lite 2026.1124.1811 was fetched and verified; it loads from the browser's next start".to_owned()),
                (true, "Browser: uBlock Origin Lite 2026.1124.1811 asks for more than the version before: tabs, <all_urls>".to_owned()),
            ]
        );
        let failed = |asked| ExtensionsChecked {
            asked,
            result: Err("no".into()),
        };
        assert!(!said(&failed(false))[0].0);
        assert!(said(&failed(true))[0].0);
        let nothing = ExtensionsChecked {
            asked: true,
            result: Ok(Report::default()),
        };
        assert!(said(&nothing).is_empty());
    }
}
