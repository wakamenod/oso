//! The rows of the calls.
//!
//! Must not depend on: a debugger or an editor.

use super::*;

fn call(name: &str, file: &str, row: usize, inside: bool) -> Call {
    Call {
        name: name.into(),
        frame: 1,
        place: (!file.is_empty()).then(|| (PathBuf::from(format!("/w/{file}")), row)),
        source: None,
        inside,
    }
}

fn stopped() -> Stack {
    let mut stack = Stack::default();
    let calls = vec![
        call("shop::total", "total.rs", 30, true),
        call("shop::main", "main.rs", 37, true),
        call("core::call_once", "function.rs", 249, false),
        call("start", "", 0, false),
    ];
    stack.stopped("breakpoint", calls, false);
    stack
}

#[test]
fn a_name_that_rustc_wrote_reads_as_in_the_code_and_the_places_stand_in_a_column() {
    let mut stack = Stack::default();
    let closure = "shop::_$u7b$$u7b$closure$u7d$$u7d$::hef85ca7b62499572";
    let told = vec![
        call(closure, "cart.rs", 4, true),
        call("shop::main::h73e36946bc72b308", "main.rs", 37, true),
    ];
    stack.stopped("breakpoint", told, false);
    assert_eq!(
        calls(&stack),
        "\u{25b6} shop::{{closure}}  cart.rs:5\n  shop::main         main.rs:38\n"
    );
    assert_eq!(stack.calls[0].name, closure, "as the debugger told it");
}

/// The text after its two first rows.
fn calls(stack: &Stack) -> String {
    (stack.shown().text.lines().skip(2)).fold(String::new(), |all, row| all + row + "\n")
}

#[test]
fn the_calls_of_the_project_have_a_row_each_and_the_others_one() {
    let mut stack = stopped();
    stack.threads = [(7, "main"), (8, "pool"), (9, "")]
        .map(|(id, name)| (id, name.into()))
        .into();
    stack.thread = Some(7);
    let shown = stack.shown();
    assert_eq!(
        shown.text,
        "stopped  breakpoint   thread 1 of 3\nStack\n\
         \u{25b6} shop::total  total.rs:31\n  shop::main   main.rs:38\n  2 more, outside the project\n"
    );
    let rows = [
        Row::Words,
        Row::Words,
        Row::Call(0),
        Row::Call(1),
        Row::Outside(2),
    ];
    assert_eq!(shown.rows, rows);
    assert_eq!(shown.chosen, Some(2));
    let mut end = 0;
    for (range, _) in &shown.marks {
        assert!(range.start >= end && shown.text.is_char_boundary(range.end));
        end = range.end;
    }
    stack.threads.truncate(1);
    assert!(!stack.shown().text.contains("thread"));
}

#[test]
fn the_threads_have_a_row_each_once_they_are_asked_for_and_go_with_the_stop() {
    let mut stack = stopped();
    stack.threads = [(7, "main"), (8, "pool")]
        .map(|(id, name)| (id, name.into()))
        .into();
    stack.thread = Some(8);
    stack.listed = true;
    stack.head = Head::Stands("".into());
    let shown = stack.shown();
    assert!(
        shown
            .text
            .starts_with("stopped   thread 2 of 2\nThreads\n  1  main\n\u{25b6} 2  pool\nStack\n"),
        "{}",
        shown.text
    );
    assert_eq!(shown.rows[2..4], [Row::Thread(0), Row::Thread(1)]);
    let calls = stack.calls.clone();
    stack.stopped("step", calls, false);
    assert!(!stack.shown().text.contains("Threads"));
}

#[test]
fn one_goes_up_and_down_the_rows_that_show() {
    let mut stack = stopped();
    assert_eq!((stack.beside(true), stack.beside(false)), (Some(1), None));
    stack.chosen = 1;
    assert_eq!((stack.beside(true), stack.beside(false)), (None, Some(0)));
    stack.turn(2);
    assert_eq!(stack.beside(true), Some(2));
    assert!(calls(&stack).ends_with(
        "  \u{25be} 2 more, outside the project\n  core::call_once  function.rs:250\n  start\n"
    ));
    // Closed over the call looked at, it is the one where the program stands again.
    stack.chosen = 3;
    stack.turn(2);
    assert_eq!((stack.chosen, stack.shown().chosen), (0, Some(2)));
}

