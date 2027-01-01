//! Tests of what an agent's act names and does: which elements count, the finger's way in a scroll, and
//! what the log is told. The person who comes first, the window and each end are the flows'.
//!
//! Must not depend on: the app, a thread or a helper.

use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_device::client::Things;
use oso_device::message::{Kind, Name, Named, Point};

use super::super::touch::STIRS;
use super::super::which::{AvdId, DeviceId, Udid};
use super::kept::{COUNTS, NO_SUCH};
use super::scroll::STEPS;
use super::*;
use crate::channel::protocol::device::{Way, parse_act};

fn place(from: (u16, u16), to: (u16, u16)) -> Place {
    let at = |(x, y)| Point { x, y };
    Place::new(at(from), at(to), false).unwrap()
}

fn kept(at: Instant) -> Kept {
    let named = |kind, name| Named {
        place: place((0, 0), (999, 999)),
        kind,
        name: Name::new(name),
        on: None,
        chosen: false,
        disabled: false,
    };
    let things = Things {
        all: vec![named(Kind::Button, "Buy"), named(Kind::Field, "Mail")],
        whole: true,
        moved: false,
    };
    Kept::new("ab12".into(), (4, 9), at, &things)
}

fn on(look: &str, element: u16) -> On {
    On {
        look: look.into(),
        element,
    }
}

#[test]
fn an_element_counts_by_its_look_and_number_for_a_minute() {
    let now = Instant::now();
    let kept = kept(now);
    let field = kept.thing(&on("ab12", 2), now).unwrap();
    assert_eq!((field.run, field.look, field.at), (4, 9, 1));
    assert_eq!(field.kind, Kind::Field);
    assert_eq!(kept.thing(&on("ab13", 1), now), Err(OLD), "another look");
    for element in [0, 3, u16::MAX] {
        assert_eq!(kept.thing(&on("ab12", element), now), Err(NO_SUCH));
    }
    let just_before = COUNTS.saturating_sub(Duration::from_millis(1));
    assert!(kept.thing(&on("ab12", 1), now + just_before).is_ok());
    assert_eq!(kept.thing(&on("ab12", 1), now + COUNTS), Err(OLD));
}

#[test]
fn the_log_and_the_answer_have_the_kind_and_never_the_name() {
    let now = Instant::now();
    let buy = kept(now).thing(&on("ab12", 1), now).unwrap();
    let mail = kept(now).thing(&on("ab12", 2), now).unwrap();
    for (doing, says) in [
        (Doing::Tap(buy), "tapped: button"),
        (Doing::Type(mail), "typed: field"),
        (Doing::Scroll(Way::Down, None), "scrolled down: screen"),
        (Doing::Scroll(Way::Left, Some(buy)), "scrolled left: button"),
        (Doing::Press(Button::Home), "pressed home"),
        (Doing::Press(Button::Back), "pressed back"),
        (Doing::Press(Button::Recents), "pressed recents"),
    ] {
        assert_eq!(doing.done(), says);
    }
    assert!(
        !format!("{:?}", kept(now)).contains("Buy"),
        "nor is it kept"
    );
}

fn simulator() -> DeviceId {
    DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap())
}

fn emulator() -> DeviceId {
    DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap())
}

#[test]
fn each_kind_of_device_does_what_it_has_and_refuses_the_rest() {
    let act = |params: serde_json::Value| parse_act(params.as_object().unwrap()).unwrap();
    let (look, element) = ("ab12", 1);
    let everywhere = [
        json!({ "act": "home" }),
        json!({ "act": "scroll", "direction": "down" }),
    ];
    let of_an_element = [
        json!({ "act": "tap", "look": look, "element": element }),
        json!({ "act": "type", "look": look, "element": element, "text": "a" }),
        json!({ "act": "scroll", "direction": "up", "look": look, "element": element }),
    ];
    let buttons = [json!({ "act": "back" }), json!({ "act": "recents" })];
    let refused = |id: &DeviceId, acts: &[serde_json::Value]| -> Vec<bool> {
        let lacks = |params: &serde_json::Value| doing::lacks(id, &act(params.clone())).is_some();
        acts.iter().map(lacks).collect()
    };
    for (id, elements, android) in [(simulator(), false, false), (emulator(), true, true)] {
        assert_eq!(refused(&id, &everywhere), [false; 2], "{id:?}");
        assert_eq!(refused(&id, &of_an_element), [elements; 3], "{id:?}");
        assert_eq!(refused(&id, &buttons), [!android; 2], "{id:?}");
    }
}

