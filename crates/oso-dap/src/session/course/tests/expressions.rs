//! Values that the person asks for at a stop: looked at, or worked out in the program.
//!
//! Must not depend on: threads or processes; the time is made up.

use super::*;

/// Up to the first stop, with an adapter that can look at values.
fn standing() -> Talk {
    let mut talk = Talk::standing();
    talk.event(
        "capabilities",
        json!({"capabilities": {"supportsEvaluateForHovers": true}}),
    );
    talk
}

fn said(talk: &Talk) -> Vec<&str> {
    (talk.news.iter())
        .map(|news| match news {
            News::Told(Told { answer, .. }) => match answer {
                Answer::Value(value) => value.value.as_str(),
                Answer::Failed(why) => why.as_str(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_look_is_never_worked_out_instead() {
    let mut talk = Talk::standing();
    talk.order(1, value(How::Look));
    assert_eq!(talk.waits_for(), [""; 0]);
    assert_eq!(said(&talk), [NO_LOOK]);

    let mut talk = standing();
    talk.order(1, value(How::Look));
    assert_eq!(talk.sent[0].2["context"], "hover");
    // Steps wait for no look, and looks have a limit as every question has.
    talk.order(1, value(How::Look));
    talk.answer("evaluate", json!({"result": "5", "variablesReference": 0}));
    talk.later(WAITS.answer);
    assert_eq!(said(&talk), ["5", "no answer within 10 s"]);
    talk.order(1, MOVES[1].clone());
    assert_eq!(talk.waits_for().last(), Some(&"next"));
}

#[test]
fn while_one_is_worked_out_the_program_goes_on_by_nothing_else() {
    let mut talk = standing();
    talk.order(1, value(How::WorkOut));
    for order in MOVES.into_iter().chain([value(How::WorkOut)]) {
        talk.order(1, order);
        assert_eq!(talk.waits_for(), ["evaluate"]);
        assert_eq!(talk.number(), Some(1));
    }
    assert_eq!(said(&talk), [WORKS; 5]);
    // It may take as long as the program does, and other questions go.
    talk.later(Duration::from_secs(3600));
    talk.order(1, Order::Scopes { frame: 1 });
    assert_eq!(talk.waits_for(), ["evaluate", "scopes"]);
    talk.refuse("evaluate");
    assert_eq!(said(&talk)[5], "no");
    talk.order(1, MOVES[0].clone());
    assert_eq!(talk.waits_for(), ["scopes", "continue"]);
}

#[test]
fn a_program_that_waits_for_an_expression_can_be_ended() {
    let mut talk = standing();
    talk.order(1, value(How::WorkOut));
    talk.end();
    assert_eq!(talk.waits_for(), ["evaluate", "disconnect"]);
    talk.answer("evaluate", json!({"result": "5"}));
    assert_eq!(talk.news, [], "nothing is told of a program that ends");
    talk.later(WAITS.end);
    assert!(talk.closed);
}

#[test]
fn an_expression_that_never_ended_holds_no_later_stop() {
    let mut talk = standing();
    talk.order(1, value(How::WorkOut));
    talk.event("continued", json!({}));
    talk.stop(7);
    talk.order(2, MOVES[0].clone());
    assert_eq!(talk.waits_for(), ["evaluate", "continue"]);
}
