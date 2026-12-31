//! Tests of one device's buffer: when a still is due, and what its header and text say.
//!
//! Must not depend on: the editor, a thread or a program.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::super::which::Udid;
use super::super::words::text;
use super::*;

mod emulator;

const SEEN: (bool, bool) = (true, true);

fn shown() -> Shown {
    let buffer: BufferId = Editor::default().window().buffer();
    let id = DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap());
    Shown::new((id, "iPhone 17".into(), "iOS 26.5".into()), buffer)
}

fn still() -> Result<File, Lost> {
    Ok(File::open("/dev/null").unwrap())
}

fn at(time: &str) -> Option<String> {
    Some(time.into())
}

fn says(shown: &Shown, now: Instant) -> (String, String) {
    (shown.note(false, false), text(&shown.says(now)))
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
    assert_eq!(shown.note(false, false), "still 14:26:07");
}

const SIZE: (u32, u32) = (1206, 2622);

/// A device on, with a still, whose live picture 1 has given a frame.
fn live(now: Instant) -> Shown {
    let mut shown = shown();
    shown.took(still(), at("14:26:05"), now);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
    shown.watched(1, now);
    assert_eq!(shown.watch_due(true), None);
    assert_eq!(
        shown.note(false, false),
        "still 14:26:05",
        "until its first frame"
    );
    assert!(shown.due(now + BETWEEN, SEEN), "stills go on until then");
    assert_eq!(shown.framed_by(1, SIZE), Some(true));
    shown
}

#[test]
fn a_live_device_says_so_and_takes_no_stills() {
    let now = Instant::now();
    let mut shown = live(now);
    assert_eq!(shown.framed_by(1, SIZE), Some(false), "nothing new to say");
    let says_live = ("live · keys: oso".into(), "iPhone 17 is live.".into());
    assert_eq!(says(&shown, now), says_live);
    assert_eq!(shown.shape(), SIZE);
    // Neither a reload nor `g` asks for a still, and one on its way changes nothing.
    shown.wanted(now);
    shown.wanted_again(now);
    assert_eq!(shown.wakes(now, SEEN), None);
    shown.took(still(), at("14:26:07"), now);
    shown.took(Err(Lost::Failed("no screen".into())), None, now);
    assert_eq!(says(&shown, now), says_live);
    assert!(shown.picture.file.is_none());
    // It turns: its shape is the frame's.
    shown.framed_by(1, (SIZE.1, SIZE.0));
    assert_eq!(shown.shape(), (SIZE.1, SIZE.0));
    // But one that says the device is off counts.
    shown.took(Err(Lost::Off), None, now);
    assert_eq!(shown.note(false, false), "off");
    assert_eq!(shown.watch_due(true), Some(Due::Stop));
}

#[test]
fn a_hidden_device_has_no_live_picture_and_no_late_frame_of_it() {
    let now = Instant::now();
    let mut shown = live(now);
    assert_eq!(shown.watch_due(false), Some(Due::Stop));
    shown.unwatched(at("14:27:00"), now);
    assert_eq!(shown.note(false, false), "still 14:27:00");
    assert_eq!(shown.framed_by(1, SIZE), None);
    assert!(!shown.live_ended(1, &Ended::NoBuffer, None, now));
    assert_eq!(shown.watch_due(false), None);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
    shown.watched(2, now);
    assert_eq!(shown.framed_by(1, SIZE), None, "the run before");
    assert_eq!(shown.framed_by(2, SIZE), Some(true));
}

#[test]
fn a_frame_on_its_way_when_the_device_goes_off_does_not_turn_it_on_again() {
    let now = Instant::now();
    let mut shown = live(now);
    shown.is_off();
    assert_eq!(shown.framed_by(1, SIZE), None);
    assert_eq!(shown.note(false, false), "off");
    assert_eq!(shown.watch_due(true), Some(Due::Stop));
    // Nor are there words for how its helper ended.
    assert!(!shown.live_ended(1, &Ended::NoBuffer, None, now));
    assert_eq!(shown.note(false, false), "off");
    assert_eq!(shown.watch_due(true), None);
}

#[test]
fn a_live_picture_that_stops_leaves_stills_until_it_is_asked_for_again() {
    let now = Instant::now();
    let mut shown = live(now);
    // Its helper starts again: stills go on until its next frame.
    shown.stopped(1, at("14:27:00"), now);
    assert_eq!(shown.note(false, false), "still 14:27:00");
    assert!(shown.due(now, SEEN));
    assert_eq!(shown.framed_by(1, SIZE), Some(true));
    let ended = Ended::Helper(End::Mismatch);
    assert!(shown.live_ended(1, &ended, at("14:28:00"), now));
    assert_eq!(shown.note(false, false), "still 14:28:00");
    assert!(shown.due(now, SEEN));
    for seen in [true, false, true] {
        assert_eq!(shown.watch_due(seen), None, "not by itself");
    }
    shown.wanted(now);
    assert_eq!(shown.watch_due(true), None, "nor after a reload");
    shown.wanted_again(now);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
}

