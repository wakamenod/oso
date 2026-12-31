//! Which values are looked at as they open, and what becomes of the look.
//!
//! Must not depend on: the app, or a debugger.

use oso_dap::answer::{Scope, Variable, Variables};

use super::super::Of;
use super::*;

/// The program stands in `total`, with variables by name, text, parts and path.
fn stop(values: &mut Values, all: &[(&str, &str, i64, &str)]) -> Vec<Ask> {
    values.stopped();
    let of = Of {
        name: "total".into(),
        thread: Some(1),
        depth: Some(2),
    };
    values.look_at(of, 7);
    let locals = Scope {
        name: "Locals".into(),
        holds: Some(1),
        slow: false,
    };
    assert_eq!(values.scopes(7, Ok(vec![locals])), [ask(1)]);
    values.parts(ask(1), told(all))
}

fn told(all: &[(&str, &str, i64, &str)]) -> Result<Variables, String> {
    let variables = (all.iter())
        .map(|(name, value, holds, path)| Variable {
            name: (*name).into(),
            value: (*value).into(),
            kind: None,
            holds: Some(*holds),
            declared: None,
            path: Some((*path).into()),
        })
        .collect();
    Ok(Variables {
        variables,
        cut: false,
    })
}

fn ask(of: i64) -> Ask {
    Ask { of, from: 0 }
}

fn text(text: &str) -> Expression {
    Expression::new(text).unwrap()
}

/// The number of the value named `name` in what is shown.
fn at(values: &Values, name: &str) -> usize {
    let nodes = &values.shown.as_ref().unwrap().nodes;
    nodes.iter().position(|node| node.name == name).unwrap()
}

/// The texts of the looks to ask for.
fn looks(values: &mut Values) -> Vec<String> {
    let of = |order| match order {
        Order::Evaluate {
            frame: 7,
            text,
            how: How::Look,
        } => text.as_str().to_owned(),
        other => panic!("{other:?}"),
    };
    values.take_looks().into_iter().map(of).collect()
}

#[test]
fn a_list_is_known_by_the_count_of_its_items_alone() {
    for list in [
        "size=3",
        "size=3  [1, 2, 3]",
        "3 values",
        "1 value",
        "1 key/value pair",
        "0x0000000100004108 @\"2 elements\"",
        "0x0000000100004120 12 key/value pairs",
    ] {
        assert!(counts_items(list), "{list}");
    }
    for other in [
        "",
        "size=0",
        "0 values",
        "size=",
        "size=x",
        "\"size=3\"",
        "\"3 values\"",
        "not known",
        "3",
        "3 apples",
        "some 3",
        "0x0000000100004108",
        "0x16fdff0a8 @\"tea 2\"",
        "Some(size=3)",
    ] {
        assert!(!counts_items(other), "{other}");
    }
}

#[test]
fn a_list_opens_to_the_parts_of_a_look_and_another_value_as_it_is() {
    let mut values = Values::default();
    stop(
        &mut values,
        &[("list", "size=2", 5, "list"), ("cart", "", 6, "cart")],
    );
    let list = at(&values, "list");
    assert_eq!(values.turn(list), Ok(None));
    assert_eq!(looks(&mut values), ["list"]);
    assert_eq!(looks(&mut values), [""; 0], "once");
    assert_eq!(values.turn(list), Ok(None), "it is asked for already");
    assert_eq!(looks(&mut values), [""; 0]);
    assert!(!values.waits_for_look(8, &text("list")), "another call");
    assert!(values.waits_for_look(7, &text("list")));
    assert_eq!(values.looked(7, &text("list"), Some(50)), Some(ask(50)));
    // An item that is a list itself has its parts from the look before.
    let items = told(&[
        ("[0]", "size=1", 51, "list[0]"),
        ("[1]", "2", 52, "list[1]"),
    ]);
    assert_eq!(values.parts(ask(50), items), []);
    let item = at(&values, "[0]");
    assert_eq!(values.turn(item), Ok(Some(ask(51))));
    let cart = at(&values, "cart");
    assert_eq!(values.turn(cart), Ok(Some(ask(6))));
    values.parts(ask(6), told(&[("items", "3 values", 60, "cart.items")]));
    let items = at(&values, "items");
    assert_eq!(values.turn(items), Ok(None));
    assert_eq!(looks(&mut values), ["cart.items"]);

    // What was open is looked at again at the next stop.
    let asks = stop(
        &mut values,
        &[("list", "size=2", 5, "list"), ("cart", "", 6, "cart")],
    );
    assert_eq!(asks, [ask(6)]);
    assert_eq!(looks(&mut values), ["list"]);
}

#[test]
fn a_look_that_gives_nothing_leaves_the_parts_as_they_were() {
    let mut values = Values::default();
    stop(&mut values, &[("list", "size=2", 5, "list")]);
    let list = at(&values, "list");
    assert_eq!(values.turn(list), Ok(None));
    assert_eq!(values.looked(7, &text("list"), None), Some(ask(5)));
    values.parts(ask(5), Err("no".into()));
    // Tried again, it is not looked at any more.
    assert_eq!(values.turn(list), Ok(Some(ask(5))));
    assert_eq!(values.looked(7, &text("list"), Some(9)), None);
}

#[test]
fn a_name_that_is_there_twice_is_not_looked_at_nor_what_is_in_it() {
    let mut values = Values::default();
    let all = [
        ("list @ a.cpp:3", "size=2", 5, "list"),
        ("list @ a.cpp:9", "size=2", 6, "list"),
        ("cart @ a.cpp:4", "", 7, "cart"),
    ];
    stop(&mut values, &all);
    let list = at(&values, "list @ a.cpp:3");
    assert_eq!(values.turn(list), Ok(Some(ask(5))));
    let cart = at(&values, "cart @ a.cpp:4");
    assert_eq!(values.turn(cart), Ok(Some(ask(7))));
    values.parts(ask(7), told(&[("items", "3 values", 60, "cart.items")]));
    let items = at(&values, "items");
    assert_eq!(values.turn(items), Ok(Some(ask(60))));
    assert_eq!(looks(&mut values), [""; 0]);
}
