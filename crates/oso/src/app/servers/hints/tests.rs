//! Tests of when lines are asked about for their inlay hints, on a clock of the test's.
//!
//! Must not depend on: `App`, a server or the time.

use super::*;

/// A window of ten rows at line `top`.
fn view(top: usize) -> Vec<HintView> {
    vec![HintView {
        seen: top..top + 10,
        around: top.saturating_sub(10)..top + 20,
    }]
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Asks at `now` and answers at once, having `changed` what shows.
fn round(watched: &mut Watched, now: Instant, changed: bool) -> Option<Range<usize>> {
    let lines = watched.ask(now)?;
    let asking = watched.asking.take().unwrap();
    watched.answered(now, asking, changed);
    Some(lines)
}

#[test]
fn a_buffer_is_asked_about_at_once_and_again_only_past_what_is_held() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(100));
    assert_eq!(watched.due(), Some(start));
    assert_eq!(round(&mut watched, start, true), Some(90..120));
    assert_eq!(watched.due(), None, "all in view is held");

    // A scroll within them asks nothing, and one past them once it rests.
    let now = start + ms(1000);
    watched.looked(now, 0, view(110));
    assert_eq!(watched.due(), None);
    watched.looked(now, 0, view(111));
    watched.looked(now + ms(50), 0, view(112));
    watched.looked(now + ms(60), 0, view(112));
    assert_eq!(watched.due(), Some(now + ms(150)));
    assert_eq!(watched.ask(now + ms(149)), None);
    assert_eq!(watched.ask(now + ms(150)), Some(102..132));
}

#[test]
fn an_edit_gives_up_the_ask_under_way_and_a_scroll_waits_for_it() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(0));
    assert!(watched.ask(start).is_some());
    watched.looked(start + ms(10), 0, view(100));
    assert_eq!(watched.due(), None, "the scroll waits");
    // Its answer would be about another text: the next goes a pause after it was sent.
    watched.looked(start + ms(100), 1, view(100));
    assert_eq!(watched.due(), Some(start + PAUSE));
    assert_eq!(watched.ask(start + PAUSE), Some(90..120));
    // On a slow server, once the edits rest.
    let edited = start + ms(2000);
    watched.looked(edited, 2, view(100));
    assert_eq!(watched.due(), Some(edited + EDIT_REST));
    // A scroll does not cut the rest of an edit short.
    watched.looked(edited + ms(10), 2, view(101));
    assert_eq!(watched.due(), Some(edited + EDIT_REST));
}

#[test]
fn a_refresh_waits_for_the_pause_and_refreshes_that_change_nothing_wait_longer() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(0));
    round(&mut watched, start, true);
    // Said a hundred times, it asks once, after the pause.
    for _ in 0..100 {
        watched.refresh();
    }
    let mut now = start + PAUSE;
    assert_eq!(watched.due(), Some(now));
    for pause in [1000, 2000, 4000, 4000] {
        assert!(round(&mut watched, now, false).is_some());
        assert_eq!(watched.due(), None);
        watched.refresh();
        now += ms(pause);
        assert_eq!(watched.due(), Some(now));
    }
    // Hints that changed bring the short pause back.
    assert!(round(&mut watched, now, true).is_some());
    watched.refresh();
    assert_eq!(watched.due(), Some(now + PAUSE));
}

#[test]
fn a_refresh_while_an_ask_is_under_way_asks_again_after_its_answer() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(0));
    assert!(watched.ask(start).is_some());
    watched.refresh();
    assert_eq!(watched.due(), None);
    let asking = watched.asking.take().unwrap();
    watched.answered(start, asking, true);
    assert_eq!(watched.due(), Some(start + PAUSE));
}

#[test]
fn asks_that_fail_stop_until_something_changes() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(0));
    let mut now = start;
    for _ in 0..TRIES {
        assert!(watched.ask(now).is_some());
        let asking = watched.asking.take().unwrap();
        watched.failed(now, asking);
        now += PAUSE;
    }
    assert_eq!(watched.due(), None, "left alone");
    // An edit gives it one more try, and a refresh three.
    watched.looked(now, 1, view(0));
    now += EDIT_REST;
    assert!(watched.ask(now).is_some());
    let asking = watched.asking.take().unwrap();
    watched.failed(now, asking);
    assert_eq!(watched.due(), None);
    watched.refresh();
    assert_eq!(watched.due(), Some(now + PAUSE));
    assert_eq!(watched.failed, 0);
}

#[test]
fn two_windows_far_apart_are_asked_about_one_after_the_other_and_both_are_kept() {
    let start = Instant::now();
    let views = [view(0), view(1000)].concat();
    let mut watched = Watched::new(1, start, 0, views);
    assert_eq!(round(&mut watched, start, true), Some(0..20));
    let next = start + PAUSE;
    assert_eq!(watched.due(), Some(next));
    assert_eq!(watched.ask(next), Some(990..1020));
    let asking = watched.asking.take().unwrap();
    assert_eq!(watched.answered(next, asking, true), [0..20, 990..1020]);
    assert_eq!(watched.due(), None);
    // The view goes on: what is left behind is let go, and asked about again on the way back.
    let now = next + ms(1000);
    watched.looked(now, 0, [view(500), view(1000)].concat());
    assert_eq!(watched.ask(now + SCROLL_REST), Some(490..520));
    let asking = watched.asking.take().unwrap();
    let keep = watched.answered(now, asking, true);
    assert_eq!(keep, [490..520, 990..1020]);
    assert_eq!(watched.held, keep);
}

#[test]
fn hints_that_went_off_and_on_between_two_looks_are_asked_for_again() {
    let start = Instant::now();
    let mut watched = Watched::new(1, start, 0, view(0));
    watched.switched(3);
    round(&mut watched, start, true);
    watched.switched(3);
    assert_eq!(watched.due(), None, "held");
    watched.switched(4);
    assert_eq!(watched.due(), Some(start + PAUSE));
    // The answer under way is about the text as it is, so it is enough.
    assert!(watched.ask(start + PAUSE).is_some());
    watched.switched(5);
    let asking = watched.asking.take().unwrap();
    watched.answered(start + PAUSE, asking, true);
    assert_eq!(watched.due(), None);
}