#[test]
fn a_stop_outside_the_project_is_where_its_caller_in_it_is() {
    let mut stack = Stack::default();
    let outside = || call("memcpy", "", 0, false);
    stack.stopped(
        "it failed",
        vec![outside(), call("main", "a.c", 1, true)],
        false,
    );
    assert_eq!(stack.stands, 1);
    assert_eq!(
        calls(&stack),
        "  1 call outside the project\n\u{25b6} main  a.c:2\n"
    );
    stack.stopped("it failed", vec![outside(), outside()], false);
    assert_eq!(calls(&stack), "\u{25b6} 2 calls outside the project\n");
    assert_eq!(stack.shown().chosen, Some(2));
    assert_eq!((stack.beside(true), stack.beside(false)), (None, None));
}

#[test]
fn more_calls_are_added_up_to_a_bound() {
    let mut stack = stopped();
    stack.more = true;
    assert_eq!(stack.shown().rows.last(), Some(&Row::More));
    stack.turn(2);
    stack.add(4, vec![call("rt", "", 0, false)], true);
    assert_eq!(stack.shown().rows.last(), Some(&Row::More));
    assert_eq!(
        stack.shown().rows[4..8],
        [Row::Outside(2), Row::Call(2), Row::Call(3), Row::Call(4)]
    );
    stack.add(5, vec![call("f", "a.rs", 1, true); MAX_CALLS], true);
    assert_eq!((stack.calls.len(), stack.more), (MAX_CALLS, false));
}

#[test]
fn a_part_that_comes_twice_or_out_of_order_is_added_once() {
    let mut stack = stopped();
    stack.more = true;
    let part = || vec![call("rt", "", 0, false), call("clone", "", 0, false)];
    stack.add(4, part(), true);
    let once = stack.calls.clone();
    assert_eq!(once.len(), 6);
    // The answer to a second `RET`, which also says that there is nothing more.
    stack.add(4, part(), false);
    stack.add(50, part(), false);
    assert_eq!((&stack.calls, stack.more), (&once, true));
    stack.add(6, part(), false);
    assert_eq!((stack.calls.len(), stack.more), (8, false));
}

#[test]
fn a_program_that_runs_points_at_no_call_and_one_that_is_over_has_none() {
    let mut stack = stopped();
    stack.head = Head::Runs;
    let shown = stack.shown();
    assert!(shown.text.starts_with("running\n") && !shown.text.contains('\u{25b6}'));
    assert_eq!(shown.chosen, None);
    let stack = Stack {
        head: Head::Over("prog ended with code 3".into()),
        ..Stack::default()
    };
    assert_eq!(stack.shown().text, "prog ended with code 3\n");
}

#[test]
fn a_stop_at_a_condition_says_it_and_then_that_it_could_not_be_worked_out() {
    let mut stack = stopped();
    let first = |stack: &Stack| stack.shown().text.lines().next().unwrap().to_owned();
    let condition = Expression::new("nosuch == 1").unwrap();
    stack.head = Head::Stands(Reason::Condition(condition.clone()));
    assert_eq!(first(&stack), "stopped  breakpoint  if nosuch == 1");
    let said = Reason::Condition(condition).text();
    assert_eq!(said, "breakpoint if nosuch == 1");
    stack.head = Head::Stands(Reason::WrongCondition);
    assert_eq!(
        first(&stack),
        "stopped  the condition could not be worked out"
    );
    let long = Expression::new(&"x".repeat(1000)).unwrap();
    assert!(Reason::Condition(long).text().len() < 220);
}

#[test]
fn a_failure_s_words_stand_below_the_stop() {
    let mut stack = stopped();
    let words = "index out of range [5] with length 3";
    let reason = Reason::Failure("a panic", words.to_owned());
    assert_eq!(reason.text(), format!("a panic: {words}"));
    stack.head = Head::Stands(reason);
    let shown = stack.shown();
    let lines: Vec<&str> = shown.text.lines().take(3).collect();
    assert_eq!(lines, ["stopped  a panic", &format!("  {words}"), "Stack"]);
}