fn target() -> Target {
    target_on(simulator())
}

fn target_on(id: DeviceId) -> Target {
    let editor = Editor::default();
    Target {
        id,
        run: 1,
        shape: (400, 800),
        buffer: editor.tiled().0.buffer(),
        window: editor.tiled().0.id(),
    }
}

/// What goes to the device for a scroll until its finger is up again, and when after its begin. Each
/// wake comes `late`.
fn scrolled_late(way: Way, place: Option<Place>, late: Duration) -> Vec<(Duration, Sent)> {
    scrolled_on(target(), (way, place), late)
}

fn scrolled_on(
    target: Target,
    (way, place): (Way, Option<Place>),
    late: Duration,
) -> Vec<(Duration, Sent)> {
    let (began, mut sent) = (Instant::now(), Vec::new());
    let send = &mut |its| sent.push((Duration::ZERO, its));
    let Some(mut scroll) = Scroll::begins(target, (way, place), began, send) else {
        return sent;
    };
    let mut now = began;
    while let Some(at) = scroll.wakes() {
        assert!(at > now, "it comes to its end");
        now = at + late;
        scroll.goes_on(now, &mut |its| sent.push((now - began, its)));
    }
    assert!(scroll.is_over(), "nothing is due and its finger is up");
    sent
}

fn scrolled(way: Way, place: Option<Place>) -> Vec<Sent> {
    let sent = scrolled_late(way, place, Duration::ZERO);
    sent.into_iter().map(|(_, its)| its).collect()
}

fn parts(sent: &Sent) -> (f64, f64) {
    let part = |of: u16| f64::from(of) / f64::from(u16::MAX);
    (part(sent.at.x), part(sent.at.y))
}

#[test]
fn a_scroll_is_one_finger_that_goes_half_the_side_the_other_way() {
    for (way, x, y) in [
        (Way::Down, 0.0, -0.5),
        (Way::Up, 0.0, 0.5),
        (Way::Right, -0.5, 0.0),
        (Way::Left, 0.5, 0.0),
    ] {
        let sent = scrolled(way, None);
        let fingers = |finger| sent.iter().filter(|its| its.finger == finger).count();
        assert_eq!((fingers(Finger::Down), fingers(Finger::Up)), (1, 1));
        assert_eq!(sent.first().unwrap().finger, Finger::Down);
        assert_eq!(sent.last().unwrap().finger, Finger::Up);
        let (from, to) = (parts(&sent[0]), parts(sent.last().unwrap()));
        assert!((to.0 - from.0 - x).abs() < 0.01, "{way:?}: {from:?} {to:?}");
        assert!((to.1 - from.1 - y).abs() < 0.01, "{way:?}: {from:?} {to:?}");
        // Its middle is the screen's.
        assert!((f64::midpoint(from.0, to.0) - 0.5).abs() < 0.01);
        assert!((f64::midpoint(from.1, to.1) - 0.5).abs() < 0.01);
    }
}

#[test]
fn a_scroll_of_an_element_stays_in_it_and_a_small_one_is_never_a_tap() {
    let list = place((6554, 32768), (58982, 58982));
    let sent = scrolled(Way::Down, Some(list));
    for its in &sent {
        let (x, y) = parts(its);
        assert!(
            (0.1..=0.9).contains(&x) && (0.5..=0.9).contains(&y),
            "{x} {y}"
        );
    }
    let small = place((6554, 32768), (8000, 33000));
    assert!(scrolled(Way::Down, Some(small)).is_empty());
}

