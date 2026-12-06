//! Tests of a buffer's animation (ADR 0231, step 4c): playing once through, the delays and their
//! floor, frames and speeds as Emacs's keys change them, and stopping when frames come late.
//!
//! Must not depend on: the host or the views; time is given.

use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, ImageChange, ImageSpeed};

use super::{Animations, NO_ANIMATION, START_AFTER};

fn buffer() -> BufferId {
    Editor::with_buffer(Buffer::from_text("a.gif", ""))
        .window()
        .buffer()
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Animations with one of `frames` frames, of `buffer` probed at revision 0.
fn animations(buffer: BufferId, frames: u32) -> Animations {
    let mut animations = Animations::default();
    animations.get(buffer, 0, frames);
    animations
}

/// Changes `buffer`'s animation of `frames` frames.
fn change(
    animations: &mut Animations,
    buffer: BufferId,
    frames: u32,
    change: ImageChange,
    now: Instant,
) -> Option<String> {
    animations.change((buffer, 0, frames), change, now)
}

/// Plays from `now` with each frame shown at once, its file giving it `delay_ms`: the frames
/// shown and when, until it stops.
fn play(
    animations: &mut Animations,
    buffer: BufferId,
    delay_ms: u32,
    now: Instant,
) -> Vec<(u32, Duration)> {
    let mut shown = Vec::new();
    while let Some(due) = animations.due() {
        assert_eq!(animations.tick(due), (true, false));
        let frame = animations.frame(buffer, 0);
        shown.push((frame, due - now));
        animations.showed(due, |each, awaited| {
            (each == buffer && awaited == frame).then_some(delay_ms)
        });
    }
    shown
}

#[test]
fn ret_plays_once_through_from_the_frame_shown_after_a_moment_then_stops() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 3);
    assert_eq!(
        change(&mut animations, buffer, 3, ImageChange::Animate, now),
        None
    );
    assert!(animations.of(buffer).unwrap().playing());
    assert_eq!(animations.tick(now + ms(199)), (false, false), "not yet");
    assert_eq!(
        play(&mut animations, buffer, 50, now),
        [(0, START_AFTER), (1, ms(250)), (2, ms(300))]
    );
    assert!(!animations.of(buffer).unwrap().playing(), "once through");
    assert_eq!(animations.of(buffer).unwrap().note(), "[3/3]");

    // At the last frame, `RET` plays from the first.
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    assert_eq!(play(&mut animations, buffer, 50, now)[0], (0, START_AFTER));
    // From the middle, from there; a second `RET` stops it.
    change(&mut animations, buffer, 3, ImageChange::FrameNumber(2), now);
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    assert_eq!(animations.due(), None);
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    assert_eq!(play(&mut animations, buffer, 50, now)[0], (1, START_AFTER));
}

#[test]
fn a_frame_shows_its_delay_over_the_speed_at_least_10_ms_and_100_ms_with_none() {
    let (buffer, now) = (buffer(), Instant::now());
    let frames = |delay_ms, speed: &[ImageSpeed]| {
        let mut animations = animations(buffer, 2);
        for speed in speed {
            change(&mut animations, buffer, 2, ImageChange::Speed(*speed), now);
        }
        change(&mut animations, buffer, 2, ImageChange::Animate, now);
        let played = play(&mut animations, buffer, delay_ms, now);
        played[1].1 - played[0].1
    };
    assert_eq!(frames(40, &[]), ms(40));
    assert_eq!(frames(40, &[ImageSpeed::Faster]), ms(20));
    assert_eq!(frames(40, &[ImageSpeed::Slower]), ms(80));
    assert_eq!(frames(0, &[]), ms(100), "no delay is 100 ms");
    assert_eq!(frames(4, &[]), ms(10), "the floor");
    let slowest = [ImageSpeed::Slower; 1100];
    assert_eq!(
        frames(40, &slowest),
        Duration::from_secs(24 * 60 * 60),
        "a speed of 0"
    );
}

#[test]
fn the_next_frame_waits_for_one_shown_late_and_the_delay_counts_from_the_ask() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 3);
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    let asked = now + START_AFTER;
    animations.tick(asked);
    assert_eq!(animations.due(), None, "it waits for a window to show it");
    animations.showed(asked + ms(30), |_, _| None);
    assert_eq!(animations.due(), None, "no window shows it yet");
    animations.showed(asked + ms(30), |_, _| Some(100));
    assert_eq!(animations.due(), Some(asked + ms(100)), "from the ask");
    animations.tick(asked + ms(100));
    animations.showed(asked + ms(300), |_, _| Some(100));
    assert_eq!(
        animations.due(),
        Some(asked + ms(310)),
        "10 ms after a late one shows"
    );
}

