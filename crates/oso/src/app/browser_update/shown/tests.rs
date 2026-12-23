//! The tests of what the header is given of an update: each phase in words, and which goes first.
//!
//! Must not depend on: the app, a window or the updater's threads; these run on values alone.

use oso_browser::update::{Build, Progress, Step};

use super::{Staging, shown};
use crate::app::browser_update::asks::Asks;
use crate::app::draw::UpdateShown;

const CEF: &str = "158.0.9+gabcdef0+chromium-158.0.8127.99";

fn goes(words: &str) -> Option<UpdateShown> {
    let (mark, words) = words.split_once(' ').unwrap();
    Some(UpdateShown::goes(mark.chars().next()?, words))
}

fn staging(build: &str, step: Option<Step>) -> Staging {
    Staging {
        named: build.to_owned(),
        prefix: "oso",
        build: build.to_owned(),
        step,
    }
}

#[test]
fn a_look_shows_only_once_asked_for_or_once_it_fetches() {
    let mut asks = Asks::default();
    assert_eq!(shown(&asks, None, '⠹'), None);
    // The daily look's download, with no ask.
    let size = 281 << 20;
    let come = Progress::Downloading {
        build: Build::Dist(31),
        received: 118 << 20,
        size,
    };
    assert_eq!(asks.progressed(Some(come)), None, "no message");
    let bar = UpdateShown::downloads("dist-31", 118 << 20, size);
    assert_eq!(shown(&asks, None, '⠹'), Some(bar));
    asks.ended(false);
    assert_eq!(shown(&asks, None, '⠹'), None);
    asks.ask(true);
    assert_eq!(shown(&asks, None, '⠹'), goes("⠹ looking for updates"));
    asks.stopped();
    assert_eq!(shown(&asks, None, '⠹'), None, "the thread ended");
}

#[test]
fn checks_are_counted_and_a_cef_build_is_named_by_its_first_number() {
    let mut asks = Asks::default();
    asks.progressed(Some(Progress::Verifying {
        build: Build::Cef(CEF.to_owned()),
        step: 2,
        of: 2,
    }));
    assert_eq!(shown(&asks, None, '▶'), goes("▶ CEF 158 verifying 2/2"));
}

#[test]
fn an_install_says_its_steps_and_when_macos_may_ask() {
    let mut asks = Asks::default();
    asks.ask(true);
    let said = |build, step| shown(&asks, Some(&staging(build, step)), '⠹');
    assert_eq!(said("dist-31", None), goes("⠹ dist-31 installing"));
    assert_eq!(
        said("dist-31", Some(Step::Move)),
        goes("⠹ dist-31 installing 2/4"),
        "before a look under way"
    );
    let words = "⚠ CEF 158 signing 5/7: keychain".to_owned();
    assert_eq!(
        said("CEF 158", Some(Step::Sign)),
        Some(UpdateShown::MayWait(words))
    );
}