#[test]
fn a_device_its_helper_saw_go_off_or_away_is_as_a_still_would_have_said() {
    let now = Instant::now();
    for (end, note) in [(End::Off, "off"), (End::Gone, "gone")] {
        let mut shown = live(now);
        shown.turned_on = true;
        shown.takes();
        assert!(shown.live_ended(1, &Ended::Helper(end), at("14:27:00"), now));
        assert!(!shown.turned_on);
        // The still on its way is of before.
        shown.took(still(), at("14:27:01"), now);
        assert_eq!(shown.note(false, false), note);
        assert_eq!(shown.watch_due(true), None);
        // Turned on again, it is live again.
        shown.boots(Arc::default(), now);
        assert_eq!(shown.watch_due(true), None, "not while it boots");
        shown.booted(Ok(true), now);
        assert_eq!(shown.watch_due(true), Some(Due::Start));
    }
}

#[test]
fn with_no_helper_stills_come_as_if_there_were_no_live_picture() {
    let now = Instant::now();
    let (mut with, mut without) = (shown(), shown());
    with.wanted(now);
    without.wanted(now);
    let same = |with: &Shown, without: &Shown, now: Instant| {
        assert_eq!(says(with, now), says(without, now));
        assert_eq!(with.wakes(now, SEEN), without.wakes(now, SEEN));
        assert_eq!(with.due(now, SEEN), without.due(now, SEEN));
    };
    with.watched(1, now);
    same(&with, &without, now);
    assert!(with.live_ended(1, &Ended::NoHelper, at("14:26:00"), now));
    for turn in 0..3 {
        let now = now + BETWEEN * turn;
        same(&with, &without, now);
        for shown in [&mut with, &mut without] {
            assert!(shown.due(now, SEEN));
            shown.takes();
            shown.took(still(), at("14:26:05"), now);
        }
        same(&with, &without, now);
        assert_eq!(with.watch_due(true), None);
    }
}

#[test]
fn only_a_live_picture_whose_device_says_so_is_touched_and_its_header_says_if_not() {
    let now = Instant::now();
    let mut shown = shown();
    shown.watched(1, now);
    // Known before the first frame: a still is not touched.
    assert!(!shown.told_hands(1, Some(true)));
    assert_eq!(shown.touchable(), None);
    shown.framed_by(1, (300, 600)).unwrap();
    assert_eq!(
        (shown.touchable(), shown.note(false, false).as_str()),
        (Some(1), "live · keys: oso")
    );
    assert!(shown.told_hands(1, Some(false)), "the header changes");
    assert_eq!(shown.touchable(), None);
    assert_eq!(shown.note(false, false), "live · no touch");
    // Of another run: nothing.
    assert!(!shown.told_hands(7, Some(true)));
    assert_eq!(shown.touchable(), None);
    // The helper ended, and another starts: it is a still until its frame.
    shown.told_hands(1, Some(true));
    shown.stopped(1, at("14:26:05"), now);
    assert_eq!((shown.touchable(), shown.refuses()), (None, false));
    assert_eq!(shown.note(false, false), "still 14:26:05");
    // Shown anew, it is not known yet.
    shown.unwatched(None, now);
    shown.watched(2, now);
    shown.framed_by(2, (300, 600)).unwrap();
    assert_eq!(
        (shown.touchable(), shown.note(false, false).as_str()),
        (None, "live · keys: oso")
    );
    // One that takes them says who has them.
    shown.told_hands(2, Some(true));
    assert_eq!(shown.note(true, false), "live · keys: device");
    assert_eq!(shown.note(false, true), "live · looking");
    shown.told_hands(2, Some(false));
    assert_eq!(shown.note(true, false), "live · no touch");
}

/// What an agent's act hears goes by it: that the device is not ready yet, and not that nobody shows it.
#[test]
fn a_device_gets_ready_until_its_first_frame_and_its_word_on_touches() {
    let now = Instant::now();
    let mut shown = shown();
    for state in [State::Booting(now), State::TurningOn, State::Off] {
        shown.state = state;
        assert!(!shown.gets_ready());
    }
    shown.state = State::On(None);
    assert!(shown.gets_ready(), "its picture is about to run");
    shown.watched(1, now);
    assert!(shown.gets_ready(), "no frame");
    shown.framed_by(1, (300, 600)).unwrap();
    assert!(shown.gets_ready(), "no word on touches");
    shown.told_hands(1, Some(true));
    assert_eq!((shown.touchable(), shown.gets_ready()), (Some(1), false));
    shown.told_hands(1, Some(false));
    assert_eq!((shown.refuses(), shown.gets_ready()), (true, false));
    // No live picture will come: it would never be ready.
    shown.told_hands(1, None);
    shown.watch = Watch::Ended;
    assert!(!shown.gets_ready());
}

#[test]
fn a_turn_goes_between_upright_and_one_side() {
    let now = Instant::now();
    let mut shown = shown();
    // An app that does not turn leaves the picture upright: the next turn still goes back.
    for way in [Way::Sideways, Way::Upright, Way::Sideways] {
        assert_eq!(shown.turns(), way);
        shown.turned(true, now);
        assert!(shown.due(now, SEEN), "a new still shows it");
    }
    // Before oso turned it, and after a turn that failed, its picture says how it is held.
    shown.turned(false, now);
    shown.picture.size = Some((2622, 1206));
    assert_eq!(shown.turns(), Way::Upright);
    // One that was off is upright again.
    shown.is_off();
    shown.picture.size = None;
    assert_eq!(shown.turns(), Way::Sideways);
}
