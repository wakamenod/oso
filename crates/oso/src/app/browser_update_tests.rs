//! The tests of when the updater checks and what the UI says of a check.
//!
//! Must not depend on: the network or the state directory; these run on values alone.

use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use oso_browser::extensions;
use oso_browser::update::{AppReport, Report};

use super::app::{AppChecked, Failure};
use super::extensions::ExtensionsChecked;
use super::{Ask, Checked, DAILY, DistRetry, Looked, RETRY, Say, due, said, until_ended};

fn at(hours: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + hours * 3600)
}

#[test]
fn a_check_is_due_daily_and_retried_after_a_failure_only_later() {
    assert_eq!(DAILY, Duration::from_secs(24 * 3600));
    assert_eq!(RETRY, Duration::from_secs(3 * 3600));
    // Never checked: due.
    assert!(due(None, None, at(0)));
    assert!(!due(Some(at(0)), None, at(23)));
    assert!(due(Some(at(0)), None, at(24)));
    // A failure waits 3 hours, whatever the last good check.
    assert!(!due(None, Some(at(10)), at(12)));
    assert!(due(None, Some(at(10)), at(13)));
    assert!(!due(Some(at(0)), Some(at(25)), at(26)));
    // A stamp ahead of the clock does not stop checks.
    assert!(due(Some(at(30)), None, at(1)));
}

#[test]
fn a_dist_s_check_that_failed_is_tried_again_after_three_hours() {
    let mut dist = DistRetry::default();
    assert!(!dist.due(at(0)), "nothing failed");
    dist.looked(true, Some(Failure::Index), at(0));
    assert!(!dist.due(at(2)));
    assert!(dist.due(at(3)));
    // The index costs little: again and again, until it is read.
    for look in 1..8 {
        dist.looked(false, Some(Failure::Index), at(look * 3));
        assert!(!dist.due(at(look * 3 + 2)));
        assert!(dist.due(at(look * 3 + 3)));
    }
    dist.looked(false, None, at(24));
    assert!(!dist.due(at(100)));
    // The clock went back: due, as a daily look is.
    dist.looked(true, Some(Failure::Index), at(30));
    assert!(dist.due(at(1)));
}

#[test]
fn a_dist_is_downloaded_at_most_twice_from_one_whole_look_to_the_next() {
    let mut dist = DistRetry::default();
    dist.looked(true, Some(Failure::Download), at(0));
    assert!(dist.due(at(3)));
    // A failure of the index between them starts no new count.
    dist.looked(false, Some(Failure::Index), at(3));
    assert!(dist.due(at(6)));
    dist.looked(false, Some(Failure::Download), at(6));
    assert!(!dist.due(at(23)));
    // The next daily look counts anew.
    dist.looked(true, Some(Failure::Download), at(24));
    assert!(dist.due(at(27)));
}

fn checked(asked: bool, report: Report) -> Checked {
    Checked {
        asked,
        result: Ok(report),
    }
}

#[test]
fn nothing_new_is_said_only_when_asked() {
    let kept = Report {
        kept: Some("158.0.6+g23f1736+chromium-158.0.8127.89".to_owned()),
        ..Report::default()
    };
    assert_eq!(said(&checked(false, kept.clone())), []);
    assert_eq!(
        said(&checked(true, kept)),
        [(
            Say::Message,
            "Browser: CEF 158.0.6+g23f1736+chromium-158.0.8127.89 is the newest build for this oso"
                .to_owned()
        )]
    );
    assert_eq!(
        said(&checked(true, Report::default())),
        [(
            Say::Message,
            "Browser: no CEF build serves this oso yet".to_owned()
        )]
    );
}

#[test]
fn a_self_built_cef_is_named_only_when_asked() {
    let sha = "0123456789abcdef".repeat(4);
    let report = Report {
        kept: Some("160.0.3+g958fac9+chromium-160.0.8195.7".to_owned()),
        self_built: Some(sha.clone()),
        whole_app: true,
        ..Report::default()
    };
    assert_eq!(said(&checked(false, report.clone())), []);
    assert_eq!(
        said(&checked(true, report)),
        [
            (
                Say::Message,
                "Browser: CEF 160.0.3+g958fac9+chromium-160.0.8195.7 is the newest build for this oso"
                    .to_owned()
            ),
            (
                Say::Note,
                format!(
                    "Browser: this oso's CEF was built by oso's maintainers, not taken from Spotify's CDN (ADR 0266); its tarball's SHA-256 is {sha}"
                )
            ),
        ]
    );
}

