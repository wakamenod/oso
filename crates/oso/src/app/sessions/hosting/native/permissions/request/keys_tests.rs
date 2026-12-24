//! What each answer's key does of each form of request, from its line and from the composer (ADR 0308,
//! ADR 0353).
//!
//! Must not depend on: the app; the tests give the form and the key's action.

use std::time::Instant;

use oso_core::editor::{Approval, NativeAction};

use super::{Does, IN_FLOAT, PLANS_ALONE, does, does_from_composer};
use crate::sessions::driver::event::ask::Plan;
use crate::sessions::native::asks::Form;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::request::picks::Picks;
use crate::sessions::native::request::questions::{Asking, tests::asked};
use crate::sessions::native::request::{Block, Request};

const ANSWERS: [NativeAction; 8] = [
    NativeAction::Allow,
    NativeAction::Unread,
    NativeAction::Deny,
    NativeAction::Note,
    NativeAction::EditPlan,
    NativeAction::Approve(Approval::Manual),
    NativeAction::Approve(Approval::AcceptEdits),
    NativeAction::Approve(Approval::Auto),
];

fn call() -> Form {
    let block = Block::call("Bash", None, Instant::now());
    Form::Request(Box::new(Request::new(block)))
}

fn plan() -> Form {
    let (text, cut, others) = ("Do it.".to_owned(), false, Vec::new());
    Form::Plan(Box::new(Approving::new(&Plan { text, cut, others }, 80)))
}

fn questions() -> Form {
    let which = vec![asked("Which?", &["a"], false)];
    let block = Block::questions(&which).unwrap();
    Form::Questions(Box::new(Asking::new(Picks::new(which), block)))
}

/// `y` on a plan's line approves the plan, and never allows a call.
#[test]
fn a_plans_keys_approve_it_and_never_allow_a_call() {
    use Approval::{AcceptEdits, Auto, Manual};
    let plan = plan();
    let does = ANSWERS.map(|action| does(Some(&plan), action).unwrap());
    assert_eq!(
        does,
        [
            Does::Approve(Manual),
            Does::ApproveUnread,
            Does::KeepPlanning,
            Does::Note,
            Does::EditPlan,
            Does::Approve(Manual),
            Does::Approve(AcceptEdits),
            Does::Approve(Auto),
        ]
    );
}

/// A call's line knows no approval, no mode and no edit, and questions are answered in their float alone.
#[test]
fn a_plans_own_keys_do_nothing_to_a_call_or_questions() {
    let call = call();
    let of_call = ANSWERS.map(|action| does(Some(&call), action).unwrap());
    let nothing = Does::Nothing(PLANS_ALONE);
    assert_eq!(
        of_call,
        [
            Does::Allow,
            Does::AllowUnread,
            Does::Deny,
            Does::Note,
            nothing,
            nothing,
            nothing,
            nothing,
        ]
    );
    let questions = questions();
    for action in ANSWERS {
        let float = Some(Does::Nothing(IN_FLOAT));
        assert_eq!(does(Some(&questions), action), float, "{action:?}");
        assert_eq!(does_from_composer(Some(&questions), action), float);
        for does in [does(None, action), does_from_composer(None, action)] {
            assert!(matches!(does, Some(Does::Nothing(_))), "{action:?}");
        }
    }
    for action in [NativeAction::Open, NativeAction::ReadOn(1)] {
        assert_eq!(does(Some(&call), action), None, "no answer");
    }
}

/// From the composer a plan takes what `y`, `n` and `N` answer, and a call the same: nothing that grants a
/// mode, opens the edit or takes either unread, which say where to go (ADR 0308).
#[test]
fn the_composer_gives_three_answers_and_no_more() {
    for (form, first, denies) in [
        (call(), Does::Allow, Does::Deny),
        (plan(), Does::Approve(Approval::Manual), Does::KeepPlanning),
    ] {
        let does = |action| does_from_composer(Some(&form), action).unwrap();
        assert_eq!(does(NativeAction::Allow), first);
        assert_eq!(does(NativeAction::Deny), denies);
        assert_eq!(does(NativeAction::Note), Does::Note);
        for action in [
            NativeAction::Unread,
            NativeAction::EditPlan,
            NativeAction::Approve(Approval::AcceptEdits),
            NativeAction::Approve(Approval::Auto),
        ] {
            assert!(matches!(does(action), Does::Nothing(_)), "{action:?}");
        }
    }
}