#[test]
fn backwards_it_plays_to_the_first_and_frames_stay_within_the_ends() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 4);
    let mut set = |change_to| {
        change(&mut animations, buffer, 4, change_to, now);
        animations.frame(buffer, 0)
    };
    assert_eq!(set(ImageChange::Frame(2)), 2);
    assert_eq!(set(ImageChange::Frame(9)), 3);
    assert_eq!(set(ImageChange::Frame(-1)), 2);
    assert_eq!(set(ImageChange::Frame(i64::MIN)), 0);
    assert_eq!(set(ImageChange::FrameNumber(4)), 3);
    assert_eq!(set(ImageChange::FrameNumber(0)), 0);
    assert_eq!(set(ImageChange::FrameNumber(i64::MAX)), 3);
    assert_eq!(set(ImageChange::FrameNumber(2)), 1);
    set(ImageChange::Speed(ImageSpeed::Reverse));
    set(ImageChange::Animate);
    let frames: Vec<u32> = play(&mut animations, buffer, 10, now)
        .into_iter()
        .map(|(frame, _)| frame)
        .collect();
    assert_eq!(frames, [1, 0]);
    // Another revision of the buffer starts again.
    assert_eq!(animations.frame(buffer, 1), 0);
    assert_eq!(animations.get(buffer, 1, 4).frame, 0);
}

#[test]
fn speeds_say_themselves_as_emacs_prints_them_and_restart_a_playing_one() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 3);
    let mut speed = |speed, at| change(&mut animations, buffer, 3, ImageChange::Speed(speed), at);
    let said = [
        speed(ImageSpeed::Faster, now),
        speed(ImageSpeed::Faster, now),
        speed(ImageSpeed::Reverse, now),
        speed(ImageSpeed::Reset, now),
        speed(ImageSpeed::Slower, now),
        speed(ImageSpeed::Faster, now),
        speed(ImageSpeed::Reset, now),
    ];
    let said: Vec<String> = said.into_iter().map(Option::unwrap).collect();
    assert_eq!(
        said,
        ["2", "4", "-4", "-1", "-0.5", "-1.0", "-1"]
            .map(|speed| format!("Image speed is now {speed}"))
    );
    assert_eq!(animations.due(), None, "a speed alone plays nothing");
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    let later = now + ms(150);
    change(
        &mut animations,
        buffer,
        3,
        ImageChange::Speed(ImageSpeed::Faster),
        later,
    );
    assert_eq!(animations.due(), Some(later + START_AFTER), "started again");
}

#[test]
fn a_picture_of_one_frame_has_no_animation() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = Animations::default();
    for key in [
        ImageChange::Animate,
        ImageChange::Frame(1),
        ImageChange::FrameNumber(1),
        ImageChange::Speed(ImageSpeed::Faster),
    ] {
        assert_eq!(
            animations.change((buffer, 0, 1), key, now).as_deref(),
            Some(NO_ANIMATION)
        );
    }
    assert!(animations.of(buffer).is_none());
}

#[test]
fn frames_that_come_late_add_up_and_past_2_s_stop_it() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 100);
    change(&mut animations, buffer, 100, ImageChange::Animate, now);
    let mut stopped_after = None;
    for frame in 0..100 {
        let Some(due) = animations.due() else { break };
        // Each tick comes 300 ms late: the sum nears 3 s, past 2 s after some frames.
        let (_, stopped) = animations.tick(due + ms(300));
        if stopped {
            stopped_after = Some(frame);
            break;
        }
        animations.showed(due + ms(300), |_, _| Some(10));
    }
    assert_eq!(stopped_after, Some(10));
    assert!(!animations.of(buffer).unwrap().playing());
}

#[test]
fn an_animation_no_window_shows_stops_and_one_whose_buffer_is_gone_is_forgotten() {
    let (buffer, now) = (buffer(), Instant::now());
    let mut animations = animations(buffer, 3);
    change(&mut animations, buffer, 3, ImageChange::Animate, now);
    animations.keep(|_| true, |_| true);
    assert!(animations.of(buffer).unwrap().playing());
    animations.keep(|_| true, |_| false);
    assert!(!animations.of(buffer).unwrap().playing());
    animations.keep(|_| false, |_| false);
    assert!(animations.of(buffer).is_none());
}