#[test]
fn a_scroll_goes_in_even_steps_and_rests_before_its_finger_comes_up() {
    // A wake that is late by three steps makes it slower, and no step longer.
    for late in [Duration::ZERO, STIRS * 3] {
        let sent = scrolled_late(Way::Down, None, late);
        let steps = STEPS as usize;
        let ys: Vec<f64> = sent.iter().map(|(_, its)| parts(its).1).collect();
        assert_eq!(
            (sent[0].0, sent[0].1.finger),
            (Duration::ZERO, Finger::Down)
        );
        for at in 1..=steps {
            assert_eq!(sent[at].1.finger, Finger::Moves);
            let nth = u32::try_from(at).unwrap();
            assert_eq!(sent[at].0, (STIRS + late) * nth);
            let step = ys[at - 1] - ys[at];
            assert!(
                (step - 0.5 / f64::from(STEPS)).abs() < 0.0001,
                "{at}: {step}"
            );
        }
        // Then it moves by a hair alone, for 0.1 s at least, and comes up where its way ended.
        assert!((ys[steps] - 0.25).abs() < 0.0001);
        let (last, up) = (sent[steps].0, sent.last().unwrap());
        assert!(
            up.0 >= last + Duration::from_millis(100),
            "{:?}",
            up.0 - last
        );
        assert_eq!((up.1.finger, up.1.at), (Finger::Up, sent[steps].1.at));
        let rest = &sent[steps + 1..sent.len() - 1];
        assert!(!rest.is_empty());
        for (_, its) in rest {
            assert_eq!(its.finger, Finger::Moves);
            assert!((parts(its).1 - 0.25).abs() < 0.003);
        }
    }
}

#[test]
fn on_an_android_device_the_finger_rests_still_and_comes_up_by_itself() {
    for late in [Duration::ZERO, STIRS * 3] {
        let sent = scrolled_on(target_on(emulator()), (Way::Down, None), late);
        let steps = STEPS as usize;
        // Its down, the steps and its up: nothing else wakes it, and nothing moves meanwhile.
        assert_eq!(sent.len(), steps + 2);
        let (last, up) = (&sent[steps], &sent[steps + 1]);
        assert_eq!((up.1.finger, up.1.at), (Finger::Up, last.1.at));
        assert_eq!(up.0 - last.0, Duration::from_millis(100) + late);
    }
}

#[test]
fn a_scroll_at_the_screen_s_edge_begins_in_its_element_and_away_from_the_edge() {
    let part = |of: f64| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "below 1"
        )]
        let part = (of * f64::from(u16::MAX)) as u16;
        part
    };
    // The lowest fifth of the screen: half of it still fits above the edge.
    let low = place((part(0.1), part(0.8)), (part(0.9), u16::MAX));
    for (way, from, to) in [(Way::Down, 0.92, 0.82), (Way::Up, 0.82, 0.92)] {
        let sent = scrolled(way, Some(low));
        let (first, last) = (parts(&sent[0]), parts(sent.last().unwrap()));
        assert!((first.1 - from).abs() < 0.001, "{way:?} {first:?}");
        assert!((last.1 - to).abs() < 0.001, "{way:?} {last:?}");
    }
    // All of it is where a drag goes home.
    let lowest = place((part(0.1), part(0.95)), (part(0.9), u16::MAX));
    assert!(scrolled(Way::Down, Some(lowest)).is_empty());
    // A narrow list at the side is scrolled in itself.
    let side = place((part(0.96), part(0.2)), (u16::MAX, part(0.8)));
    let sent = scrolled(Way::Down, Some(side));
    assert!(!sent.is_empty() && sent.iter().all(|its| parts(its).0 > 0.96));
}

