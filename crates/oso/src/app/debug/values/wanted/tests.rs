//! The rows of what a key asked for, from stop to stop, and the questions they lead to.
//!
//! Must not depend on: a debugger or an editor.

use super::*;

fn place(name: &str, frame: i64) -> Place {
    Place {
        of: Of {
            name: name.into(),
            thread: Some(5),
            depth: Some(1),
        },
        frame,
        rust: false,
    }
}

fn rust(frame: i64) -> Place {
    Place {
        rust: true,
        ..place("total", frame)
    }
}

fn text(text: &str) -> Expression {
    Expression::new(text).unwrap()
}

fn value(value: &str, holds: i64) -> Result<Variable, String> {
    Ok(Variable {
        name: "the debugger's".into(),
        value: value.into(),
        kind: Some("T".into()),
        holds: (holds > 0).then_some(holds),
        declared: None,
        path: None,
    })
}

/// The text that `order` asks for, with the call and the way.
fn asked(order: &Order) -> (i64, &str, How) {
    match order {
        Order::Evaluate { frame, text, how } => (*frame, text.as_str(), *how),
        other => panic!("{other:?}"),
    }
}

/// Answers `order`.
fn hear(wanted: &mut Wanted, order: &Order, told: Result<Variable, String>) -> Heard {
    let Order::Evaluate { frame, text, how } = order else {
        panic!("{order:?}");
    };
    wanted.valued((*frame, text, *how), told)
}

/// The rows, as one looks at the call `frame`.
fn rows(wanted: &Wanted, frame: i64) -> String {
    let mut shown = Shown::default();
    wanted.rows(&mut shown, Some(frame));
    assert_eq!(shown.rows.len(), shown.text.lines().count());
    shown.text
}

#[test]
fn a_look_goes_by_itself_at_each_stop_and_an_expression_never() {
    let mut wanted = Wanted::default();
    assert_eq!(rows(&wanted, 1), "");
    let here = place("total", 1);
    let (_, look) = wanted.want(text("cart"), How::Look, &here).unwrap();
    assert_eq!(asked(&look), (1, "cart", How::Look));
    assert_eq!(rows(&wanted, 1), "Asked\n  cart  asking…\n");
    assert_eq!(hear(&mut wanted, &look, value("3", 0)).done, Some(0));
    let (_, work) = wanted.want(text("n * 2"), How::WorkOut, &here).unwrap();
    assert_eq!(
        rows(&wanted, 1),
        "Asked\n  cart   3\n  n * 2  working it out…\n"
    );
    hear(&mut wanted, &work, value("8", 0));
    assert_eq!(rows(&wanted, 1), "Asked\n  cart   3\n  n * 2  8\n");

    wanted.stopped();
    let next = wanted.look_at(&place("total", 2));
    assert_eq!(next.len(), 1, "the look alone");
    assert_eq!(asked(&next[0]), (2, "cart", How::Look));
    hear(&mut wanted, &next[0], value("4", 0));
    assert_eq!(
        rows(&wanted, 2),
        "Asked\n *cart   4\n  n * 2  8  (before; g: again)\n"
    );
    let again = wanted.again(1, &place("total", 2)).unwrap().unwrap();
    assert_eq!(asked(&again), (2, "n * 2", How::WorkOut));
    hear(&mut wanted, &again, value("10", 0));
    assert_eq!(rows(&wanted, 2), "Asked\n *cart   4\n *n * 2  10\n");
    // In another call it is of the one before, and true again on the way back.
    assert!(rows(&wanted, 3).contains("10  (before; g: again)"));
    assert!(!rows(&wanted, 2).contains("before"));
}

