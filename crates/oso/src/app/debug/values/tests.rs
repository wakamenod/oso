//! The variables' rows, what is asked for, and what is remembered from stop to stop.
//!
//! Must not depend on: a debugger or an editor.

use super::*;

fn of(name: &str) -> Of {
    Of {
        name: name.into(),
        thread: Some(5),
        depth: Some(1),
    }
}

fn scope(name: &str, holds: i64, slow: bool) -> Scope {
    Scope {
        name: name.into(),
        holds: Some(holds),
        slow,
    }
}

fn told(all: &[(&str, &str, i64)]) -> Result<Variables, String> {
    let variables = (all.iter())
        .map(|(name, value, holds)| Variable {
            name: (*name).into(),
            value: (*value).into(),
            kind: Some("T".into()),
            holds: (*holds > 0).then_some(*holds),
        })
        .collect();
    Ok(Variables {
        variables,
        cut: false,
    })
}

fn ask(of: i64, from: u32) -> Ask {
    Ask { of, from }
}

/// The program stands in `total`, with these variables, whose scope is `holds`.
fn stop(values: &mut Values, holds: i64, all: &[(&str, &str, i64)]) -> Vec<Ask> {
    values.stopped();
    values.look_at(of("total"), 1);
    let scopes = vec![
        scope("Locals", holds, false),
        scope("Registers", holds + 1, true),
    ];
    assert_eq!(values.scopes(1, Ok(scopes)), [ask(holds, 0)]);
    values.parts(ask(holds, 0), told(all))
}

fn text(values: &Values) -> String {
    let mut shown = Shown::default();
    values.rows(&mut shown);
    assert_eq!(shown.rows.len(), shown.text.lines().count());
    shown.text
}

