//! Tests of the earlier turns that opencode sent again (ADR 0341, step 7.2).
//!
//! Must not depend on: files, threads or a process.

use super::*;
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::driver::event::turn::Compacted;
use crate::sessions::driver::event::{Block, Message};

fn person(text: &str) -> Event {
    Event::User {
        message: Incoming {
            text: Some(text.into()),
            taken: true,
            ..Incoming::default()
        },
        origin: Default::default(),
    }
}

fn agent(text: &str) -> Event {
    Event::Message(Message {
        id: "m1".into(),
        uuid: None,
        parent: None,
        blocks: vec![Block::Text(text.into())],
        usage: None,
    })
}

/// They become the rows that a transcript's do, the person's message as theirs.
#[test]
fn what_opencode_sent_again_makes_the_rows_of_a_transcript() {
    let past = Past::loaded(Loaded {
        events: vec![
            person("Why?"),
            agent("Because."),
            Event::Compacted(Compacted::default()),
        ],
        ..Loaded::default()
    });
    assert_eq!(
        past.before().as_deref(),
        Some("Its earlier turns, as opencode sent them, with no times and no steps of subagents.")
    );
    assert_eq!(past.after(), Vec::<String>::new());
    assert!(matches!(&past.said[2], Said::Compacted { .. }));
    let mut rows = Rows::new(PathBuf::from("/work"));
    rows.past_at(past.said, &past.at, true);
    let kinds: Vec<&Kind> = rows.rows().iter().map(|row| &row.kind).collect();
    assert!(matches!(kinds[0], Kind::Prompt(_)), "{kinds:?}");
    assert!(matches!(kinds[1], Kind::Reply { .. }), "{kinds:?}");
    assert!(rows.holds_conversation());
}

/// What is not there is said, and counted where it can be.
#[test]
fn the_note_counts_what_is_left_out() {
    let note = |cut, prompts_left_out| {
        let events = vec![agent("Because.")];
        let loaded = Loaded {
            events,
            cut,
            prompts_left_out,
            unreadable: 2,
        };
        let past = Past::loaded(loaded);
        assert_eq!(
            past.after(),
            ["2 lines that opencode sent of them did not read, and are not shown."]
        );
        past.before().unwrap()
    };
    assert!(note(true, 0).ends_with("; turns before them are not shown."));
    assert!(note(true, 1).ends_with("; 1 turn before them is not shown."));
    assert!(note(true, 7).ends_with("; 7 turns before them are not shown."));
    assert_eq!(Past::loaded(Loaded::default()).before(), None);
}
