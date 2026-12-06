//! Tests of the popup's order (ADR 0238): an exact match, then those that start with the input,
//! then the rest, each in the order given, also as the input narrows.
//!
//! Must not depend on: `editor`; these drive the candidates alone.

use std::sync::Arc;

use super::super::{Candidate, Candidates};

fn given(texts: &[&str]) -> Candidates {
    let items: Arc<[Candidate]> = texts.iter().map(|t| Candidate::new(*t, "", "")).collect();
    Candidates::in_given_order(items)
}

/// What shows, as `input` matches it, put in the popup's order.
fn shown(candidates: &mut Candidates, input: &str) -> Vec<String> {
    candidates.set_input(input);
    candidates.prefix_first();
    (0..candidates.len())
        .filter_map(|place| candidates.get(place))
        .map(|candidate| candidate.text().to_owned())
        .collect()
}

#[test]
fn matches_that_start_with_the_input_come_first_each_group_in_the_order_given() {
    let mut list = given(&["xprint", "print_x", "sprint", "printy"]);
    assert_eq!(
        shown(&mut list, "pri"),
        ["print_x", "printy", "xprint", "sprint"]
    );
    assert_eq!(list.selected(), Some(0));
}

#[test]
fn an_exact_match_comes_before_the_others_that_start_with_the_input() {
    let mut list = given(&["xprint", "print_x", "pri", "sprint"]);
    assert_eq!(
        shown(&mut list, "pri"),
        ["pri", "print_x", "xprint", "sprint"]
    );
}

#[test]
fn the_test_is_case_sensitive_whatever_the_matcher_s_case() {
    let mut list = given(&["Print", "xprint", "print"]);
    assert_eq!(shown(&mut list, "pri"), ["print", "Print", "xprint"]);
}

#[test]
fn narrowing_keeps_the_order_given_in_each_group() {
    // `pr_pri` starts with `pr` but not with `pri`: once `pri` is typed it goes back after
    // `x_pri`, as the server gave them.
    let mut list = given(&["x_pri", "pr_pri"]);
    assert_eq!(shown(&mut list, "pr"), ["pr_pri", "x_pri"]);
    assert_eq!(shown(&mut list, "pri"), ["x_pri", "pr_pri"]);
    assert_eq!(shown(&mut list, ""), ["x_pri", "pr_pri"], "nothing typed");
}