#[test]
fn a_failure_goes_to_the_echo_area_only_when_asked() {
    let failed = |asked| Checked {
        asked,
        result: Err("fetching failed: it took too long".to_owned()),
    };
    let text = "Browser: looking for a CEF update failed: fetching failed: it took too long";
    assert_eq!(said(&failed(false)), [(Say::Note, text.to_owned())]);
    assert_eq!(said(&failed(true)), [(Say::Error, text.to_owned())]);
}

#[test]
fn a_build_fetched_a_failure_and_a_build_left_behind_are_said() {
    let report = Report {
        fetched: Some("158.0.9".to_owned()),
        kept: Some("158.0.6".to_owned()),
        behind: Some(("158.0.10".to_owned(), 6)),
        beyond: Some("160.0.1".to_owned()),
        failed: Some("the build was refused".to_owned()),
        broken_lines: 2,
        whole_app: false,
        self_built: None,
        self_not_fetched: None,
        self_expired: None,
        token_days: None,
    };
    let lines = said(&checked(false, report.clone()));
    let louds: Vec<bool> = lines.iter().map(|(say, _)| *say != Say::Note).collect();
    assert_eq!(louds, [false, true, true, false, false]);
    let all: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(
        all,
        [
            "Browser: 2 lines of the CEF builds list were not understood and were skipped",
            "Browser: a CEF update failed: the build was refused",
            "Browser: CEF 158.0.9 was downloaded and verified; it waits to be installed",
            "Browser: CEF 158.0.10 is newer than 158.0.6",
            "Browser: the newest CEF, 160.0.1, no longer serves the API version this oso was built for (15800); update oso to keep getting CEF's fixes",
        ]
    );
    // From the seventh day, louder.
    let later = Report {
        behind: Some(("158.0.10".to_owned(), 7)),
        ..report
    };
    let lines = said(&checked(false, later));
    assert_eq!(
        lines[3],
        (
            Say::Message,
            "Browser: CEF 158.0.6 has been behind for 7 days, and gets no more of Chromium's fixes; CEF 158.0.10 has them"
                .to_owned()
        )
    );
}

#[test]
fn a_distribution_says_a_newer_oso_build_brings_a_newer_cef() {
    let report = Report {
        kept: Some("158.0.6".to_owned()),
        behind: Some(("158.0.10".to_owned(), 6)),
        whole_app: true,
        ..Report::default()
    };
    assert_eq!(
        said(&checked(false, report.clone())),
        [(
            Say::Note,
            "Browser: CEF 158.0.10 is newer than this oso's 158.0.6; a newer oso build brings it"
                .to_owned()
        )]
    );
    let later = Report {
        behind: Some(("158.0.10".to_owned(), 7)),
        ..report
    };
    assert_eq!(
        said(&checked(false, later)),
        [(
            Say::Message,
            "Browser: this oso's CEF 158.0.6 has been behind for 7 days, and gets no more of Chromium's fixes; a newer oso build brings CEF 158.0.10"
                .to_owned()
        )]
    );
}

#[test]
fn a_self_built_build_not_fetched_an_expired_line_and_the_token_s_days_are_said() {
    let why = "CEF 160.0.2, built by oso's maintainers, was not fetched: GitHub refused the token";
    let report = Report {
        kept: Some("158.0.6".to_owned()),
        self_not_fetched: Some(why.to_owned()),
        token_days: Some(3),
        ..Report::default()
    };
    assert_eq!(
        said(&checked(false, report.clone())),
        [
            (Say::Note, format!("Browser: {why}")),
            (
                Say::Note,
                "Browser: the token for the private repository of dists expires in 3 days; make a new one (docs/user/daily-use.md)"
                    .to_owned()
            ),
        ]
    );
    // Asked: in the echo area too.
    assert_eq!(
        said(&checked(true, report))[0],
        (Say::Error, format!("Browser: {why}"))
    );
    let expired = |days| Report {
        kept: Some("160.0.2".to_owned()),
        self_expired: Some(("160.0.2".to_owned(), days)),
        ..Report::default()
    };
    let line = "Browser: the line for this oso's CEF 160.0.2, built by oso's maintainers, expired 6 days ago; it is kept, and a rebuild of oso from main brings its renewal";
    assert_eq!(
        said(&checked(false, expired(6))),
        [(Say::Note, line.to_owned())]
    );
    assert_eq!(said(&checked(false, expired(7)))[0].0, Say::Message);
}

