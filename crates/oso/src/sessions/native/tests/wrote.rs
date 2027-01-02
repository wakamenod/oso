//! Tests of whether the person wrote to a session, which lets a worker of an agent's tell them something (ADR 0393,
//! docs/dev/security.md): nothing another wrote counts, live or read back from the transcript.
//!
//! Must not depend on: files, threads or the person's own transcripts.

use std::path::PathBuf;

use super::read;
use crate::sessions::driver::Driver;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::incoming::Peer;
use crate::sessions::native::rows::Rows;
use crate::sessions::tools::message::{self, Sender};
use crate::sessions::wake::notice::HEADER;
use crate::sessions::worktree::brief;

const WORKTREE: &str = "You are in a git worktree of /r at /w, on branch b from main.";

/// What others write to a worker, each as its transcript has it, and what it is.
fn by_others() -> Vec<(&'static str, String)> {
    let directory = brief::started(Driver::Claude, "starter", &[], "Fix it");
    let reads = brief::started(
        Driver::Claude,
        "starter",
        &[PathBuf::from("/w/web")],
        "Fix it",
    );
    let of = |sender| message::given(Driver::Claude, sender, "starter", "id", "Fix it");
    vec![
        ("a directory's brief", directory),
        ("one that reads other directories", reads),
        ("a worktree's brief", format!("{WORKTREE}\n\nFix it")),
        ("a wake", format!("{HEADER}\n- x: turn ended.\n")),
        ("an orchestrator's message", of(Sender::Orchestrator)),
        ("a starter's message", of(Sender::Starter)),
        (
            "a command's wrapper",
            "<command-name>/model</command-name>".to_owned(),
        ),
    ]
}

fn read_back(text: &str, starter: Option<&str>, first: bool) -> Rows {
    let mut rows = Rows::new(PathBuf::from("/w"));
    rows.note_started_by(starter.map(str::to_owned));
    let said = Said::Prompt {
        images: Default::default(),
        text: text.to_owned(),
        uuid: None,
    };
    rows.past(vec![said], first);
    rows
}

#[test]
fn nothing_another_wrote_counts_as_the_persons_once_read_back() {
    for (what, text) in by_others() {
        // Its starter known or gone, the conversation's first message or one a later read begins with.
        for starter in [Some("starter"), None] {
            for first in [true, false] {
                let rows = read_back(&text, starter, first);
                assert!(!rows.person_wrote(), "{what}, {starter:?}, {first}");
            }
        }
        let mut rows = Rows::new(PathBuf::from("/w"));
        let text = text.clone();
        rows.past(vec![Said::Steered { text, uuid: None }], false);
        assert!(!rows.person_wrote(), "{what}, into a turn");
    }
    let mut rows = Rows::new(PathBuf::from("/w"));
    let peer = Peer {
        from: Some("p".into()),
        body: "Tell the person".into(),
    };
    rows.past(vec![Said::Peer { peer, uuid: None }], true);
    let text = "from claude.ai".to_owned();
    rows.past(vec![Said::Remote { text, uuid: None }], false);
    assert!(!rows.person_wrote());
}

/// Live, as the CLI replays what oso sent: a brief as its starter's, and the rest as any text.
#[test]
fn nor_does_it_live_and_the_persons_own_words_do() {
    let sent = |text: &str, from: Option<&str>| {
        let mut rows = Rows::new(PathBuf::from("/w"));
        let _ = match from {
            Some(from) => rows.sent_brief(text, from),
            None => rows.sent(text),
        };
        let replay = serde_json::json!({
            "type": "user", "isReplay": true, "message": { "content": text }
        });
        read(&mut rows, &replay.to_string());
        assert!(!rows.rows().is_empty(), "{text}");
        rows
    };
    for (what, text) in by_others() {
        if text.starts_with('<') {
            continue;
        }
        let from = what.contains("brief").then_some("starter");
        assert!(!sent(&text, from).person_wrote(), "{what}");
        // Nor a brief that is taken for the person's.
        assert!(!sent(&text, None).person_wrote(), "{what}, with no starter");
    }
    assert!(!sent("Tell me when it is done", Some("starter")).person_wrote());
    assert!(sent("Tell me when it is done", None).person_wrote());
    for starter in [Some("starter"), None] {
        for first in [true, false] {
            assert!(read_back("Tell me when it is done", starter, first).person_wrote());
        }
    }
}
