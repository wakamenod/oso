//! A dist looking for a newer dist (ADR 0212, step 2), on the updater's thread, after the CEF
//! check: `oso_browser::update::check_app` reads the token from the keychain, the index from
//! the private repository, and fetches and verifies a newer dist, which then waits; `install`
//! asks about it (step 3). Any other install never looks.
//!
//! Must not depend on: other editor state than the messages; the thread only checks and sends.

use std::path::Path;
use std::time::SystemTime;

use oso_browser::update::{self, AppError, AppReport};

use crate::app::App;

/// What a check of the private repository found, sent to the UI thread.
#[derive(Debug)]
pub struct AppChecked {
    /// Whether a command asked for it.
    asked: bool,
    result: Result<AppReport, AppError>,
}

/// Checks for a newer dist, with `browser/` under the state directory: `None` when this oso is
/// not a dist, which never looks.
pub(super) fn check(browser: &Path, asked: bool, now: SystemTime) -> Option<AppChecked> {
    let app = update::own_bundle().filter(|app| update::is_distribution(app))?;
    let result = update::check_app(browser, &app, now);
    Some(AppChecked { asked, result })
}

/// What the UI says of `checked`: each line, and whether it goes to the echo area as well as
/// `*Messages*`.
fn said(checked: &AppChecked) -> Vec<(bool, String)> {
    let report = match &checked.result {
        Ok(report) => report,
        // A dist without a build number or a team looks for nothing; say so only when asked.
        Err(AppError::NotADist) if !checked.asked => return Vec::new(),
        Err(AppError::NoToken) => {
            return vec![(
                checked.asked,
                format!(
                    "oso: no token for the private repository of dists is in the keychain (service {}); docs/user/daily-use.md, \"A dist that updates itself\", says how to add it",
                    update::TOKEN_SERVICE
                ),
            )];
        }
        Err(e) => {
            return vec![(
                checked.asked,
                format!("oso: looking for a newer dist failed: {e}"),
            )];
        }
    };
    let mut said = Vec::new();
    if let Some(days) = report.token_days {
        said.push((
            true,
            if days <= 0 {
                "oso: the token for the private repository of dists has expired; make a new one (docs/user/daily-use.md)".to_owned()
            } else {
                format!(
                    "oso: the token for the private repository of dists expires in {days} days; make a new one (docs/user/daily-use.md)"
                )
            },
        ));
    }
    if let Some(why) = &report.failed {
        said.push((true, format!("oso: a newer dist was refused: {why}")));
    }
    if let Some(build) = &report.waiting {
        let text = format!(
            "dist-{} (oso {}, CEF {}, SHA-256 {})",
            build.number, build.version, build.cef, build.sha256
        );
        if report.fetched {
            said.push((
                true,
                format!(
                    "oso: {text} was downloaded and verified; oso asks whether to install it, and dist-update-install asks now"
                ),
            ));
        } else if checked.asked {
            said.push((true, format!("oso: {text} waits to be installed")));
        }
    }
    if checked.asked && said.is_empty() {
        said.push((
            true,
            match &report.newest {
                Some(newest) if newest.number > report.own => format!(
                    "oso: dist-{} is newer than this oso, dist-{}, but was not fetched",
                    newest.number, report.own
                ),
                _ => format!("oso: this oso, dist-{}, is the newest", report.own),
            },
        ));
    }
    said
}

impl App {
    /// The updater's thread looked for a newer dist.
    pub(in crate::app) fn browser_app_checked(&mut self, checked: &AppChecked) {
        if let Ok(AppReport {
            waiting: Some(build),
            ..
        }) = &checked.result
        {
            self.browser.install.offer_app(build.clone());
        }
        for (loud, text) in said(checked) {
            if loud {
                self.editor.message(text);
            } else {
                self.editor.note(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_browser::update::{AppBuild, AppError, AppReport};

    use super::{AppChecked, said};

    fn build(number: u32) -> AppBuild {
        AppBuild {
            number,
            version: "0.1.0".to_owned(),
            cef: "146.0.6+gabcdef0+chromium-146.0.7680.65".to_owned(),
            sha256: "a".repeat(64),
        }
    }

    fn checked(asked: bool, result: Result<AppReport, AppError>) -> AppChecked {
        AppChecked { asked, result }
    }

    #[test]
    fn a_dist_fetched_is_said_with_what_it_is_and_that_it_waits() {
        let report = AppReport {
            own: 5,
            newest: Some(build(8)),
            waiting: Some(build(8)),
            fetched: true,
            ..AppReport::default()
        };
        let said = said(&checked(false, Ok(report)));
        assert_eq!(said.len(), 1);
        assert!(said[0].0);
        assert!(said[0].1.starts_with(
            "oso: dist-8 (oso 0.1.0, CEF 146.0.6+gabcdef0+chromium-146.0.7680.65, SHA-256 aaaa"
        ));
        assert!(
            said[0]
                .1
                .ends_with("oso asks whether to install it, and dist-update-install asks now")
        );
    }

    #[test]
    fn a_daily_look_says_nothing_new_and_no_dist_quietly() {
        let report = AppReport {
            own: 8,
            newest: Some(build(8)),
            ..AppReport::default()
        };
        assert!(said(&checked(false, Ok(report.clone()))).is_empty());
        assert_eq!(
            said(&checked(true, Ok(report))),
            [(true, "oso: this oso, dist-8, is the newest".to_owned())]
        );
        assert!(said(&checked(false, Err(AppError::NotADist))).is_empty());
        let no_token = said(&checked(false, Err(AppError::NoToken)));
        assert_eq!(no_token.len(), 1);
        assert!(!no_token[0].0, "only in *Messages* when not asked");
    }

    #[test]
    fn a_token_near_its_end_and_a_refusal_are_said_aloud() {
        let report = AppReport {
            own: 5,
            token_days: Some(3),
            failed: Some("dist-8: it is not notarized".to_owned()),
            ..AppReport::default()
        };
        let said = said(&checked(false, Ok(report)));
        assert_eq!(
            said,
            [
                (
                    true,
                    "oso: the token for the private repository of dists expires in 3 days; make a new one (docs/user/daily-use.md)".to_owned()
                ),
                (
                    true,
                    "oso: a newer dist was refused: dist-8: it is not notarized".to_owned()
                ),
            ]
        );
    }
}