/// A look that found nothing new, in a dist or not.
fn looked(asked: bool, dist: bool) -> Looked {
    let report = Report {
        kept: Some("158.0.6".to_owned()),
        whole_app: dist,
        ..Report::default()
    };
    Looked {
        cef: Some(checked(asked, report)),
        extensions: Some(ExtensionsChecked {
            asked,
            result: Ok(extensions::Report {
                failed: vec!["1Password: no answer".to_owned()],
                ..extensions::Report::default()
            }),
        }),
        app: dist.then(|| AppChecked {
            asked,
            result: Ok(AppReport {
                own: 8,
                ..AppReport::default()
            }),
        }),
    }
}

/// The lines of an asked look that found nothing new in dist-8.
fn answered() -> [(Say, String); 3] {
    [
        (
            Say::Message,
            "Browser: CEF 158.0.6 is the newest build for this oso",
        ),
        (
            Say::Error,
            "Browser: an extension's update failed: 1Password: no answer",
        ),
        (Say::Message, "oso: this oso, dist-8, is the newest"),
    ]
    .map(|(say, line)| (say, line.to_owned()))
}

#[test]
fn a_dist_s_answer_is_said_last_as_the_echo_area_keeps_it() {
    assert_eq!(looked(true, true).said(), answered());
}

#[test]
fn an_ask_during_a_dist_s_daily_look_is_answered_by_it() {
    let (ask, asks) = mpsc::channel();
    let mut daily = looked(false, true);
    daily.answer(&asks);
    assert!(!daily.answers());
    assert!(
        daily.said().iter().all(|(say, _)| *say == Say::Note),
        "still quiet"
    );
    ask.send(Ask::Check).unwrap();
    daily.answer(&asks);
    assert_eq!(daily.said(), answered());
    assert!(asks.try_recv().is_err(), "answered: no second look");
}

#[test]
fn an_ask_that_a_look_does_not_answer_stays_for_the_next() {
    let (ask, asks) = mpsc::channel();
    ask.send(Ask::Check).unwrap();
    // Not a dist: the daily look may not read the token.
    let mut daily = looked(false, false);
    daily.answer(&asks);
    assert!(!daily.answers());
    assert!(asks.try_recv().is_ok());
    // A dist's check tried again looked for no CEF build.
    ask.send(Ask::Check).unwrap();
    let mut again = Looked {
        cef: None,
        extensions: None,
        ..looked(false, true)
    };
    again.answer(&asks);
    assert!(!again.answers());
    assert!(asks.try_recv().is_ok());
    // A look that was itself asked for takes no other ask.
    ask.send(Ask::Check).unwrap();
    looked(true, true).answer(&asks);
    assert!(asks.try_recv().is_ok());
}

/// What is asked for a font during a look waits for its turn, whether the look answers a check or
/// not (ADR 0377).
#[test]
fn a_look_keeps_what_was_asked_for_a_font() {
    let (ask, asks) = mpsc::channel();
    let font = oso_browser::update::font_package("JB Mono Square").unwrap();
    for check in [true, false] {
        let job = || Ask::Font(super::theme_font::Job::Look(font));
        ask.send(job()).unwrap();
        if check {
            ask.send(Ask::Check).unwrap();
        }
        ask.send(job()).unwrap();
        let mut daily = looked(false, true);
        let kept = daily.answer(&asks);
        assert_eq!(daily.answers(), check);
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|ask| matches!(ask, Ask::Font(_))));
    }
}

#[test]
fn a_thread_that_panics_says_that_it_ended_once_no_ask_can_reach_it() {
    let (ask, asks) = mpsc::channel();
    let (ended, heard) = mpsc::channel();
    let asking = ask.clone();
    let thread = std::thread::spawn(move || {
        until_ended(
            asks,
            |_| panic!("a check that panics, for the test"),
            move || ended.send(asking.send(Ask::Check).is_err()).unwrap(),
        );
    });
    assert!(thread.join().is_err());
    assert_eq!(heard.recv(), Ok(true));
    assert!(ask.send(Ask::Check).is_err());
}