/// The number of the value on the row that has `name`.
fn at(values: &Values, name: &str) -> usize {
    let mut shown = Shown::default();
    values.rows(&mut shown);
    let row = shown.text.lines().position(|row| row.contains(name));
    match shown.rows[row.unwrap()] {
        Row::Value(at) | Row::MoreValues(at) => at,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_first_scope_shows_and_a_slow_one_waits_for_the_person() {
    let mut values = Values::default();
    assert_eq!(
        stop(&mut values, 10, &[("sum", "3", 0), ("cart", "", 20)]),
        []
    );
    assert_eq!(
        text(&values),
        "Variables  total\n  sum   3\n\u{25b8} cart  T\n\u{25b8} Registers\n"
    );
    let registers = at(&values, "Registers");
    assert_eq!(values.turn(registers), Ok(Some(ask(11, 0))));
    assert!(text(&values).ends_with("\u{25be} Registers\n    asking\u{2026}\n"));
    values.parts(ask(11, 0), Err("too slow".into()));
    assert!(text(&values).ends_with("    not known: too slow\n"));
}

#[test]
fn what_was_open_stays_open_over_a_step_and_old_values_stay_until_the_new_are_there() {
    let mut values = Values::default();
    stop(&mut values, 10, &[("sum", "0", 0), ("cart", "", 20)]);
    let cart = at(&values, "cart");
    assert_eq!(values.turn(cart), Ok(Some(ask(20, 0))));
    values.parts(ask(20, 0), told(&[("member", "true", 0)]));
    let open = text(&values);
    assert!(
        open.contains("\u{25be} cart  T\n    member  true\n"),
        "{open}"
    );

    let again = stop(&mut values, 30, &[("sum", "1200", 0), ("cart", "", 40)]);
    assert_eq!(again, [ask(40, 0)]);
    assert_eq!(text(&values), open, "the old ones");
    values.late();
    let now = text(&values);
    assert!(
        now.contains(" *sum   1200\n\u{25be} cart  T\n    asking\u{2026}\n"),
        "{now}"
    );

    // Nothing of the next stop came for a while: the old ones are dim.
    values.stopped();
    values.look_at(of("total"), 1);
    values.late();
    let mut shown = Shown::default();
    values.rows(&mut shown);
    let bright =
        |(_, face): &(_, Highlight)| !matches!(face, Highlight::SessionQuiet | Highlight::Heading);
    assert!(!shown.marks.iter().any(bright), "and dim");
    assert!(values.turn(cart).is_err());

    stop(&mut values, 50, &[("sum", "1200", 0), ("cart", "", 60)]);
    values.parts(ask(60, 0), told(&[("member", "false", 0)]));
    let now = text(&values);
    assert!(
        now.contains("  sum   1200\n\u{25be} cart  T\n    member  false\n"),
        "{now}"
    );
    // Closed, its parts are kept, and it stays closed at the next stop.
    let cart = at(&values, "cart");
    assert_eq!(values.turn(cart), Ok(None));
    assert_eq!(values.turn(cart), Ok(None));
    assert_eq!(values.turn(cart), Ok(None));
    assert_eq!(stop(&mut values, 70, &[("cart", "", 80)]), []);
}

#[test]
fn only_what_had_another_value_at_the_stop_before_is_marked() {
    let mut values = Values::default();
    stop(
        &mut values,
        10,
        &[("a", "1", 0), ("b", "1", 0), ("x", "1", 0)],
    );
    assert!(!text(&values).contains('*'));
    // One more of a name: nothing says which one is new.
    let now = [
        ("a", "2", 0),
        ("b", "1", 0),
        ("c", "1", 0),
        ("x", "5", 0),
        ("x", "6", 0),
    ];
    stop(&mut values, 20, &now);
    assert_eq!(
        text(&values),
        "Variables  total\n *a  2\n  b  1\n  c  1\n  x  5\n  x  6\n\u{25b8} Registers\n"
    );
    // The same function called from elsewhere is another call.
    values.stopped();
    let deeper = Of {
        depth: Some(2),
        ..of("total")
    };
    values.look_at(deeper, 1);
    values.scopes(1, Ok(vec![scope("Locals", 30, false)]));
    values.parts(ask(30, 0), told(&[("a", "9", 0)]));
    assert!(!text(&values).contains('*'));
}

#[test]
fn a_caller_s_values_are_not_shown_as_another_s_and_looking_back_marks_the_same() {
    // The debugger numbers the scopes alike in each call.
    let mut values = Values::default();
    stop(&mut values, 10, &[("a", "1", 0)]);
    stop(&mut values, 10, &[("a", "2", 0)]);
    let marked = text(&values);
    assert!(marked.contains(" *a  2"));
    values.look_at(of("main"), 2);
    assert_eq!(text(&values), marked, "named, until the others are there");
    // An answer for the call looked at before.
    assert_eq!(values.scopes(1, Ok(vec![scope("Locals", 10, false)])), []);
    assert_eq!(values.parts(ask(10, 0), told(&[("a", "7", 0)])), []);
    assert_eq!(text(&values), marked);
    values.scopes(2, Err("gone".into()));
    assert_eq!(text(&values), "Variables  main\n  not known: gone\n");
    values.look_at(of("total"), 1);
    let scopes = vec![scope("Locals", 10, false), scope("Registers", 11, true)];
    values.scopes(1, Ok(scopes));
    values.parts(ask(10, 0), told(&[("a", "2", 0)]));
    assert_eq!(text(&values), marked);
}

#[test]
fn a_change_inside_an_open_value_is_marked_and_the_mark_is_next_to_the_name() {
    let mut values = Values::default();
    stop(&mut values, 10, &[("cart", "", 20)]);
    let cart = at(&values, "cart");
    values.turn(cart).unwrap();
    values.parts(
        ask(20, 0),
        told(&[("items", "2 items", 30), ("member", "true", 0)]),
    );
    assert_eq!(stop(&mut values, 10, &[("cart", "", 20)]), [ask(20, 0)]);
    values.parts(
        ask(20, 0),
        told(&[("items", "3 items", 30), ("member", "false", 0)]),
    );
    let now = text(&values);
    assert!(
        now.contains("\u{25be} cart  T\n  \u{25b8}*items   3 items\n"),
        "{now}"
    );
    assert!(now.contains("\n   *member  false\n"), "{now}");
}

#[test]
fn a_long_level_comes_in_parts_each_once_up_to_a_bound() {
    let mut values = Values::default();
    let names: Vec<String> = (0..100).map(|n| format!("[{n}]")).collect();
    let part: Vec<_> = names.iter().map(|name| (name.as_str(), "0", 0)).collect();
    stop(&mut values, 10, &part);
    let more = at(&values, "more");
    assert_eq!(values.more(more), Some(ask(10, 100)));
    assert_eq!(values.more(more), None, "it is asked for");
    values.parts(ask(10, 100), told(&part));
    values.parts(ask(10, 100), told(&part));
    assert_eq!(text(&values).lines().count(), 203);
    let mut from = 200;
    while let Some(next) = values.more(more) {
        assert_eq!(next, ask(10, from));
        values.parts(next, told(&part));
        from += 100;
    }
    assert!(text(&values).lines().count() <= MAX_VALUES + 1);
}

#[test]
fn a_late_answer_of_an_earlier_stop_changes_nothing() {
    let mut values = Values::default();
    stop(&mut values, 10, &[("cart", "", 20)]);
    let cart = at(&values, "cart");
    values.turn(cart).unwrap();
    stop(&mut values, 30, &[("sum", "1", 0)]);
    let now = text(&values);
    assert_eq!(values.parts(ask(20, 0), told(&[("late", "1", 0)])), []);
    assert_eq!(text(&values), now);
    values.none();
    assert_eq!(text(&values), "");
}

#[test]
fn a_step_refused_makes_the_values_true_again_unless_some_were_on_their_way() {
    let dim = |values: &Values| {
        let mut shown = Shown::default();
        values.rows(&mut shown);
        !(shown.marks.iter()).any(|(_, face)| *face == Highlight::Constant)
    };
    let mut values = Values::default();
    stop(&mut values, 10, &[("sum", "1", 0), ("cart", "", 20)]);
    values.fade();
    assert!(dim(&values));
    assert!(values.stay());
    assert!(!dim(&values));

    let cart = at(&values, "cart");
    values.turn(cart).unwrap();
    values.fade();
    assert!(!values.stay(), "the parts were let go");
    values.look_at(of("total"), 1);
    assert!(!values.stay());
    assert_eq!(
        values.scopes(1, Ok(vec![scope("Locals", 10, false)])),
        [ask(10, 0)]
    );
    let cart = told(&[("sum", "1", 0), ("cart", "", 20)]);
    assert_eq!(values.parts(ask(10, 0), cart), [ask(20, 0)]);
    values.parts(ask(20, 0), told(&[("member", "true", 0)]));
    assert!(!dim(&values) && values.stay());
}
