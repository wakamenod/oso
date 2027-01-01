//! Tests of an Android emulator's buffer: it has a live picture or none, and says why.
//!
//! Must not depend on: the editor, a thread or a program.

use oso_device::client::Why;
use oso_device::message::Words;
use oso_platform::process::start_time;

use super::super::super::which::{AvdId, Folded};
use super::super::super::words::laid_out;
use super::*;

fn pixel() -> Shown {
    let buffer = Editor::default().window().buffer();
    let id = DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap());
    let mut shown = Shown::new((id, "Pixel 9".into(), "Android 16".into()), buffer);
    shown.turned_on = true;
    shown.process = Some(Carried::new(1, std::time::SystemTime::UNIX_EPOCH));
    shown
}

/// The rows as they are drawn on the empty screen, and the header's note.
fn drawn(shown: &Shown, now: Instant) -> (String, Vec<String>) {
    let rows = laid_out(&shown.says(now), (40, 30)).unwrap().into_iter();
    let rows = rows.map(|(_, row)| {
        let words: Vec<String> = row.into_iter().map(|word| word.text).collect();
        words.join(" ")
    });
    let rows = rows.filter(|row| !row.is_empty()).collect();
    (shown.note(false, false), rows)
}

fn no_still(shown: &Shown, now: Instant) {
    assert!(!shown.due(now + BETWEEN * 9, SEEN));
    assert_eq!(shown.wakes(now, SEEN), None);
}

#[test]
fn an_emulator_that_is_up_shows_its_live_picture_and_asks_for_no_still() {
    let (now, mut shown) = (Instant::now(), pixel());
    assert_eq!(shown.shape(), (1080, 2400));
    shown.boots(Arc::default(), now);
    shown.booted(Ok(true), now);
    assert_eq!(drawn(&shown, now).0, "connecting");
    no_still(&shown, now);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
    shown.watched(1, now);
    no_still(&shown, now);
    shown.told_hands(1, Some(false));
    assert_eq!(shown.touchable(), None);
    shown.framed_by(1, (405, 900));
    assert_eq!(drawn(&shown, now).0, "live · no touch");
    shown.told_hands(1, Some(true));
    assert_eq!(shown.touchable(), Some(1));
    assert_eq!(drawn(&shown, now).0, "live · keys: oso");
    // As after a hot reload, and as its helper ends and starts again.
    shown.wanted(now);
    no_still(&shown, now);
    shown.stopped(1, at("14:26:05"), now);
    no_still(&shown, now);
    assert_eq!(drawn(&shown, now).0, "still 14:26:05");
}

#[test]
fn its_settings_size_gives_way_to_the_pictures() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.told_size = Some((2560, 1600));
    assert_eq!(shown.shape(), (2560, 1600));
    // It was turned since.
    shown.watched(1, now);
    shown.framed_by(1, (400, 640));
    assert_eq!(shown.shape(), (400, 640));
}

#[test]
fn a_picture_that_ends_says_why_until_g_tries_again() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.watched(1, now);
    let words = Words::new("the emulator refused its own token");
    let ended = Ended::Helper(End::Broken(Why::Said(words)));
    assert!(shown.live_ended(1, &ended, None, now));
    let (note, rows) = drawn(&shown, now);
    assert_eq!(note, "failed");
    assert_eq!(
        rows,
        [
            "There is no picture of Pixel",
            "9.",
            "No live picture: the emulator",
            "refused its own token.",
            "g tries again."
        ]
    );
    assert_eq!(shown.watch_due(true), None, "not by itself");
    shown.wanted_again(now);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
    no_still(&shown, now);
    // It is on, so oso still asks about it.
    assert!(shown.turned_on);
}

#[test]
fn a_size_that_waits_goes_with_its_picture() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.watched(1, now);
    assert!(shown.fit.due((500, 900), (1080, 2400), now));
    assert!(!shown.fit.due((600, 900), (1080, 2400), now));
    assert!(shown.fits_at().is_some());
    shown.live_ended(1, &Ended::NoBuffer, None, now);
    assert_eq!(shown.fits_at(), None, "or oso would draw without end");
}

#[test]
fn a_start_that_failed_keeps_its_reason_and_is_not_asked_about() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.boots(Arc::default(), now);
    shown.booted(Err("The emulator ended by itself.".into()), now);
    let (note, rows) = drawn(&shown, now);
    assert_eq!(note, "failed");
    assert!(
        rows.contains(&"The emulator ended by itself.".to_owned()),
        "{rows:?}"
    );
    assert_eq!(
        shown.watch_due(true),
        None,
        "its helper would only say that it is off"
    );
    assert!(!shown.turned_on, "nothing is asked about it");
}

