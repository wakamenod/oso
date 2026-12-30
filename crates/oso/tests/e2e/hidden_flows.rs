//! The list of the flows that `just e2e-two` runs with no window (ADR 0381).
//!
//! Must not depend on: a running instance. It opens no window, so plain `cargo test` runs it.

use std::collections::BTreeSet;

use oso_platform::process::Executable;

use crate::harness::output_of_executable;

/// The names in `hidden_flows.txt`, as the recipe reads them.
fn listed() -> Vec<&'static str> {
    include_str!("hidden_flows.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect()
}

/// A name with no flow would run nothing with no window and leave the run green. Two of the same, or
/// one out of place, would make the list hard to keep.
#[test]
fn every_flow_on_the_hidden_list_is_there_once_and_in_order() {
    let this = std::env::current_exe().expect("this test's own path");
    let this = Executable::absolute(this).expect("this test's own program");
    let flows = output_of_executable(&this, &["--ignored", "--list", "--format", "terse"]);
    let flows = flows.expect("the flows' names");
    let flows: BTreeSet<&str> = (flows.lines())
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    let listed = listed();
    assert!(!listed.is_empty() && !flows.is_empty());
    let gone: Vec<_> = listed
        .iter()
        .filter(|name| !flows.contains(*name))
        .collect();
    assert!(
        gone.is_empty(),
        "hidden_flows.txt names no flow with: {gone:#?}"
    );
    let misplaced = listed.windows(2).find(|pair| pair[0] >= pair[1]);
    assert_eq!(
        misplaced, None,
        "hidden_flows.txt is not sorted, or names one twice"
    );
}