#[test]
fn one_expression_at_a_time_and_it_says_when_it_takes_long() {
    let mut wanted = Wanted::default();
    let here = place("total", 1);
    let (_, work) = wanted.want(text("f()"), How::WorkOut, &here).unwrap();
    assert_eq!(wanted.want(text("g()"), How::WorkOut, &here), Err(ONE));
    assert_eq!(wanted.again(0, &here), Err(ONE));
    assert_eq!(wanted.remove(0), Err(ONE));
    assert!(
        wanted.want(text("n"), How::Look, &here).is_ok(),
        "looks go on"
    );
    wanted.slow();
    assert!(rows(&wanted, 1).contains("f()  no answer yet: C-c b k ends the program"));
    hear(&mut wanted, &work, Err("no".into()));
    assert!(rows(&wanted, 1).contains("f()  not known: no\n"));
    assert_eq!(wanted.remove(0), Ok(()));
    assert!(!rows(&wanted, 1).contains("f()"));
}

#[test]
fn an_expression_that_the_program_ran_on_from_is_no_longer_waited_for() {
    let mut wanted = Wanted::default();
    let (_, work) = (wanted.want(text("f()"), How::WorkOut, &place("total", 1))).unwrap();
    wanted.stopped();
    wanted.fade();
    assert!(!wanted.works());
    assert_eq!(hear(&mut wanted, &work, value("1", 0)).done, None);
    assert_eq!(rows(&wanted, 2), "Asked\n  f()  before; g: again\n");
}

#[test]
fn the_same_text_has_one_row_and_there_are_ten_at_most() {
    let mut wanted = Wanted::default();
    let here = place("total", 1);
    let first = wanted.want(text("n"), How::Look, &here).unwrap();
    assert_eq!(wanted.want(text(" n "), How::Look, &here).unwrap(), first);
    for n in 1..MAX_ITEMS {
        assert_eq!(
            (wanted.want(text(&format!("n{n}")), How::Look, &here)).map(|(at, _)| at),
            Ok(n)
        );
    }
    assert!(wanted.want(text("m"), How::WorkOut, &here).is_err());
    assert!(wanted.want(text("n3"), How::Look, &here).is_ok());
}

#[test]
fn a_rust_name_goes_through_references_and_its_way_is_kept_for_the_next_stop() {
    let mut wanted = Wanted::default();
    let refused = || Err("<user expression 0>:1:5: \"a\" is a pointer\\n  1 | a.b".to_owned());
    let (_, whole) = wanted.want(text("a.b"), How::Look, &rust(1)).unwrap();
    let mut heard = hear(&mut wanted, &whole, refused());
    assert_eq!(asked(&heard.orders[0]), (1, "a->b", How::Look));
    assert!(wanted.wait());
    heard = hear(&mut wanted, &heard.orders[0], value("3", 0));
    assert_eq!((heard.done, heard.orders.len()), (Some(0), 0));
    assert_eq!(
        rows(&wanted, 1),
        "Asked\n  a.b  3\n",
        "as the person has it"
    );

    wanted.stopped();
    let next = wanted.look_at(&rust(2));
    assert_eq!(asked(&next[0]).1, "a->b");
    // Where that is no way any more, it is looked for anew, and why is said as LLDB said it of the whole.
    heard = hear(&mut wanted, &next[0], refused());
    assert_eq!(asked(&heard.orders[0]).1, "a.b");
    heard = hear(&mut wanted, &heard.orders[0], refused());
    assert_eq!(asked(&heard.orders[0]).1, "a->b");
    heard = hear(&mut wanted, &heard.orders[0], Err("other".into()));
    assert_eq!(heard.done, Some(0));
    assert_eq!(
        rows(&wanted, 2),
        "Asked\n  a.b  not known: \"a\" is a pointer\n"
    );
}

#[test]
fn only_a_look_in_rust_is_tried_another_way_and_only_if_it_was_refused() {
    for (how, here, why) in [
        (How::Look, place("total", 1), "no"),
        (How::WorkOut, rust(1), "no"),
        (How::Look, rust(1), "no answer within 10 s"),
    ] {
        let mut wanted = Wanted::default();
        let (_, order) = wanted.want(text("a.b"), how, &here).unwrap();
        let heard = hear(&mut wanted, &order, Err(why.into()));
        assert_eq!((heard.done, heard.orders.len()), (Some(0), 0), "{why}");
    }
}

