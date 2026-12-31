//! Which values stand behind which lines.
//!
//! Must not depend on: the app, or a debugger.

use super::*;

const FILE: &str = "/p/shop.cpp";

fn local<'a>(name: &'a str, value: &'a str, declared: i64) -> Local<'a> {
    Local {
        name,
        value,
        changed: false,
        declared: Some(declared),
    }
}

/// What shows behind the lines of a call at `row` that names `names`, of variables with their declaring rows,
/// as `row: name=value`.
fn behind(all: &[(&str, &str, u32)], row: usize, names: &[&str]) -> Vec<String> {
    let mut behind = Behind::default();
    let locals: Vec<_> = (all.iter().zip(1..))
        .map(|((name, value, _), of)| local(name, value, of))
        .collect();
    assert_eq!(behind.ask(&locals).len(), all.len());
    for ((.., row), of) in all.iter().zip(1..) {
        assert!(behind.waits());
        let place = Place {
            path: FILE.into(),
            row: *row,
        };
        behind.told(of, Some(place));
    }
    assert!(!behind.waits());
    let source = Path::new(FILE);
    said(&behind.rows(&locals, At { source, row }, names))
}

fn said(rows: &[(usize, Vec<LineValue>)]) -> Vec<String> {
    let of = |value: &LineValue| format!("{}={}", value.name, value.value);
    (rows.iter())
        .map(|(row, values)| {
            let values: Vec<_> = values.iter().map(of).collect();
            format!("{row}: {}", values.join(" "))
        })
        .collect()
}

#[test]
fn a_value_stands_at_its_declaring_line_and_at_the_line_that_names_it() {
    let all = [("items", "size=3", 0), ("rate", "10", 0), ("sum", "240", 1)];
    assert_eq!(
        behind(&all, 4, &["sum", "rate", "other"]),
        [
            "0: items=size=3 rate=10",
            "1: sum=240",
            "4: sum=240 rate=10"
        ]
    );
}

#[test]
fn a_name_is_the_one_declared_last_above_and_one_not_set_yet_is_none() {
    let all = [
        ("part @ shop.cpp:2", "7", 1),
        ("part @ shop.cpp:4", "9", 3),
        ("part @ shop.cpp:9", "32767", 8),
    ];
    assert_eq!(
        behind(&all, 5, &["part"]),
        ["1: part=7", "3: part=9", "5: part=9"]
    );
    // On the line that declares the inner one, the outer one is what is set.
    assert_eq!(behind(&all, 3, &["part"]), ["1: part=7", "3: part=7"]);
    assert_eq!(behind(&all, 1, &["part"]), Vec::<String>::new());
}

#[test]
fn a_value_with_no_text_of_its_own_and_a_name_of_no_code_are_left_out() {
    let all = [
        ("item", "0x16fdff0a8", 0),
        ("shape", "0x16fdff0a8 Circle(1)", 0),
        ("cart", "shop::Cart @ 0x000000016fdff500", 0),
        ("empty", "", 0),
        ("text", "\"a @ 0x\"", 0),
        ("(Return Value)", "3", 0),
        ("<null> @ function.rs:250", "4", 0),
        ("1a", "5", 0),
    ];
    assert_eq!(
        behind(&all, 2, &["item", "cart"]),
        ["0: shape=Circle(1) text=\"a @ 0x\""]
    );
}

#[test]
fn a_line_of_another_file_or_not_known_shows_nothing() {
    let mut behind = Behind::default();
    let mut locals = [local("a", "1", 1), local("b", "2", 2), local("c", "3", 3)];
    locals[2].declared = None;
    assert_eq!(behind.ask(&locals).len(), 2);
    assert_eq!(behind.ask(&locals), [], "each is asked for once");
    let other = Place {
        path: "/p/other.h".into(),
        row: 0,
    };
    behind.told(1, Some(other));
    behind.told(2, None);
    // Of a stop before.
    behind.told(9, None);
    assert!(!behind.waits());
    let at = At {
        source: Path::new(FILE),
        row: 5,
    };
    assert_eq!(behind.rows(&locals, at, &["a", "b", "c"]), []);
    behind.stopped();
    assert_eq!(behind.ask(&locals).len(), 2, "a new stop, new numbers");
}

#[test]
fn no_more_lines_are_asked_for_at_once_than_leave_room_for_other_questions() {
    let locals: Vec<_> = (1..=100).map(|of| local("a", "1", of)).collect();
    let mut behind = Behind::default();
    assert_eq!(behind.ask(&locals).len(), MAX_ASKED);
    assert_eq!(behind.ask(&locals).len(), MAX_ASKED);
    assert_eq!(behind.ask(&locals).len(), 100 - 2 * MAX_ASKED);
}

#[test]
fn what_is_shown_counts_only_its_changes() {
    let mut behind = Behind::default();
    let rows = Rows {
        path: FILE.into(),
        rows: Vec::new(),
    };
    behind.show(None);
    assert_eq!(behind.shown(), (None, 0));
    behind.show(Some(rows.clone()));
    behind.show(Some(rows.clone()));
    assert_eq!(behind.shown(), (Some(&rows), 1));
    // Its file is closed: nothing shows until it is open, or the program stands anew.
    behind.wait_for_file(FILE.into());
    assert_eq!(
        (behind.shown(), behind.opens()),
        ((None, 2), Some(Path::new(FILE)))
    );
    behind.show(Some(rows.clone()));
    assert_eq!(behind.opens(), None);
    behind.wait_for_file(FILE.into());
    behind.stopped();
    assert_eq!(behind.opens(), None);
}

#[test]
fn the_names_of_a_line_are_its_variables_alone() {
    for (line, wanted) in [
        ("sum += part;", &["sum", "part"][..]),
        ("a = a + 1", &["a"]),
        ("cart.price * item->count + shop::RATE", &["cart", "item"]),
        ("total(cart) + print!(x) + a != b", &["cart", "x", "a", "b"]),
        ("for i in 0..len {", &["for", "i", "in", "len"]),
        ("cart . price", &["cart"]),
        ("値 = 2", &["値"]),
        ("", &[]),
    ] {
        assert_eq!(names(line, |_| true), wanted, "{line}");
    }
    let line = "a // b";
    assert_eq!(names(line, |at| at < 2), ["a"]);
}
