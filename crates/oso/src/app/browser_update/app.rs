//! A dist looking for a newer dist (ADR 0212, step 2), on the updater's thread, after the CEF
//! check: `oso_browser::update::check_app` reads the token from the keychain, the index from
//! the private repository, and fetches and verifies a newer dist, which then waits; `install`
//! asks about it (step 3). Any other install never looks.
//!
//! Must not depend on: the app or the editor; the parent module sends what is found and says it.

use std::path::Path;
use std::time::SystemTime;

use oso_browser::update::{self, AppBuild, AppError, AppReport, Progress};

use super::Say;

/// What a check of the private repository found.
#[derive(Debug)]
pub(super) struct AppChecked {
    /// Whether a command asked for it.
    pub(super) asked: bool,
    pub(super) result: Result<AppReport, AppError>,
}

/// How a check failed that is worth trying again by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    /// Before a dist was chosen: the index was not read, or another oso held the lock.
    Index,
    /// The newer dist could not be downloaded, or was refused once it was.
    Download,
}

impl AppChecked {
    /// How it failed, if trying again by itself may help. Not where only the person can: an oso
    /// that is not a dist that updates itself, or a keychain without the token or that does not
    /// give it, which may also ask them each time it is read.
    pub(super) fn failure(&self) -> Option<Failure> {
        match &self.result {
            Ok(report) => report.failed.is_some().then_some(Failure::Download),
            Err(AppError::Busy | AppError::State(_) | AppError::Index(_)) => Some(Failure::Index),
            Err(AppError::NotADist | AppError::NoToken | AppError::Keychain(_)) => None,
        }
    }

    /// The verified dist that waits, for the question to offer.
    pub(super) fn waiting(&self) -> Option<&AppBuild> {
        self.result.as_ref().ok()?.waiting.as_ref()
    }
}

/// Checks for a newer dist, with `browser/` under the state directory: `None` when this oso is
/// not a dist, which never looks. `tell` hears how far a newer dist is, first that none is here.
pub(super) fn check(
    browser: &Path,
    asked: bool,
    now: SystemTime,
    tell: &dyn Fn(Progress),
) -> Option<AppChecked> {
    let app = update::own_bundle().filter(|app| update::is_distribution(app))?;
    let result = update::check_app(browser, &app, now, tell);
    Some(AppChecked { asked, result })
}

/// What the UI says of `checked`: each line, and how.
pub(super) fn said(checked: &AppChecked) -> Vec<(Say, String)> {
    let report = match &checked.result {
        Ok(report) => report,
        // A dist without a build number or a team looks for nothing; say so only when asked.
        Err(AppError::NotADist) if !checked.asked => return Vec::new(),
        Err(AppError::NoToken) => {
            return vec![(
                Say::failed(checked.asked),
                format!(
                    "oso: no token for the private repository of dists is in the keychain (service {}); docs/user/daily-use.md, \"A dist that updates itself\", says how to add it",
                    update::TOKEN_SERVICE
                ),
            )];
        }
        Err(e) => {
            return vec![(
                Say::failed(checked.asked),
                format!("oso: looking for a newer dist failed: {e}"),
            )];
        }
    };
    let mut said = Vec::new();
    if let Some(days) = report.token_days {
        said.push((
            Say::Message,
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
        said.push((Say::Error, format!("oso: a newer dist was refused: {why}")));
    }
    if let Some(build) = &report.waiting {
        let text = format!(
            "dist-{} (oso {}, CEF {}, SHA-256 {})",
            build.number, build.version, build.cef, build.sha256
        );
        if report.fetched {
            said.push((
                Say::Message,
                format!(
                    "oso: {text} was downloaded and verified; oso asks whether to install it, and dist-update-install asks now"
                ),
            ));
        } else if checked.asked {
            said.push((Say::Message, format!("oso: {text} waits to be installed")));
        }
    }
    if checked.asked && said.is_empty() {
        said.push((
            Say::Message,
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

/// What the UI says of a check tried again by itself: a dist it verified, and, in `*Messages*`
/// only, one it refused, which happens at most once or twice a day. Not that the index failed
/// again, nor that the token ends soon, as the look before it said both.
pub(super) fn said_again(checked: &AppChecked) -> Vec<(Say, String)> {
    let Ok(report) = &checked.result else {
        return Vec::new();
    };
    let quiet = AppChecked {
        asked: false,
        result: Ok(AppReport {
            token_days: None,
            ..report.clone()
        }),
    };
    let lines = said(&quiet).into_iter();
    lines
        .map(|(_, text)| (Say::found(report.fetched), text))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io;

    use oso_browser::update::{AppBuild, AppError, AppReport};

    use super::{AppChecked, Failure, Say, said, said_again};

    #[test]
    fn only_a_failure_that_may_pass_by_itself_is_tried_again() {
        let failure = |result| checked(false, result).failure();
        let refused = AppReport {
            failed: Some("dist-8: the zip's SHA-256 is not the index's".to_owned()),
            ..AppReport::default()
        };
        assert_eq!(failure(Ok(AppReport::default())), None);
        assert_eq!(failure(Ok(refused)), Some(Failure::Download));
        for passes in [
            AppError::Busy,
            AppError::State(io::Error::other("full")),
            AppError::Index("no answer".to_owned()),
        ] {
            assert_eq!(failure(Err(passes)), Some(Failure::Index));
        }
        for stays in [
            AppError::NotADist,
            AppError::NoToken,
            AppError::Keychain("refused".to_owned()),
        ] {
            assert_eq!(failure(Err(stays)), None);
        }
    }

    #[test]
    fn a_check_tried_again_says_a_verified_dist_aloud_and_a_refused_one_quietly() {
        let again = |report| said_again(&checked(false, Ok(report)));
        let failed = AppReport {
            own: 5,
            token_days: Some(3),
            failed: Some("dist-8: it is not notarized".to_owned()),
            ..AppReport::default()
        };
        assert_eq!(
            again(failed),
            [(
                Say::Note,
                "oso: a newer dist was refused: dist-8: it is not notarized".to_owned()
            )]
        );
        let error = checked(false, Err(AppError::Index("no answer".to_owned())));
        assert!(said_again(&error).is_empty());
        let fetched = AppReport {
            own: 5,
            token_days: Some(3),
            waiting: Some(build(8)),
            fetched: true,
            ..AppReport::default()
        };
        let lines = again(fetched);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].0 == Say::Message && lines[0].1.contains("dist-8"));
    }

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
        assert_eq!(said[0].0, Say::Message);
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
            [(
                Say::Message,
                "oso: this oso, dist-8, is the newest".to_owned()
            )]
        );
        assert!(said(&checked(false, Err(AppError::NotADist))).is_empty());
        let no_token = said(&checked(false, Err(AppError::NoToken)));
        assert_eq!(no_token.len(), 1);
        assert_eq!(
            no_token[0].0,
            Say::Note,
            "only in *Messages* when not asked"
        );
        // Nor is an index a daily look could not read said aloud: one asked for is an error.
        let unread = |asked| {
            said(&checked(
                asked,
                Err(AppError::Index("no answer".to_owned())),
            ))
        };
        assert_eq!(unread(false)[0].0, Say::Note);
        assert_eq!(unread(true)[0].0, Say::Error);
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
                    Say::Message,
                    "oso: the token for the private repository of dists expires in 3 days; make a new one (docs/user/daily-use.md)".to_owned()
                ),
                (
                    Say::Error,
                    "oso: a newer dist was refused: dist-8: it is not notarized".to_owned()
                ),
            ]
        );
    }
}
