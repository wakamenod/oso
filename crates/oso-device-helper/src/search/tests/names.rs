//! A look with names (ADR 0357, step 7) over the made-up screen: what is told, and that no value of a
//! field is.
//!
//! Must not depend on: a framework of Apple's, or the time of the day.

use std::time::Duration;

use oso_device::message::Kind;

use super::super::names::names;
use super::{Element, FIRST, Fault, Id, MadeUp, button, id, role, subrole, thing, traits};

fn secure(sides: [f64; 4]) -> Element {
    let mut field = thing(role::TEXT_FIELD, sides);
    field.subrole = subrole::SECURE_TEXT_FIELD;
    field
}

fn text(sides: [f64; 4]) -> Element {
    let mut text = thing(18, sides);
    text.traits = traits::TEXT;
    text
}

fn field(sides: [f64; 4]) -> Element {
    thing(role::TEXT_FIELD, sides)
}

/// `it` with the things of these numbers in it.
fn with_in(mut it: Element, children: &[u64]) -> Element {
    it.children = children.iter().copied().map(id).collect();
    it
}

/// The things of a screen, numbered from 1, each with its name and its value.
fn screen(things: Vec<(Element, &'static str, &'static str)>) -> MadeUp {
    let words = (1..).zip(&things).map(|(at, it)| (id(at), it.1, it.2));
    let words = words.collect();
    let mut app = MadeUp::new(things.into_iter().map(|it| it.0).collect());
    app.words = words;
    app
}

/// The kind and the name of each thing told.
fn told(app: &mut MadeUp) -> Vec<(Kind, String)> {
    let names = names(app, &|| false).unwrap();
    assert!(names.whole && !names.moved);
    let its = names.all.into_iter();
    its.map(|it| (it.kind, it.name.as_str().to_owned()))
        .collect()
}

fn are(all: &[(Kind, &str)]) -> Vec<(Kind, String)> {
    all.iter()
        .map(|(kind, name)| (*kind, (*name).to_owned()))
        .collect()
}

#[test]
fn all_that_has_a_name_is_told_from_the_top_down_and_the_keyboard_is_not() {
    let with = |mut it: Element, change: fn(&mut Element)| {
        change(&mut it);
        it
    };
    let at = |row: f64| [10.0, row * 50.0, 200.0, 40.0];
    let plain = |row: f64| thing(4, at(row));
    let mut app = screen(vec![
        (text(at(8.0)), "Total", ""),
        (button(10.0, 0.0), "Pay", "a value"),
        (
            with(button(10.0, 50.0), |it| it.enabled = false),
            "Later",
            "",
        ),
        (
            with(plain(2.0), |it| it.subrole = subrole::SWITCH),
            "Wi-Fi",
            "1",
        ),
        (
            with(plain(3.0), |it| it.subrole = subrole::SWITCH),
            "Sound",
            "loud",
        ),
        (
            with(plain(4.0), |it| {
                (it.subrole, it.traits) = (subrole::TAB_BUTTON, traits::CHOSEN);
            }),
            "Home",
            "",
        ),
        (
            with(plain(5.0), |it| it.traits = traits::PICTURE),
            "A cat",
            "",
        ),
        (with(plain(6.0), |it| it.traits = traits::LINK), "Terms", ""),
        (thing(role::SLIDER, at(7.0)), "Volume", "40%"),
        (text(at(9.0)), "", ""),
        (plain(10.0), "", ""),
        (
            with(plain(11.0), |it| it.traits = traits::KEYBOARD_KEY),
            "q",
            "",
        ),
        (text([10.0, 700.0, 50.0, 50.0]), "Below the screen", ""),
    ]);
    let all = [
        (Kind::Button, "Pay"),
        (Kind::Button, "Later"),
        (Kind::Switch, "Wi-Fi"),
        (Kind::Switch, "Sound"),
        (Kind::Tab, "Home"),
        (Kind::Picture, "A cat"),
        (Kind::Link, "Terms"),
        (Kind::Other, "Volume"),
        (Kind::Text, "Total"),
    ];
    assert_eq!(told(&mut app), are(&all));
    let seen = names(&mut app, &|| false).unwrap().all;
    let on: Vec<_> = seen.iter().map(|it| it.on).collect();
    assert_eq!(on[..4], [None, None, Some(true), None]);
    let marks = |at: usize| (seen[at].chosen, seen[at].disabled);
    assert_eq!(
        [marks(0), marks(1), marks(4)],
        [(false, false), (false, true), (true, false)]
    );
    // Only the switches were asked for a value.
    let asked = app.said.iter().filter(|(_, value)| *value);
    assert!(asked.clone().count() > 0);
    assert!(
        asked
            .into_iter()
            .all(|(its, _)| [id(4), id(5)].contains(its))
    );
}

