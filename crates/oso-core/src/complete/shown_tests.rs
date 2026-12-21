//! The tests of a candidate shown only once something is typed, as an older session of the
//! float `claude` opens is (ADR 0333): left out while nothing is, here and on the worker alike.
//!
//! Must not depend on: the editor or a prompt; these drive the candidates alone.

use std::sync::Arc;

use super::{Candidate, Candidates};

#[test]
fn a_row_shown_only_once_something_is_typed_waits_for_input_here_and_on_the_worker() {
    use std::sync::atomic::AtomicU64;

    use super::{CompletionJob, CompletionReport, Report};
    // An older session of the float `claude` opens, which `N older` stands for until something
    // is typed (ADR 0333).
    let items: Arc<[Candidate]> = [
        Candidate::new("alpha", "", ""),
        Candidate::new("alpha old", "", "").shown_by_input(),
        Candidate::new("2 older", "", "").hidden_by_input(),
    ]
    .into();
    let texts = |candidates: &Candidates| -> Vec<String> {
        (0..candidates.len())
            .filter_map(|place| candidates.get(place).map(|c| c.text().to_owned()))
            .collect()
    };
    for start in [
        Candidates::new(Arc::clone(&items), []),
        Candidates::in_given_order(Arc::clone(&items)),
    ] {
        assert_eq!(texts(&start), ["alpha", "2 older"], "nothing typed yet");
    }
    let mut here = Candidates::in_given_order(Arc::clone(&items));
    let mut there = Candidates::in_given_order(items);
    for (input, shown) in [
        ("al", &["alpha", "alpha old"][..]),
        ("", &["alpha", "2 older"]),
    ] {
        here.set_input(input);
        let live = Arc::new(AtomicU64::new(1));
        let job = CompletionJob::matching(there.matching(input).unwrap(), 1, live);
        let Some(CompletionReport(Report::Matched { matched, .. })) = job.run() else {
            panic!("matched");
        };
        there.apply(matched, false);
        assert_eq!(texts(&here), shown, "{input:?}");
        assert_eq!(texts(&there), shown, "{input:?}");
    }
}
