//! Tests of a transcript's messages from another session (ADR 0200, "A message from another
//! session, as amended"): a row of its own beside a wrapped prompt and a command's output, and
//! where the rows follow on from one queued while a turn ran.
//!
//! Must not depend on: files, threads or the person's own transcripts.

use super::*;
use crate::sessions::driver::claude::wire::peer::Peer;

#[test]
fn a_message_queued_from_another_session_is_found_by_its_replays_id() {
    // Live, the rows keep the id its replay had, which its attachment keeps as `source_uuid`.
    let queued = format!(
        r#"{{"parentUuid":"{}","attachment":{{"type":"queued_command","prompt":"x","source_uuid":"{}","commandMode":"prompt","origin":{{"kind":"peer","name":"p","body":"Mid."}}}},"type":"attachment","uuid":"{}"}}"#,
        id(2),
        id(90),
        id(3)
    );
    let lines = vec![
        prompt(1, None, "first"),
        reply(2, 1, "one"),
        queued,
        reply(4, 3, "after it"),
    ];
    let chosen = index(&lines).chosen(&[id(90), id(2)]);
    assert_eq!(chosen.since, Since::After { last: true });
    let shown = texts(&lines, &chosen);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].contains("after it"), "{shown:?}");
}

#[test]
fn a_wrapped_prompt_and_a_commands_output_show_as_live_ones() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    rows.past(
        vec![
            Said::Prompt {
                images: Default::default(),
                text: "<command-name>/model</command-name>".into(),
                uuid: None,
            },
            Said::Prompt {
                images: Default::default(),
                text: "hello".into(),
                uuid: None,
            },
            Said::Peer {
                peer: Peer {
                    from: Some("p".into()),
                    body: "From another session".into(),
                },
                uuid: None,
            },
        ],
        true,
    );
    let kinds: Vec<&Kind> = rows.rows().iter().map(|row| &row.kind).collect();
    assert_eq!(
        kinds,
        [
            &Kind::Prompt("hello".into()),
            &Kind::Peer {
                from: Some("p".into()),
                body: "From another session".into(),
            }
        ]
    );
    assert!(!Rows::new(PathBuf::from("/w")).holds_conversation());
}