#[test]
fn a_scroll_cut_short_comes_up_where_it_was_and_does_nothing_more() {
    let (now, mut sent) = (Instant::now(), Vec::new());
    let mut send = |its| sent.push(its);
    let mut scroll = Scroll::begins(target(), (Way::Down, None), now, &mut send).unwrap();
    scroll.goes_on(now + STIRS, &mut send);
    scroll.lifts(&mut send);
    assert!(scroll.is_over());
    assert_eq!(scroll.wakes(), None);
    scroll.goes_on(now + STIRS * 9, &mut send);
    scroll.lifts(&mut send);
    let fingers: Vec<Finger> = sent.iter().map(|its| its.finger).collect();
    assert_eq!(fingers, [Finger::Down, Finger::Moves, Finger::Up]);
    assert_eq!(sent[1].at, sent[2].at);
}

#[test]
fn an_act_that_waits_wakes_when_the_person_s_touch_is_over_or_it_waited_long_enough() {
    let (now, editor) = (Instant::now(), Editor::default());
    let buffer = editor.tiled().0.buffer();
    let mut acts = Acts::default();
    assert_eq!(acts.wakes(), None);
    let (reply, _answers) = std::sync::mpsc::channel();
    acts.open.push(Acting {
        number: 1,
        buffer,
        doing: Doing::Press(Button::Home),
        text: None,
        since: now,
        stage: Stage::Waits,
        reply,
    });
    assert_eq!(acts.wakes(), Some(now + WAITS));
    let touched = now + Duration::from_millis(1);
    acts.touched = Some((buffer, touched));
    assert_eq!(acts.wakes(), Some(touched + AFTER_TOUCH));
}

#[test]
fn an_act_that_was_sent_waits_a_second_for_the_helper_s_word_and_no_longer_for_the_person() {
    let (now, editor) = (Instant::now(), Editor::default());
    let buffer = editor.tiled().0.buffer();
    let mut acts = Acts::default();
    let (reply, _answers) = std::sync::mpsc::channel();
    acts.open.push(Acting {
        number: 1,
        buffer,
        doing: Doing::Press(Button::Home),
        text: None,
        since: now - WAITS,
        stage: Stage::Hands(now + HANDS),
        reply,
    });
    acts.touched = Some((buffer, now));
    assert_eq!(acts.wakes(), Some(now + HANDS));
    // So the person's touch neither ends it nor lifts anything.
    assert!(!acts.open[0].stage.is_under_way());
}

#[test]
fn a_text_becomes_the_keys_of_a_us_keyboard_with_return_last() {
    let act = |text: &str, enter: bool| {
        let params = json!({
            "act": "type", "look": "ab12", "element": 2, "text": text, "enter": enter,
        });
        parse_act(params.as_object().unwrap()).unwrap()
    };
    let codes = |text, enter| {
        let keys = typing::text_of(&act(text, enter)).unwrap().0;
        let code = |key: &oso_device::message::Typed| (key.code(), key.held().collect::<Vec<_>>());
        keys.iter().map(code).collect::<Vec<_>>()
    };
    let shift = || vec![0xe1];
    assert_eq!(
        codes("aA1!", false),
        [(4, vec![]), (4, shift()), (30, vec![]), (30, shift())]
    );
    assert_eq!(codes(" ", true), [(44, vec![]), (40, vec![])]);
    // Each character the channel takes has its key: none is left out.
    let all: String = (' '..='~').collect();
    assert_eq!(codes(&all, true).len(), 96);
    assert!(typing::text_of(&Act::Home).is_none());
}

#[test]
fn only_a_field_takes_a_text_and_its_look_is_kept_until_the_end_of_it() {
    let now = Instant::now();
    let mut kept = kept(now);
    let thing = |kept: &Kept, at| kept.thing(&on("ab12", at), now).unwrap();
    assert!(typing::field(thing(&kept, 2)).is_ok());
    assert!(typing::field(thing(&kept, 1)).is_err());
    let until = now + COUNTS + Duration::from_secs(9);
    kept.types(Some(until));
    assert_eq!(kept.ends(), until);
    // Another act takes nothing of it after its minute.
    assert_eq!(kept.thing(&on("ab12", 2), now + COUNTS), Err(OLD));
    kept.types(None);
    assert_eq!(kept.ends(), now + COUNTS);
}