/// `k` has nothing to shut down then. One that somebody else started may run, so about that it asks.
#[test]
fn only_an_emulator_that_oso_started_has_ended_once_its_process_is_gone() {
    let now = Instant::now();
    let me = std::process::id();
    let began = start_time(me).unwrap().unwrap();
    // No process with this number began then.
    let gone = Carried::new(me, began - std::time::Duration::from_secs(60));
    for (process, ended) in [
        (Some(gone), true),
        (Some(a_running_one()), false),
        (None, false),
    ] {
        let mut shown = pixel();
        shown.process = process;
        shown.boots(Arc::default(), now);
        assert!(!shown.has_ended(), "its start is waited for");
        shown.booted(Err("The emulator ended by itself.".into()), now);
        assert_eq!(shown.has_ended(), ended);
    }
}

/// The process of this test, which runs.
fn a_running_one() -> Carried {
    let me = std::process::id();
    Carried::new(me, start_time(me).unwrap().unwrap())
}

#[test]
fn one_that_cannot_be_reached_is_not_called_off_while_its_process_runs() {
    let now = Instant::now();
    let off = Ended::Helper(End::Off);
    let is_told = |shown: &Shown| {
        assert_eq!(shown.state, State::Failed(NO_WAY_IN.into()));
        assert_eq!(shown.watch_due(true), None, "not by itself");
    };
    let mut shown = pixel();
    shown.process = Some(a_running_one());
    shown.boots(Arc::default(), now);
    shown.booted(Err(NO_WAY_IN.into()), now);
    is_told(&shown);
    assert!(!shown.has_ended(), "`k` shuts it down");
    // `g`, and as well the first look after a restart.
    shown.wanted_again(now);
    shown.watched(1, now);
    assert!(shown.live_ended(1, &off, None, now));
    is_told(&shown);
    // Once its process ended, it is off.
    shown.process = pixel().process;
    shown.wanted_again(now);
    shown.watched(2, now);
    assert!(shown.live_ended(2, &off, None, now));
    assert_eq!((shown.state.clone(), shown.process), (State::Off, None));
}

#[test]
fn one_that_showed_a_picture_is_off_while_its_process_still_ends() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.process = Some(a_running_one());
    shown.watched(1, now);
    shown.framed_by(1, (405, 900));
    assert!(shown.live_ended(1, &Ended::Helper(End::Off), None, now));
    assert_eq!(shown.state, State::Off);
}

#[test]
fn one_that_still_turns_on_goes_on_while_its_process_runs() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.process = Some(a_running_one());
    shown.boots(Arc::default(), now);
    shown.booted(Ok(false), now);
    shown.wanted_again(now);
    shown.takes();
    shown.runs(false);
    assert_eq!(shown.state, State::TurningOn);
}

#[test]
fn a_shutdown_shows_that_it_goes_on_and_then_that_it_is_off_or_still_on() {
    let now = Instant::now();
    let going = || {
        let mut shown = pixel();
        shown.watched(1, now);
        shown.framed_by(1, (405, 900));
        shown.goes_off();
        assert_eq!(shown.watch_due(true), Some(Due::Stop), "its picture ends");
        assert_eq!(shown.framed_by(1, (405, 900)), None);
        shown.wanted(now);
        no_still(&shown, now);
        shown
    };
    let mut shown = going();
    let rows = |rows: &[&str]| rows.iter().map(|row| (*row).to_owned()).collect::<Vec<_>>();
    let said = ("shutting down".into(), rows(&["Pixel 9 is shutting down…"]));
    assert_eq!(drawn(&shown, now), said);
    shown.is_off();
    assert_eq!(drawn(&shown, now).0, "off");

    let mut shown = going();
    shown.stays_on("It did not shut down in time.".into());
    let still_on = [
        "Pixel 9 is still on.",
        "It did not shut down in time.",
        "g shows it again.",
    ];
    assert_eq!(drawn(&shown, now), ("still on".into(), rows(&still_on)));
    assert!(shown.turned_on, "an exit asks about it");
    // `g` looks whether it is on, and shows it then.
    shown.wanted_again(now);
    assert!(shown.due(now, SEEN));
    shown.takes();
    shown.runs(true);
    shown.unwatched(None, now);
    assert_eq!(shown.watch_due(true), Some(Due::Start));
}

#[test]
fn g_after_a_wait_that_was_stopped_looks_and_starts_nothing() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.boots(Arc::default(), now);
    shown.booted(Ok(false), now);
    assert_eq!(drawn(&shown, now).0, "booting");
    no_still(&shown, now);
    shown.wanted_again(now);
    assert!(shown.due(now, SEEN));
    shown.takes();
    shown.runs(false);
    assert_eq!(drawn(&shown, now).0, "off");
}

#[test]
fn one_that_is_turned_on_again_is_not_called_closed_any_more() {
    let (now, mut shown) = (Instant::now(), pixel());
    shown.fold.becomes(Folded::Closed, now);
    assert!(shown.fold.said().is_some());
    shown.boots(Arc::new(Handle::default()), now);
    assert_eq!(shown.fold.said(), None);
}
