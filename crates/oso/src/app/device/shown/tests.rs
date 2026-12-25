//! Tests of one device's buffer: when a still is due, and what its header and text say.
//!
//! Must not depend on: the editor, a thread or a program.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::super::words::text;
use super::*;

const SEEN: (bool, bool) = (true, true);

fn shown() -> Shown {
    let buffer: BufferId = Editor::default().window().buffer();
    let udid = Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap();
    Shown::new((udid, "iPhone 17".into(), "iOS 26.5".into()), buffer)
}

fn still() -> Result<File, Lost> {
    Ok(File::open("/dev/null").unwrap())
}

fn at(time: &str) -> Option<String> {
    Some(time.into())
}

fn says(shown: &Shown, now: Instant) -> (String, String) {
    (shown.note(), text(&shown.says(now)))
}

#[test]
fn a_still_is_due_two_seconds_after_the_last_only_while_seen_with_the_focus() {
    let now = Instant::now();
    let mut shown = shown();
    assert!(!shown.due(now, SEEN), "nothing asked for one");
    shown.wanted(now);
    for hidden in [(false, true), (true, false), (false, false)] {
        assert!(!shown.due(now + BETWEEN * 9, hidden), "{hidden:?}");
        assert_eq!(shown.wakes(now, hidden), None, "{hidden:?}");
    }
    assert!(shown.due(now, SEEN));
    shown.takes();
    shown.wanted(now);
    assert!(!shown.due(now, SEEN), "one at a time");
    shown.next = None;
    shown.took(still(), at("14:26:05"), now);
    assert!(!shown.due(now, SEEN));
    assert_eq!(shown.wakes(now, SEEN), Some(now + BETWEEN));
    assert!(shown.due(now + BETWEEN, SEEN));
    // The picture is not read yet, so it is on its way.
    let coming = "The first picture of iPhone 17 is on its way…";
    assert_eq!(says(&shown, now), ("still 14:26:05".into(), coming.into()));
}

#[test]
fn a_boot_counts_its_seconds_and_one_not_waited_for_says_so() {
    let now = Instant::now();
    let mut shown = shown();
    shown.boots(Arc::default(), now);
    let later = now + Duration::from_millis(12_400);
    assert_eq!(
        says(&shown, later),
        (
            "booting".into(),
            "iPhone 17 is turning on… 12 s C-g stops waiting.".into()
        )
    );
    assert_eq!(
        shown.wakes(later, SEEN),
        Some(now + Duration::from_secs(13))
    );
    shown.wanted(later);
    assert!(!shown.due(later, SEEN), "no still while it boots");
    shown.booted(Ok(false), later);
    assert_eq!(
        says(&shown, later),
        (
            "booting".into(),
            "iPhone 17 is still turning on. g looks again.".into()
        )
    );
    shown.wanted(later);
    assert!(shown.due(later, SEEN));
}

#[test]
fn a_device_that_changed_shows_no_old_picture_and_takes_no_more_stills() {
    let now = Instant::now();
    for (lost, note, words, on) in [
        (
            Lost::Off,
            "off",
            "iPhone 17 is off. M-x device-open turns it on.",
            false,
        ),
        (
            Lost::Gone,
            "gone",
            "iPhone 17 is no longer there. M-x device-open chooses another.",
            false,
        ),
        (
            Lost::Failed("no screen".into()),
            "failed",
            "There is no picture of iPhone 17. no screen g tries again.",
            true,
        ),
    ] {
        let mut shown = shown();
        shown.turned_on = true;
        shown.took(still(), at("14:26:05"), now);
        assert!(shown.picture.file.is_some());
        shown.takes();
        shown.took(Err(lost), None, now);
        assert_eq!(says(&shown, now), (note.into(), words.into()));
        assert!(shown.picture.file.is_none() && shown.picture.image.is_none());
        assert_eq!(shown.wakes(now, SEEN), None);
        assert_eq!(shown.turned_on, on, "{note}");
        assert_eq!(shown.framed(), note != "gone");
    }
}

#[test]
fn a_still_from_before_a_shutdown_changes_nothing() {
    let now = Instant::now();
    let mut shown = shown();
    shown.takes();
    shown.is_off();
    shown.took(still(), at("14:26:05"), now);
    assert_eq!(shown.state, State::Off);
    // The next one, as after `g`, counts.
    shown.wanted(now);
    shown.takes();
    shown.took(still(), at("14:26:07"), now);
    assert_eq!(shown.note(), "still 14:26:07");
}