#[test]
fn no_name_on_or_around_a_field_holds_its_value() {
    let row = [0.0, 100.0, 320.0, 60.0];
    let at = [10.0, 110.0, 200.0, 40.0];
    let around = with_in(thing(4, row), &[2, 4]);
    let label = |name: &'static str, value: &'static str, cell: &'static str| {
        let clear = button(150.0, 110.0);
        let mut app = screen(vec![
            (around.clone(), cell, ""),
            (with_in(field(at), &[3]), name, value),
            (text([12.0, 112.0, 100.0, 30.0]), value, ""),
            (clear, "Clear", ""),
            (button(10.0, 300.0), value, ""),
        ]);
        told(&mut app)
    };
    // The text in the field goes, and what only has the same words elsewhere stays.
    let all = label("Email", "ann@example.com", "Account");
    let whole = [
        (Kind::Other, "Account"),
        (Kind::Field, "Email"),
        (Kind::Button, "Clear"),
        (Kind::Button, "ann@example.com"),
    ];
    assert_eq!(all, are(&whole));
    for (name, value, cell) in [
        (
            "ann@example.com",
            "ann@example.com",
            "Email, ann@example.com",
        ),
        (
            "Email ann@example.com",
            " ann@example.com\n",
            "ann@example.com",
        ),
        ("Code 7", "7", "Code: 7."),
    ] {
        let all = label(name, value, cell);
        let kinds: Vec<_> = all.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, [Kind::Field, Kind::Button, Kind::Button], "{name}");
        assert_eq!(all[0].1, "", "{name}");
    }
    // A letter is in most names, and says nothing there.
    assert_eq!(
        label("Name", "a", "Account")[..2],
        are(&[(Kind::Other, "Account"), (Kind::Field, "Name")])
    );
}

/// The names of a row, and of the field in it, whose value is `value`.
fn row_and_field(row: &str, name: &str, value: &str, cut: bool) -> [String; 2] {
    let leak = |text: &str| -> &'static str { Box::leak(text.to_owned().into_boxed_str()) };
    let field = field([10.0, 110.0, 200.0, 40.0]);
    let mut around = with_in(button(0.0, 100.0), &[2]);
    (around.frame.width, around.frame.height) = (320.0, 60.0);
    let mut app = screen(vec![
        (around, leak(row), ""),
        (field, leak(name), leak(value)),
    ]);
    app.cut = cut.then(|| id(2));
    let all = told(&mut app);
    [all[0].1.clone(), all[1].1.clone()]
}

#[test]
fn a_part_of_a_long_value_and_one_written_in_another_way_count_too() {
    let none = [String::new(), String::new()];
    let text = "Dear Ann,\nthe  keys are under the mat.\u{200e} ".repeat(200);
    let whole = format!("Notes, {text}");
    for name in [
        &whole,
        "Notes, Dear Ann,\u{2026}",
        "Notes, \u{2026}under the mat.",
        "NOTES, DEAR ANN, THE KEYS",
        "Notes, dear ann, the keys are",
        "Notes, De\u{200b}ar Ann, the",
    ] {
        assert_eq!(row_and_field(name, name, &text, false), none, "{name:.40}");
    }
    // Where a value was not read to its end, nobody knows what of it a name holds.
    let names = ["Notes, the end", "Notes"];
    assert_eq!(row_and_field(names[0], names[1], &text, true), none);
    // Fewer than eight characters of it are no value: many a name begins so.
    let names = ["Notes: Dear", "Dear Notes"];
    assert_eq!(row_and_field(names[0], names[1], &text, false), names);
    // All of a short one is.
    assert_eq!(row_and_field("PIN 12\u{200b}34", "", "1234", false), none);
    assert_eq!(row_and_field("At 5 Elm", "", "5\n  Elm", false), none);
    assert_eq!(row_and_field("PIN 1234", "1234", "1234", false), none);
    assert_eq!(
        row_and_field("PIN 123", "PIN", "1234", false),
        ["PIN 123", "PIN"]
    );
}

