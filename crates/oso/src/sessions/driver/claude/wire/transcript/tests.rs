//! Tests of a transcript's lines: where each is placed and what it shows, read without
//! decoding, and what a line shown says, on the recorded transcript of CLI 2.1.330 (scrubbed)
//! and lines made for each shape.
//!
//! Must not depend on: files, threads or the person's own transcripts.

use super::*;
use crate::sessions::driver::event::Block;
use crate::sessions::driver::event::call::ToolInput;

const RECORDED: &str = include_str!("../../../../native/fixtures/2.1.330/transcript.jsonl");

fn uuid(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// A user line with these top-level fields besides its ids and message.
fn user_line(fields: &str, content: &str) -> String {
    format!(
        r#"{{"parentUuid":"{}",{fields}"type":"user","message":{{"role":"user","content":{content}}},"uuid":"{}"}}"#,
        uuid(1),
        uuid(2)
    )
}

fn shows(line: &str) -> Option<Shows> {
    head(line.as_bytes()).unwrap().map(|head| head.shows)
}

#[test]
fn the_recorded_lines_are_placed_and_shown() {
    let heads: Vec<Option<Head>> = (RECORDED.lines())
        .map(|line| head(line.as_bytes()).unwrap())
        .collect();
    // The account's line is the CLI's own record: not of the conversation.
    assert_eq!(heads[0], None);
    let placed: Vec<&Head> = heads.iter().flatten().collect();
    assert_eq!(placed.len(), RECORDED.lines().count() - 1);
    let first = placed[0];
    assert_eq!(first.parent, None);
    assert_eq!(first.shows, Shows::Prompt);
    // Each line follows the one before it.
    for pair in placed.windows(2) {
        assert_eq!(pair[1].parent.as_deref(), Some(pair[0].uuid.as_str()));
    }
    let count = |shows: Shows| placed.iter().filter(|head| head.shows == shows).count();
    assert_eq!(count(Shows::Prompt), 4);
    assert!(count(Shows::Nothing) > 10, "attachments");
}

#[test]
fn the_person_is_who_the_transcript_marks() {
    let text = r#""Hi""#;
    let prompt = |fields: &str| shows(&user_line(fields, text));
    assert_eq!(
        prompt(r#""promptSource":"sdk","turnOrigin":"sdk","#),
        Some(Shows::Prompt)
    );
    assert_eq!(
        prompt(r#""promptSource":"typed","origin":{"kind":"human"},"#),
        Some(Shows::Prompt)
    );
    assert_eq!(prompt(r#""promptSource":"queued","#), Some(Shows::Prompt));
    assert_eq!(
        prompt(r#""promptSource":"suggestion_accepted","#),
        Some(Shows::Prompt)
    );
    // The CLI's own, a task's, or with no source: not the person's.
    assert_eq!(
        prompt(r#""promptSource":"sdk","isMeta":true,"#),
        Some(Shows::Message)
    );
    assert_eq!(
        prompt(r#""promptSource":"system","origin":{"kind":"task-notification"},"#),
        Some(Shows::Message)
    );
    assert_eq!(
        prompt(r#""promptSource":"sdk","origin":{"kind":"task-notification"},"#),
        Some(Shows::Message)
    );
    assert_eq!(prompt(""), Some(Shows::Message));
    assert_eq!(prompt(r#""promptSource":"Sdk","#), Some(Shows::Message));
    // Another session's.
    assert_eq!(
        prompt(r#""promptSource":"system","turnOrigin":"peer","isMeta":true,"#),
        Some(Shows::Peer)
    );
    assert_eq!(prompt(r#""origin":{"kind":"peer"},"#), Some(Shows::Peer));
    // A compaction's summary: its boundary says it.
    assert_eq!(
        prompt(r#""promptSource":"sdk","isCompactSummary":true,"#),
        Some(Shows::Nothing)
    );
}

/// Only a message from claude.ai, of those a native session takes, has an `origin` beside
/// `promptSource` `sdk`, or a `clientPlatform` (measured, ADR 0181); one typed in the TUI has an
/// origin too.
#[test]
fn a_message_that_came_another_way_is_never_the_persons() {
    let shown = |fields: &str| shows(&user_line(fields, r#""Hi""#));
    for fields in [
        r#""promptSource":"sdk","origin":{"kind":"human"},"clientPlatform":"ios","#,
        r#""promptSource":"sdk","origin":{"kind":"human"},"#,
        // Any origin, of whatever type.
        r#""promptSource":"sdk","origin":{},"#,
        r#""promptSource":"sdk","origin":"human","#,
        r#""promptSource":"sdk","origin":null,"clientPlatform":"web","#,
        // From a platform, into a session of the TUI's too.
        r#""promptSource":"typed","origin":{"kind":"human"},"clientPlatform":"android","#,
        r#""promptSource":"queued","clientPlatform":7,"#,
        r#""promptSource":"suggestion_accepted","clientPlatform":"","#,
    ] {
        assert_eq!(shown(fields), Some(Shows::Remote), "{fields}");
    }
    // oso's own, and the TUI's.
    for fields in [
        r#""promptSource":"sdk","#,
        r#""promptSource":"sdk","origin":null,"clientPlatform":null,"#,
        r#""promptSource":"typed","origin":{"kind":"human"},"#,
        r#""promptSource":"queued","origin":{"kind":"human"},"#,
    ] {
        assert_eq!(shown(fields), Some(Shows::Prompt), "{fields}");
    }
    // Never more than it was: another session's, the CLI's own, a side chain's.
    let peer = r#""promptSource":"sdk","origin":{"kind":"peer"},"clientPlatform":"ios","#;
    assert_eq!(shown(peer), Some(Shows::Peer));
    let meta = r#""promptSource":"sdk","origin":{"kind":"human"},"isMeta":true,"#;
    assert_eq!(shown(meta), Some(Shows::Message));
    let side = r#""promptSource":"sdk","origin":{"kind":"human"},"isSidechain":true,"#;
    assert_eq!(shown(side), None);
    let task = r#""promptSource":"sdk","origin":{"kind":"task-notification"},"#;
    assert_eq!(shown(task), Some(Shows::Message));
    let line = user_line(
        r#""promptSource":"sdk","origin":{"kind":"human"},"#,
        r#""Hi""#,
    );
    assert_eq!(
        said(line.as_bytes(), Shows::Remote),
        Ok(Some(Said::Remote {
            text: "Hi".into(),
            uuid: Some(uuid(2)),
        }))
    );
}

#[test]
fn a_side_chain_a_record_and_a_line_with_no_id_are_not_placed() {
    let side = user_line(r#""isSidechain":true,"promptSource":"sdk","#, r#""Hi""#);
    assert_eq!(head(side.as_bytes()), Ok(None));
    assert_eq!(head(br#"{"type":"last-prompt","uuid":"x"}"#), Ok(None));
    assert_eq!(head(br#"{"parentUuid":null,"type":"user"}"#), Ok(None));
    let long = format!(
        r#"{{"parentUuid":null,"type":"user","uuid":"{}"}}"#,
        "a".repeat(65)
    );
    assert_eq!(head(long.as_bytes()), Ok(None));
}

#[test]
fn a_line_of_the_conversation_whose_fields_do_not_read_is_unreadable() {
    let cut = br#"{"parentUuid":null,"type":"user","uuid":"a""#;
    assert_eq!(head(cut), Err(Unreadable));
    assert_eq!(head(b"{\"parentUuid\":"), Err(Unreadable));
    // Nested deeper than the fields are read.
    let deep = format!(
        r#"{{"parentUuid":null,"type":"user","toolUseResult":{}{},"uuid":"{}"}}"#,
        "[".repeat(200),
        "]".repeat(200),
        uuid(2)
    );
    assert_eq!(head(deep.as_bytes()), Err(Unreadable));
}

#[test]
fn a_compaction_follows_the_line_before_it() {
    let line = format!(
        r#"{{"parentUuid":null,"logicalParentUuid":"{}","type":"system","subtype":"compact_boundary","compactMetadata":{{"trigger":"manual","preTokens":1200,"postTokens":300}},"uuid":"{}"}}"#,
        uuid(1),
        uuid(2)
    );
    let placed = head(line.as_bytes()).unwrap().unwrap();
    assert_eq!(placed.parent, Some(uuid(1)));
    assert_eq!(placed.shows, Shows::Compacted);
    assert_eq!(
        said(line.as_bytes(), Shows::Compacted),
        Ok(Some(Said::Compacted {
            pre: Some(1200),
            post: Some(300),
            uuid: Some(uuid(2)),
        }))
    );
}

#[test]
fn an_attachment_is_placed_and_shows_nothing() {
    let line = format!(
        r#"{{"parentUuid":"{}","type":"attachment","attachment":{{"type":"session_context","email":"someone@example.com"}},"uuid":"{}"}}"#,
        uuid(1),
        uuid(2)
    );
    let placed = head(line.as_bytes()).unwrap().unwrap();
    assert_eq!(placed.shows, Shows::Nothing);
    assert_eq!(said(line.as_bytes(), Shows::Nothing), Ok(None));
}

#[test]
fn a_line_shown_says_what_the_streams_would() {
    let lines: Vec<&str> = RECORDED.lines().collect();
    let said_of = |line: &str| {
        let shows = head(line.as_bytes()).unwrap().unwrap().shows;
        said(line.as_bytes(), shows).unwrap()
    };
    assert_eq!(
        said_of(lines[1]),
        Some(Said::Prompt {
            images: Default::default(),
            text: "Reply with the single word apple.".into(),
            uuid: Some(uuid(1)),
        })
    );
    let edit = lines
        .iter()
        .find(|line| line.contains(r#""lines":["-one","+two"]"#))
        .unwrap();
    let Some(Said::User(user)) = said_of(edit) else {
        panic!("not a result");
    };
    let result = &user.results[0];
    assert_eq!(result.changed, (1, 1));
    assert_eq!(result.patch[0].lines, ["-one", "+two"]);
    let thinking = lines
        .iter()
        .find(|line| line.contains("thinkingDurationMs"))
        .unwrap();
    let Some(Said::Assistant(message)) = said_of(thinking) else {
        panic!("not a message");
    };
    assert_eq!(
        message.blocks,
        [Block::Thinking {
            text: String::new(),
            millis: Some(310)
        }]
    );
    let write = lines
        .iter()
        .find(|line| line.contains(r#""name":"Write""#))
        .unwrap();
    let Some(Said::Assistant(message)) = said_of(write) else {
        panic!("not a message");
    };
    let Block::ToolUse { input, .. } = &message.blocks[0] else {
        panic!("not a call");
    };
    assert_eq!(input.path.as_deref(), Some("/w/proj/note.txt"));
    assert_ne!(**input, ToolInput::default());
}

#[test]
fn a_peer_is_its_own_and_a_line_that_does_not_read_says_so() {
    let peer = user_line(
        r#""turnOrigin":"peer","isMeta":true,"#,
        r#""Another session""#,
    );
    assert_eq!(
        said(peer.as_bytes(), Shows::Peer),
        Ok(Some(Said::Peer {
            peer: Peer {
                from: None,
                body: "Another session".into(),
            },
            uuid: Some(uuid(2)),
        }))
    );
    // A prompt with no text and no picture shows nothing; one of a picture alone shows it
    // (ADR 0231, step 8).
    let nothing = user_line(r#""promptSource":"sdk","#, r#"[{"type":"tool_reference"}]"#);
    assert_eq!(said(nothing.as_bytes(), Shows::Prompt), Ok(None));
    let image = user_line(r#""promptSource":"sdk","#, r#"[{"type":"image"}]"#);
    let Ok(Some(Said::Prompt { text, images, .. })) = said(image.as_bytes(), Shows::Prompt) else {
        panic!("a picture's prompt");
    };
    assert_eq!((text.as_str(), images.len()), ("", 1));
    assert_eq!(said(b"{\"parentUuid\":", Shows::Message), Err(Unreadable));
    assert_eq!(said(b"[]", Shows::Message), Err(Unreadable));
}

/// An attachment's line, `attachment` its value.
fn attachment_line(attachment: &str) -> String {
    format!(
        r#"{{"parentUuid":"{}","isSidechain":false,"attachment":{attachment},"type":"attachment","uuid":"{}"}}"#,
        uuid(1),
        uuid(2)
    )
}

#[test]
fn one_queued_while_a_turn_ran_is_read_of_its_origin_alone() {
    // As CLI 2.1.332 writes it.
    let queued = attachment_line(
        r#"{"type":"queued_command","prompt":"<cross-session-message from=\"uds:/s\">\nMid.\n</cross-session-message>","source_uuid":"s","commandMode":"prompt","origin":{"kind":"peer","from":"uds:/s","name":"probe","body":"Mid."},"isMeta":true}"#,
    );
    assert_eq!(shows(&queued), Some(Shows::Peer));
    assert_eq!(
        said(queued.as_bytes(), Shows::Peer),
        Ok(Some(Said::Peer {
            peer: Peer {
                from: Some("probe".into()),
                body: "Mid.".into(),
            },
            uuid: Some(uuid(2)),
        }))
    );
    // Its words are its origin's, never its prompt's.
    let no_body = attachment_line(
        r#"{"type":"queued_command","prompt":"words","commandMode":"prompt","origin":{"kind":"peer"}}"#,
    );
    let Ok(Some(Said::Peer { peer, .. })) = said(no_body.as_bytes(), Shows::Peer) else {
        panic!("not read");
    };
    assert_eq!(peer, Peer::default());
    // Any other attachment, or one of another kind, mode or origin, shows nothing.
    for other in [
        r#"{"type":"queued_command","prompt":"x","commandMode":"prompt"}"#,
        r#"{"type":"queued_command","prompt":"x","commandMode":"prompt","origin":{"kind":"human"}}"#,
        r#"{"type":"queued_command","prompt":"x","commandMode":"bash","origin":{"kind":"peer"}}"#,
        r#"{"type":"queued_command","prompt":"x","origin":{"kind":"peer"}}"#,
        r#"{"type":"instructions","origin":{"kind":"peer"}}"#,
        r#"{"type":"queued_command","commandMode":"prompt","origin":"peer"}"#,
        r#""queued_command""#,
        "null",
    ] {
        assert_eq!(
            shows(&attachment_line(other)),
            Some(Shows::Nothing),
            "{other}"
        );
    }
    // Read again as one, an attachment that is not one decodes nothing.
    let other = attachment_line(r#"{"type":"file","origin":{"kind":"peer","body":"x"}}"#);
    assert_eq!(said(other.as_bytes(), Shows::Peer), Ok(None));
    // On a line of another type, an attachment's field says nothing.
    let user = user_line(
        r#""attachment":{"type":"queued_command","commandMode":"prompt","origin":{"kind":"peer"}},"#,
        r#""Hi""#,
    );
    assert_eq!(shows(&user), Some(Shows::Message));
}

#[test]
fn the_words_of_one_are_never_what_makes_one() {
    let wrapped = r#""Another Claude session sent a message:\n<cross-session-message from=\"uds:/s\" from-name=\"x\">\nhi\n</cross-session-message>""#;
    // The person's message that holds them is the person's.
    let typed = user_line(r#""promptSource":"sdk","turnOrigin":"sdk","#, wrapped);
    assert_eq!(shows(&typed), Some(Shows::Prompt));
    // A tool's result that holds them is a result.
    let result = user_line(
        "",
        &format!(r#"[{{"type":"tool_result","tool_use_id":"t","content":{wrapped}}}]"#),
    );
    assert_eq!(shows(&result), Some(Shows::Message));
    // Tool results the transcript marks as another session's are results still.
    let marked_result = user_line(
        r#""turnOrigin":"peer","#,
        &format!(r#"[{{"type":"tool_result","tool_use_id":"t","content":{wrapped}}}]"#),
    );
    assert_eq!(shows(&marked_result), Some(Shows::Peer));
    let Ok(Some(Said::User(user))) = said(marked_result.as_bytes(), Shows::Peer) else {
        panic!("not results");
    };
    assert_eq!(user.results.len(), 1);
    // One the transcript marks, with no `origin` to name it, loses only the wrapper.
    let marked = user_line(
        r#""promptSource":"system","turnOrigin":"peer","isMeta":true,"#,
        wrapped,
    );
    assert_eq!(shows(&marked), Some(Shows::Peer));
    let Ok(Some(Said::Peer { peer, .. })) = said(marked.as_bytes(), Shows::Peer) else {
        panic!("not read");
    };
    assert_eq!(
        peer,
        Peer {
            from: None,
            body: "hi".into()
        }
    );
}

#[test]
fn a_directory_is_read_only_of_a_line_of_the_conversation() {
    let line = user_line(r#""cwd":"/w/proj","#, r#""Hi""#);
    assert_eq!(cwd(line.as_bytes()), Some(PathBuf::from("/w/proj")));
    assert_eq!(cwd(br#"{"type":"x","cwd":"/w/proj"}"#), None);
    let long = user_line(&format!(r#""cwd":"/{}","#, "a".repeat(5000)), r#""Hi""#);
    assert_eq!(cwd(long.as_bytes()), None);
}

/// A message of the person's that a turn read as it ran, as CLI 2.1.358 writes it.
const STEERED: &str = r#"{"type":"queued_command","prompt":"Also this\nand \"that\"","source_uuid":"00000000-0000-4000-8000-000000000090","delivery_id":"00000000-0000-4000-8000-000000000091","commandMode":"prompt","rowSource":"local","timestamp":"2026-12-26T13:30:48.945Z","hostsOwnTurn":true}"#;

#[test]
fn one_of_the_persons_that_a_turn_read_is_theirs_and_found_by_its_replays_id() {
    let line = attachment_line(STEERED);
    let head = head(line.as_bytes()).unwrap().unwrap();
    assert_eq!(head.shows, Shows::Steered);
    assert_eq!(
        head.alias.as_deref(),
        Some("00000000-0000-4000-8000-000000000090")
    );
    assert!(!head.shows.starts_turn());
    let steered = Said::Steered {
        text: "Also this\nand \"that\"".into(),
        uuid: Some(uuid(2)),
    };
    assert_eq!(said(line.as_bytes(), Shows::Steered), Ok(Some(steered)));
}

/// Its three marks each as the CLI writes them, or it shows nothing, as before.
#[test]
fn a_queued_line_that_is_not_marked_just_so_is_not_the_persons() {
    let row = r#""rowSource":"local","#;
    let mode = r#""commandMode":"prompt","#;
    let origin = |value: &str| (row.to_owned(), format!("{row}\"origin\":{value},"));
    let near = [
        (row.to_owned(), String::new()),
        (row.to_owned(), r#""rowSource":"remote","#.to_owned()),
        (row.to_owned(), r#""rowSource":"Local","#.to_owned()),
        (row.to_owned(), r#""rowSource":null,"#.to_owned()),
        (row.to_owned(), r#""rowSource":["local"],"#.to_owned()),
        (mode.to_owned(), String::new()),
        (mode.to_owned(), r#""commandMode":"bash","#.to_owned()),
        // What a task in the background says of itself.
        (
            mode.to_owned(),
            r#""commandMode":"task-notification","#.to_owned(),
        ),
        origin("null"),
        origin(r#"{"kind":"human"}"#),
        origin(r#"{"kind":"task-notification"}"#),
        origin(r#"{"kind":"channel"}"#),
        origin(r#""local""#),
        ("queued_command".to_owned(), "queued_note".to_owned()),
    ];
    for (from, to) in near {
        let other = STEERED.replacen(&from, &to, 1);
        assert_ne!(other, STEERED);
        let line = attachment_line(&other);
        assert_eq!(shows(&line), Some(Shows::Nothing), "{other}");
        // Read again as one, nothing of it is decoded.
        assert_eq!(said(line.as_bytes(), Shows::Steered), Ok(None), "{other}");
    }
    // Another session's stays its own, whatever its row's source.
    let (from, to) = origin(r#"{"kind":"peer","name":"p","body":"Mid."}"#);
    let peer = attachment_line(&STEERED.replacen(&from, &to, 1));
    assert_eq!(shows(&peer), Some(Shows::Peer));
    assert_eq!(said(peer.as_bytes(), Shows::Steered), Ok(None));
}

#[test]
fn one_of_the_persons_whose_text_does_not_read_shows_nothing() {
    let text = r#""prompt":"Also this\nand \"that\"","#;
    for other in [
        "",
        r#""prompt":null,"#,
        r#""prompt":[{"type":"text","text":"x"}],"#,
    ] {
        let line = attachment_line(&STEERED.replacen(text, other, 1));
        assert_eq!(shows(&line), Some(Shows::Steered), "{other}");
        assert_eq!(said(line.as_bytes(), Shows::Steered), Ok(None), "{other}");
    }
    // On a line of another type, the attachment's marks say nothing.
    let user = user_line(&format!(r#""attachment":{STEERED},"#), r#""Hi""#);
    assert_eq!(shows(&user), Some(Shows::Message));
    assert_eq!(said(user.as_bytes(), Shows::Steered), Ok(None));
}
