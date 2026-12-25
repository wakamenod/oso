//! Tests of the turns whose end no line of opencode's says, or not in time (ADR 0341, section 10).
//!
//! Must not depend on: `app`, threads or a process.

use super::*;

fn prompt(reader: &mut Reader) -> u64 {
    let sent = reader.send(Sent::Prompt, |id| prompt::prompt(id, ROOT, "hi"));
    sent.expect("no other prompt waits").0
}

fn how(events: &[Event]) -> How {
    match events.last() {
        Some(Event::TurnEnded { turn, local: None }) => turn.how.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_turn_of_its_own_ends_with_its_text_whole() {
    let mut reader = reader();
    give(
        &mut reader,
        &own(&chunk("agent_message", Some("m1"), "It is ")),
    );
    give(
        &mut reader,
        &own(&chunk("agent_message", Some("m1"), "done.")),
    );
    let ended = reader.over(plugin::How::Succeeded, false);
    let whole = |event: &Event| {
        matches!(event, Event::Message(message)
            if message.blocks == [Block::Text("It is done.".to_owned())])
    };
    assert_eq!(ended.iter().filter(|event| whole(event)).count(), 1);
    assert_eq!(how(&ended), How::Done);
    // Its text is not ended again.
    assert_eq!(reader.over(plugin::How::Succeeded, false).len(), 1);
}

#[test]
fn a_turn_of_its_own_is_interrupted_only_if_oso_cut_it() {
    let failed = How::Failed {
        kind: Fault::Error,
        why: None,
    };
    for (said, cut, is) in [
        (plugin::How::Interrupted, true, How::Interrupted),
        (plugin::How::Interrupted, false, How::Done),
        (plugin::How::Unsaid, true, How::Interrupted),
        (plugin::How::Unsaid, false, How::Done),
        // It was done before the interrupt came.
        (plugin::How::Succeeded, true, How::Done),
        (plugin::How::Failed, true, failed),
    ] {
        assert_eq!(how(&reader().over(said, cut)), is, "{said:?} {cut}");
    }
}

#[test]
fn a_freed_prompts_turn_ended_as_the_plugin_said_and_the_next_as_its_answer() {
    let mut reader = reader();
    assert_eq!(reader.free(plugin::How::Succeeded), Vec::<String>::new());
    let id = prompt(&mut reader);
    let lines = reader.free(plugin::How::Succeeded);
    assert!(lines.concat().contains("session/cancel"), "{lines:?}");
    let cancelled = |id| json!({ "id": id, "result": { "stopReason": "cancelled" } });
    assert_eq!(how(&events(&give(&mut reader, &cancelled(id)))), How::Done);

    let id = prompt(&mut reader);
    let _ = reader.cancel();
    assert_eq!(
        how(&events(&give(&mut reader, &cancelled(id)))),
        How::Interrupted
    );
}