#[test]
fn a_password_field_is_never_asked_and_nothing_in_or_around_it_has_a_name() {
    let at = [10.0, 110.0, 200.0, 40.0];
    let mut app = screen(vec![
        (
            with_in(thing(4, [0.0, 100.0, 320.0, 60.0]), &[2]),
            "Password, 5 dots",
            "",
        ),
        (with_in(field(at), &[3]), "Password", "....."),
        (with_in(secure(at), &[4]), "Password", "....."),
        (text([12.0, 112.0, 100.0, 30.0]), ".....", ""),
        (button(10.0, 300.0), "Sign in", ""),
    ]);
    let all = [(Kind::PasswordField, ""), (Kind::Button, "Sign in")];
    assert_eq!(told(&mut app), are(&all));
    assert_eq!(
        app.said,
        [(id(5), false)],
        "nothing else was asked for words"
    );
}

#[test]
fn signs_that_stand_for_hidden_letters_are_told_nowhere() {
    let its = Id {
        process: 2,
        object: 1,
    };
    let dots = "\u{2022}\u{2022}\u{2022}";
    for mask in [
        dots,
        " \u{25cf} \u{25cf}\n",
        "****",
        "\u{ff0a}\u{200b}\u{30fb}",
    ] {
        // Nobody sees the field they are in: another process draws both.
        let mut app = screen(vec![(button(10.0, 10.0), mask, "")]);
        app.apart = vec![(its, text([100.0, 400.0, 60.0, 40.0]))];
        app.words.push((its, mask, ""));
        assert_eq!(told(&mut app), are(&[(Kind::Button, "")]), "{mask}");
    }
    let mut app = screen(vec![(text([10.0, 10.0, 60.0, 40.0]), "* needed", "")]);
    assert_eq!(told(&mut app), are(&[(Kind::Text, "* needed")]));
}

#[test]
fn what_is_covered_is_left_out_and_so_is_what_moved() {
    let over = thing(4, [0.0, 0.0, 320.0, 200.0]);
    let mut app = screen(vec![
        (button(10.0, 10.0), "Under", ""),
        (button(10.0, 300.0), "Free", ""),
        (over, "A sheet", ""),
    ]);
    let all = [(Kind::Other, "A sheet"), (Kind::Button, "Free")];
    assert_eq!(told(&mut app), are(&all));

    let mut app = screen(vec![
        (button(10.0, 10.0), "One", ""),
        (button(10.0, 300.0), "Two", ""),
    ]);
    let its = names(&mut app, &|| false).unwrap();
    assert_eq!(its.all.len(), 2);
    let late = app.now - app.start - Duration::from_millis(2);
    let mut app = screen(vec![
        (button(10.0, 10.0), "One", ""),
        (button(10.0, 300.0), "Two", ""),
    ]);
    app.changes = Box::new(move |all, now| {
        if now >= late {
            all[2].1.frame.x = 200.0;
        }
    });
    let its = names(&mut app, &|| false).unwrap();
    assert!(its.moved && its.all.len() == 1);
}

#[test]
fn a_part_of_another_process_is_found_by_its_points() {
    let mut app = screen(vec![(button(10.0, 10.0), "One", "")]);
    let its = Id {
        process: 2,
        object: 1,
    };
    app.apart = vec![(its, button(100.0, 400.0))];
    app.words.push((its, "Two", ""));
    assert_eq!(
        told(&mut app),
        are(&[(Kind::Button, "One"), (Kind::Button, "Two")])
    );
}

#[test]
fn a_look_ends_in_time_and_says_that_it_was_cut_short() {
    let many = || {
        let all = (0..60).map(|at| button(f64::from(at % 5) * 64.0, f64::from(at / 5) * 50.0));
        screen(all.map(|it| (it, "Name", "")).collect())
    };
    let mut app = many();
    app.takes = Duration::from_millis(20);
    let its = names(&mut app, &|| false).unwrap();
    assert!(!its.whole && !its.all.is_empty() && its.all.len() < 60);
    assert!(app.now - app.start <= FIRST);
    // One cut short on the way down tells of nothing that may hold a field it did not get to.
    let mut holds = thing(4, [0.0, 0.0, 320.0, 640.0]);
    holds.children = (2..120).map(id).collect();
    let mut all = vec![(holds, "Email, ann@example.com", "")];
    all.extend((0..118).map(|_| (button(10.0, 10.0), "Name", "")));
    let mut app = screen(all);
    app.takes = Duration::from_millis(20);
    let its = names(&mut app, &|| false).unwrap();
    assert!(!its.whole && its.all.iter().all(|it| it.kind == Kind::Button));

    let mut app = many();
    app.silent = Some(1);
    assert_eq!(names(&mut app, &|| false).err(), Some(Fault::Silent));
    assert_eq!(names(&mut many(), &|| true).err(), Some(Fault::Stopped));
}
