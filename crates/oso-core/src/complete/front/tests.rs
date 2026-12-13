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

/// What shows, as `input` matches it, put in the popup's order with `chosen`'s scores, by text.
fn shown_chosen(candidates: &mut Candidates, input: &str, chosen: &[(&str, i64)]) -> Vec<String> {
    candidates.set_input(input);
    candidates.prefix_first();
    let texts: Vec<String> = (0..candidates.items.len())
        .map(|index| candidates.items[index].text().to_owned())
        .collect();
    candidates.chosen_first(|index| {
        (chosen.iter())
            .find(|(text, _)| *text == texts[index])
            .map(|&(_, score)| score)
    });
    (0..candidates.len())
        .filter_map(|place| candidates.get(place))
        .map(|candidate| candidate.text().to_owned())
        .collect()
}

#[test]
fn items_chosen_before_come_first_by_score_then_the_rest_as_they_showed() {
    let mut list = given(&["<", "==", "alias_method", "new", "each"]);
    assert_eq!(
        shown_chosen(&mut list, "", &[("each", 3), ("new", -5)]),
        ["new", "each", "<", "==", "alias_method"]
    );
    // A tie keeps the order they showed in.
    let mut list = given(&["b", "a", "c"]);
    assert_eq!(
        shown_chosen(&mut list, "", &[("c", 1), ("a", 1)]),
        ["a", "c", "b"]
    );
    // Nothing chosen: the order stays.
    let mut list = given(&["b", "a"]);
    assert_eq!(shown_chosen(&mut list, "", &[]), ["b", "a"]);
}

#[test]
fn an_exact_match_still_shows_first_and_a_chosen_one_leads_the_prefix_group() {
    let mut list = given(&["newer", "renew", "new", "new_x"]);
    assert_eq!(
        shown_chosen(&mut list, "new", &[("renew", 0)]),
        ["new", "renew", "newer", "new_x"]
    );
    // Narrowing puts it back each time.
    assert_eq!(shown_chosen(&mut list, "new_", &[("renew", 0)]), ["new_x"]);
}