#[test]
fn what_lldb_says_is_one_line_with_what_is_wrong() {
    // As the client hands its words over.
    let said = |why: &str, rust| said(&oso_dap::limits::shown(why, 4096), rust);
    let rust = "Expression evaluation in Rust not supported. Falling back to default language. Ran \
                expression as 'Objective C++'.\nerror: <user expression 6>:1:7: no member named \
                'is_some'\n    1 | maybe.is_some()\n      | ~~~~~ ^\n";
    assert_eq!(
        said(rust, true),
        "no member named 'is_some' (LLDB reads Rust as C++)"
    );
    let look = "<user expression 0>:1:7: unrecognized token\n   1 | count == 5\n     | ^";
    assert_eq!(said(look, false), "unrecognized token");
    assert_eq!(
        said("this debugger cannot look", false),
        "this debugger cannot look"
    );
    assert_eq!(said("\n", false), "the debugger does not say why");
    assert!(!said("a\u{202e}b", false).contains('\u{202e}'));
}

#[test]
fn a_value_opens_and_what_was_open_is_so_at_the_next_stop() {
    let mut wanted = Wanted::default();
    let here = place("total", 1);
    let (_, look) = wanted.want(text("cart"), How::Look, &here).unwrap();
    hear(&mut wanted, &look, value("", 20));
    let ask = wanted.turn(0, 1, Some(&here)).unwrap().unwrap();
    assert_eq!(ask, Ask { of: 20, from: 0 });
    let parts = |n: &str| {
        let part = Variable {
            name: "n".into(),
            ..value(n, 0).unwrap()
        };
        Ok(Variables {
            variables: vec![part],
            cut: false,
        })
    };
    assert_eq!(wanted.parts(Ask { of: 7, from: 0 }, parts("1")), []);
    assert_eq!(wanted.parts(ask, parts("1")), []);
    assert_eq!(rows(&wanted, 1), "Asked\n▾ cart  T\n    n  1\n");
    assert_ne!(wanted.key(0, 1), wanted.key(0, 2));
    assert_eq!(wanted.key(0, 0), wanted.key(0, 1), "one row");

    wanted.stopped();
    let next = wanted.look_at(&place("total", 2));
    let heard = hear(&mut wanted, &next[0], value("", 30));
    let Order::Variables { of: 30, from: 0 } = heard.orders[0] else {
        panic!("{:?}", heard.orders);
    };
    assert!(wanted.wait());
    wanted.parts(Ask { of: 30, from: 0 }, parts("2"));
    assert_eq!(rows(&wanted, 2), "Asked\n▾ cart  T\n   *n  2\n");
}

#[test]
fn a_session_gets_the_looks_and_no_text_that_was_typed() {
    let here = place("total", 1);
    let mut values = Values::default();
    values.look_at(here.of.clone(), 1);
    values.scopes(1, Ok(Vec::new()));
    let mut wanted = Wanted::default();
    let (_, look) = wanted.want(text("cart.n"), How::Look, &here).unwrap();
    assert!(values.handed(&wanted).is_err(), "it is asked for");
    hear(&mut wanted, &look, value("3", 0));
    let (_, work) = (wanted.want(text("check(\"token\")"), How::WorkOut, &here)).unwrap();
    hear(&mut wanted, &work, value("secret", 0));
    let handed = values.handed(&wanted).unwrap();
    assert_eq!(handed.text, "Looked at:\ncart.n = 3\n");
    assert_eq!(handed.said, "1 value (cart.n)");
}

#[test]
fn a_long_text_leaves_room_for_its_value() {
    let mut wanted = Wanted::default();
    let long = "a".repeat(100);
    let (at, look) = (wanted.want(text(&long), How::Look, &place("total", 1))).unwrap();
    hear(&mut wanted, &look, value("3", 0));
    let name = format!("{}…", "a".repeat(MAX_TEXT));
    assert_eq!(rows(&wanted, 1), format!("Asked\n  {name}  3\n"));
    assert_eq!(wanted.said(at), Some(format!("{name} = 3")));
}
