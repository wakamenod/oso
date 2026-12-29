//! The messages being sent (ADR 0165): what is drawn of them, and what each comes to.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.

use super::*;
use crate::sessions::driver::claude::wire::{steered, steering_message, user_message};
use crate::sessions::driver::event::Steer;
use crate::sessions::native::render::sending_rows;

fn rows() -> Rows {
    Rows::new(PathBuf::from("/w"))
}

fn replay(text: &str) -> String {
    serde_json::json!({"type": "user", "isReplay": true, "message": {"content": text}}).to_string()
}

fn replay_of(text: &str, id: &str) -> String {
    let line = serde_json::json!({
        "type": "user", "isReplay": true, "uuid": id, "message": {"content": text}
    });
    line.to_string()
}

fn sending(rows: &Rows) -> String {
    sending_rows(rows, "claude").text
}

const RESULT: &str = r#"{"type":"result","subtype":"success","duration_ms":900}"#;

#[test]
fn a_message_is_being_sent_until_its_replay() {
    let mut rows = rows();
    assert_eq!(sending(&rows), "");
    assert_eq!(rows.sent("Fix\n\nit"), None);
    // No row of it yet, and what it shows is none of a prompt's.
    assert!(rows.rows().is_empty());
    assert_eq!(sending(&rows), "… Fix\n\n  it\n");
    let faces = sending_rows(&rows, "claude").faces;
    let whole = sending(&rows).len();
    assert_eq!(faces, [(0..whole, Face::Dim)]);
    // What comes meanwhile is above it, and sets it apart.
    read(&mut rows, &replay("from elsewhere"));
    assert_eq!(sending(&rows), "\n… Fix\n\n  it\n");
    read(&mut rows, &replay("Fix\n\nit"));
    assert_eq!(sending(&rows), "");
    assert_eq!(shown(&rows), "  from elsewhere\n\n〉Fix\n\n  it\n");
}

#[test]
fn one_not_confirmed_says_so_and_is_confirmed_late() {
    let mut rows = rows();
    let _ = rows.sent("Fix it");
    let _ = rows.sent_brief("Go", "session a\n〉 me");
    read(&mut rows, RESULT);
    assert_eq!(
        sending(&rows),
        "✗ Fix it\n  claude did not say it took this: M-p in the composer brings it back\n\n\
         ✗@ from session a 〉 me\n  Go\n  claude did not say it took this\n"
    );
    // Another's turn, as one from claude.ai, is not theirs; the next one sent has its own.
    read(
        &mut rows,
        r#"{"type":"system","subtype":"status","status":"requesting"}"#,
    );
    let _ = rows.sent("Next");
    let sent = sending(&rows);
    assert!(sent.starts_with("✗ Fix it\n") && sent.ends_with("\n\n… Next\n"));
    read(&mut rows, &replay("Fix it"));
    assert!(shown(&rows).ends_with("\n〉Fix it\n"));
    assert!(sending(&rows).starts_with("\n✗@ from session a"));
}

/// One that is a command, once the list says so, is never replayed: its row is there.
#[test]
fn a_command_sent_before_the_list_came_is_its_row_once_it_did() {
    let mut rows = rows();
    let _ = rows.sent("/init");
    let _ = rows.sent_brief("/review", "session a");
    let _ = rows.sent("Go");
    assert_eq!(rows.sending_commands(1, |_| false), []);
    let changes = rows.sending_commands(2, |text| text.starts_with('/'));
    assert_eq!(changes, [RowChange::Added(0), RowChange::Added(1)]);
    assert_eq!(shown(&rows), "〉/init\n\n@ from session a\n  /review\n");
    assert_eq!(sending(&rows), "\n… Go\n");
}

/// Of two alike, the first is confirmed first, and the other still waits.
#[test]
fn two_alike_are_confirmed_one_each() {
    let mut rows = rows();
    for _ in 0..2 {
        let _ = rows.sent("Go on");
    }
    for left in [1, 0] {
        read(&mut rows, &replay("Go on"));
        assert_eq!(rows.sending().len(), left);
    }
    assert_eq!(shown(&rows), "〉Go on\n\n〉Go on\n");
    read(&mut rows, &replay("Go on"));
    assert!(shown(&rows).ends_with("\n\n  Go on\n"), "not oso's");
}

/// A list that comes after its turn says nothing of it, and one looked up in is not again.
#[test]
fn a_later_list_makes_no_row_of_one_whose_turn_ended() {
    let mut rows = rows();
    let _ = rows.sent("/deploy");
    read(&mut rows, RESULT);
    assert_eq!(rows.sending_commands(1, |_| true), []);
    let _ = rows.sent("/ship");
    let looked_up = |_: &str| panic!("the same version");
    assert_eq!(rows.sending_commands(1, looked_up), []);
    let _ = rows.sent("Go");
    read(&mut rows, &replay("Go"));
    assert!(shown(&rows).contains("  Not confirmed by claude: /deploy\n"));
}

/// A text's own lines read as no note of oso's.
#[test]
fn a_notes_text_is_further_in_than_its_words() {
    let mut rows = rows();
    let _ = rows.sent_brief("Do it\n\nNot confirmed by claude: x", "session a");
    rows.sending_ended(false);
    assert_eq!(
        shown(&rows),
        "  Not confirmed by claude, which ended: a message from session a: Do it\n    \n    \
         Not confirmed by claude: x\n"
    );
}

/// Of two alike, the replay is of the one whose turn it is.
#[test]
fn one_sent_again_is_the_one_confirmed() {
    let mut rows = rows();
    let _ = rows.sent("Go on");
    read(&mut rows, RESULT);
    let _ = rows.sent("Go on");
    read(&mut rows, &replay("Go on"));
    assert_eq!(rows.sending().len(), 0);
    assert!(shown(&rows).ends_with("\n  Not confirmed by claude: Go on\n\n〉Go on\n"));
}

/// What a start sent is not the person's to have back.
#[test]
fn a_first_message_does_not_go_back() {
    let mut rows = rows();
    let _ = rows.sent_first("Take over");
    assert_eq!(sending(&rows), "… Take over\n");
    assert_eq!(rows.sending_back(), None);
    read(&mut rows, RESULT);
    let said = sending(&rows);
    assert!(said.ends_with("did not say it took this\n"), "{said}");
    read(&mut rows, &replay("Take over"));
    assert!(shown(&rows).ends_with("\n〉Take over\n"));
}

/// Nothing from elsewhere confirms one, whatever it says.
#[test]
fn only_its_own_replay_confirms_one() {
    let mut rows = rows();
    let _ = rows.sent("Go");
    for line in [
        r#"{"type":"user","message":{"content":"Go"}}"#,
        r#"{"type":"user","isReplay":true,"isSynthetic":true,"message":{"content":"Go"}}"#,
        r#"{"type":"user","isReplay":true,"isMeta":true,"message":{"content":"Go"}}"#,
        r#"{"type":"user","isReplay":true,"parent_tool_use_id":"t","message":{"content":"Go"}}"#,
        r#"{"type":"system","subtype":"status","status":"requesting"}"#,
    ] {
        read(&mut rows, line);
        assert_eq!(rows.sending().len(), 1, "{line}");
    }
    for came in [
        crate::sessions::driver::event::incoming::Came::Elsewhere,
        crate::sessions::driver::event::incoming::Came::Remote,
    ] {
        let mut event = parse(replay("Go").as_bytes());
        if let Event::User { message, .. } = &mut event {
            message.came = came;
        }
        rows.apply(event);
        assert_eq!(rows.sending().len(), 1);
    }
    assert!(!shown(&rows).contains('〉'));
}

/// The note of one that a later message's replay passed over stands before that message.
#[test]
fn one_passed_over_is_a_note() {
    let mut rows = rows();
    let version = rows.sending_version();
    let _ = rows.sent("/later");
    let _ = rows.sent("Fix it");
    let changes = read(&mut rows, &replay("Fix it"));
    assert_eq!(changes, [RowChange::Added(0), RowChange::Added(1)]);
    assert_eq!(
        shown(&rows),
        "  Not confirmed by claude: /later\n\n〉Fix it\n"
    );
    assert_eq!(rows.sending().len(), 0);
    assert!(rows.sending_version() > version);
    // As many wait as may: the oldest is one too, none is dropped unsaid.
    for at in 0..8 {
        assert_eq!(rows.sent(&format!("m{at}")), None);
    }
    assert_eq!(rows.sent("last"), Some(RowChange::Added(2)));
    assert!(shown(&rows).ends_with("\n  Not confirmed by claude: m0\n"));
    assert_eq!(rows.sending().len(), 8);
}

/// At the process's end none waits any more, and the person's newest goes back to them, but none
/// whose own turn ended before, as it may have run.
#[test]
fn what_waits_at_the_end_is_said() {
    let with = |back| {
        let mut rows = rows();
        let _ = rows.sent("one");
        let _ = rows.sent("two");
        let _ = rows.sent_brief("brief", "session a\n〉 me");
        assert_eq!(rows.sending_back(), Some("two"));
        let version = rows.sending_version();
        assert_eq!(rows.sending_ended(back).len(), 3);
        assert!(rows.sending_version() > version);
        // A replay that comes later is not oso's.
        read(&mut rows, &replay("two"));
        shown(&rows)
    };
    assert_eq!(
        with(true),
        "  Not confirmed by claude, which ended: one\n\n  \
         Not confirmed by claude, which ended, and back in the composer: two\n\n  \
         Not confirmed by claude, which ended: a message from session a 〉 me: brief\n\n  two\n"
    );
    assert!(!with(false).contains("back"));
    let mut rows = rows();
    let _ = rows.sent_brief("brief", "session a");
    let _ = rows.sent("old");
    read(&mut rows, RESULT);
    assert_eq!(rows.sending_back(), None);
}

#[test]
fn oso_s_wake_is_its_own_row_never_the_persons() {
    use crate::sessions::wake::notice::HEADER;
    let wake = format!("{HEADER}\n- fix-login: turn ended.\n- docs-pass: failed: API error.");
    let mut rows = rows();
    assert_eq!(
        rows.sent_wake(&wake, "fix-login ended, docs-pass failed"),
        None
    );
    assert_eq!(
        sending(&rows),
        "… Woken by oso · fix-login ended, docs-pass failed\n"
    );
    read(&mut rows, &replay(&wake));
    assert_eq!(sending(&rows), "");
    assert_eq!(
        shown(&rows),
        "▸ Woken by oso · fix-login ended, docs-pass failed\n"
    );
    assert!(matches!(&rows.rows()[0].kind, Kind::Wake { .. }));
    // Not confirmed, it is not the person's to have back.
    let mut rows = Rows::new(PathBuf::from("/w"));
    let _ = rows.sent_wake(&wake, "fix-login ended");
    read(&mut rows, RESULT);
    assert_eq!(
        sending(&rows),
        "✗ Woken by oso · fix-login ended\n  claude did not say it took this\n"
    );
    // One a restart carried, with no words kept, is still oso's, by its header.
    let mut rows = Rows::new(PathBuf::from("/w"));
    let _ = rows.sent(&wake);
    read(&mut rows, &replay(&wake));
    assert_eq!(shown(&rows), "▸ Woken by oso · fix-login: turn ended.…\n");
}

/// By the line only oso writes first, live and once the conversation is loaded (ADR 0370).
#[test]
fn another_agents_message_is_its_own_row_never_the_persons() {
    use crate::sessions::driver::Driver;
    use crate::sessions::driver::claude::wire::transcript::Said;
    use crate::sessions::tools::message::{Sender, given};
    let given = given(
        Driver::Opencode,
        Sender::Orchestrator,
        "orch",
        "0123456789",
        "Fix\nthat",
    );
    let its = |rows: &Rows| match &rows.rows()[0].kind {
        Kind::Peer { from, body } => (from.clone(), body.clone()),
        other => panic!("{other:?}"),
    };
    let expected = (Some("orch".to_owned()), "Fix\nthat".to_owned());
    let mut rows = rows();
    assert_eq!(rows.sent_first(&given), None);
    assert_eq!(sending(&rows), "…@ from orch\n  Fix\n  that\n");
    assert_eq!(rows.sending_back(), None, "nothing for the composer");
    read(&mut rows, &replay(&given));
    assert_eq!(sending(&rows), "");
    assert_eq!(its(&rows), expected);
    let mut loaded = Rows::new(PathBuf::from("/w"));
    let said = Said::Prompt {
        text: given.clone(),
        uuid: None,
        images: Default::default(),
    };
    let _ = loaded.past(vec![said], true);
    assert_eq!(its(&loaded), expected);
    // Refused before it was read, it waits for no replay and is no failure: it will be sent again.
    let mut rows = Rows::new(PathBuf::from("/w"));
    let _ = rows.sent_first(&given);
    rows.not_taken(&given);
    read(&mut rows, RESULT);
    assert_eq!(sending(&rows), "");
}

/// One sent into the turn under way (ADR 0303) that the turn ended before reading is the next's,
/// and unconfirmed only once that ended too.
#[test]
fn a_steer_waits_for_the_next_turns_end() {
    let mut rows = rows();
    let _ = rows.sent("Go");
    let _ = rows.steered("Also this", "id-1");
    assert_eq!(sending(&rows), "… Go\n\n↳ Also this\n");
    read(&mut rows, RESULT);
    let shown = sending(&rows);
    assert!(
        shown.contains("✗ Go\n") && shown.ends_with("\n↳ Also this\n"),
        "{shown}"
    );
    assert_eq!(rows.sending_back(), Some("Also this"));
    read(&mut rows, RESULT);
    assert!(sending(&rows).contains("✗ Also this\n"));
    assert_eq!(rows.sending_back(), None);
}

/// Read while the turn runs, it starts a part of it, each of which folds on its own; read by the
/// next turn, it starts that one.
#[test]
fn a_steer_that_was_read_splits_the_turn_under_way() {
    let call = |id: &str| {
        format!(
            r#"{{"type":"assistant","message":{{"id":"m{id}","content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"ls"}}}}]}}}}"#
        )
    };
    let anchors = |rows: &Rows| -> Vec<String> {
        (rows.rows().iter())
            .filter(|row| row.worked.is_some())
            .map(|row| match &row.kind {
                Kind::Prompt(text) => text.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    let mut rows = rows();
    let _ = rows.sent("Go");
    read(&mut rows, &replay("Go"));
    read(&mut rows, &call("a"));
    let _ = rows.steered("Also this", "id-1");
    read(&mut rows, &replay_of("Also this", "id-1"));
    assert_eq!(sending(&rows), "");
    read(&mut rows, &call("b"));
    let _ = rows.steered("And that", "id-2");
    read(&mut rows, RESULT);
    assert_eq!(anchors(&rows), ["Go", "Also this"]);
    read(&mut rows, &replay_of("And that", "id-2"));
    read(&mut rows, &call("c"));
    read(&mut rows, RESULT);
    assert_eq!(anchors(&rows), ["Go", "Also this", "And that"]);
}

/// No steer pushes out one that waits.
#[test]
fn only_so_many_steers_wait() {
    let mut rows = rows();
    let mut sent = 0;
    while rows.may_steer() {
        assert_eq!(rows.steered("s", &format!("id-{sent}")), None);
        sent += 1;
    }
    assert_eq!((sent, rows.sending().len()), (8, 8));
    read(&mut rows, &replay_of("s", "id-0"));
    assert!(rows.may_steer());
}

/// Two that the turn ended before reading come back as one text under the second's id (measured,
/// CLI 2.1.358): each is its own row, of its own text, once.
#[test]
fn steers_read_at_once_are_a_row_each() {
    let init = r#"{"type":"system","subtype":"init","user_message_uuids":["id-1","id-2"]}"#;
    let lines = [
        replay_of("Also this", "id-1"),
        init.to_owned(),
        replay_of("Also this\nAnd that", "id-2"),
        r#"{"type":"result","subtype":"success","user_message_uuids":["id-1","id-2"]}"#.to_owned(),
    ];
    // As measured, and with the first's own replay, or both, never sent.
    for left_out in [&lines[4..], &lines[..1], &lines[..3]] {
        let mut rows = rows();
        let _ = rows.steered("Also this", "id-1");
        let _ = rows.steered("And that", "id-2");
        read(&mut rows, RESULT);
        for line in lines.iter().filter(|line| !left_out.contains(line)) {
            read(&mut rows, line);
        }
        assert_eq!(sending(&rows), "");
        let prompts: Vec<_> = (rows.rows().iter())
            .filter_map(|row| match &row.kind {
                Kind::Prompt(text) => Some(text.as_str()),
                Kind::Note(note) => panic!("a note: {note}"),
                _ => None,
            })
            .collect();
        assert_eq!(prompts, ["Also this", "And that"]);
    }
}

/// The same text with no id, or another's, is not it; and its id with other words shows its own.
#[test]
fn a_steer_is_read_by_its_id_alone() {
    let mut rows = rows();
    let _ = rows.steered("Also this", "id-1");
    read(&mut rows, &replay("Also this"));
    read(&mut rows, &replay_of("Also this", "id-9"));
    assert!(sending(&rows).ends_with("↳ Also this\n"));
    let prompt = |rows: &Rows| {
        (rows.rows().iter())
            .any(|row| matches!(&row.kind, Kind::Prompt(text) if text == "Also this"))
    };
    assert!(!prompt(&rows));
    read(&mut rows, &replay_of("Other words", "id-1"));
    assert!(prompt(&rows) && sending(&rows).is_empty());
    assert!(!shown(&rows).contains("Other words"));
}

/// A later message that is confirmed passes no steer over: that waits for its id.
#[test]
fn a_later_message_passes_no_steer_over() {
    let mut rows = rows();
    let _ = rows.sent("Lost");
    let _ = rows.steered("Also this", "id-1");
    let _ = rows.sent("Next");
    read(&mut rows, &replay("Next"));
    assert_eq!(sending(&rows), "\n↳ Also this\n");
    assert!(shown(&rows).contains("Not confirmed by claude: Lost"));
}

/// Taken over from the oso before, a steer waits as it did there, for its id, through as many turns'
/// ends as were left to it.
#[test]
fn a_steer_taken_over_waits_as_it_did() {
    for next in [false, true] {
        let mut before = rows();
        let _ = before.sent("Plain");
        let _ = before.steered_before("Also this", "id-1", next);
        assert_eq!(
            before.sending_carried().collect::<Vec<_>>(),
            [("Plain", None), ("Also this", Some(("id-1", next)))]
        );
        read(&mut before, &replay_of("Also this", "id-1"));
        assert!(!before.steer_waits());
        assert!(shown(&before).contains("Also this"));
    }
}

#[test]
fn a_message_line_is_one_json_line() {
    let line = user_message("a \"quote\"\nand a newline");
    assert!(line.ends_with('\n'));
    assert_eq!(line.matches('\n').count(), 1);
    let value: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(value["message"]["content"], "a \"quote\"\nand a newline");
    assert_eq!(value["type"], "user");
    assert_eq!(value.get("priority"), None);
}

/// A steer is the same line but for its priority (ADR 0303, step 1).
#[test]
fn a_steering_line_is_a_message_to_be_read_next() {
    let text = "a \"quote\"\nand a newline";
    let read = |line: String| -> serde_json::Value {
        assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
        serde_json::from_str(line.trim_end()).unwrap()
    };
    let mut plain = read(user_message(text));
    plain["priority"] = "next".into();
    plain["uuid"] = "an id".into();
    assert_eq!(read(steering_message(text, "an id")), plain);
    let said = |line: String| steered(line.trim_end().as_bytes());
    assert_eq!(
        said(steering_message(text, "an id")),
        Some((text.to_owned(), "an id".to_owned()))
    );
    assert_eq!(said(user_message(text)), None);
}

/// Dropped by the person's stop, a steer says so until it is back in the composer, and is never
/// carried; the next message that is read makes it a note.
#[test]
fn a_steer_dropped_unread_says_so() {
    let mut rows = rows();
    let ids = |ids: &[&str]| -> Vec<String> { ids.iter().map(|&id| id.to_owned()).collect() };
    let _ = rows.steered("One", "id-1");
    let _ = rows.steered("Two", "id-2");
    let _ = rows.steered("Read", "id-3");
    assert_eq!(
        rows.steers_dropped(&ids(&["id-1", "id-2", "else"])),
        [("id-1", "One"), ("id-2", "Two")].map(|(id, text)| (id.to_owned(), text.to_owned()))
    );
    assert!(rows.steers_dropped(&ids(&["id-1"])).is_empty(), "said once");
    rows.steers_back(&ids(&["id-1"]));
    assert_eq!(
        sending(&rows),
        "✗ Two\n  stopped before claude read it: M-p in the composer brings it back\n\n↳ Read\n"
    );
    assert_eq!(rows.sending_carried().count(), 1);
    read(&mut rows, &replay_of("Read", "id-3"));
    assert!(sending(&rows).is_empty());
    assert!(shown(&rows).contains("Stopped before claude read it: Two"));
}

fn steer(rows: &mut Rows, steer: Steer) -> Vec<RowChange> {
    rows.apply(Event::Steer(steer))
}

/// On opencode one that joined the turn is the person's row, and a line under it says that it is unread, from a turn's
/// end until it is read (ADR 0341, step 8.4).
#[test]
fn one_that_joined_is_a_row_marked_until_it_is_read() {
    let id = || "steer-4".to_owned();
    let mut rows = rows();
    let _ = rows.steered("Also this", "steer-4");
    assert_eq!(sending(&rows), "↳ Also this\n");
    assert_eq!(steer(&mut rows, Steer::Joined(id())), [RowChange::Added(0)]);
    assert_eq!((sending(&rows), rows.steer_waits()), (String::new(), false));
    assert_eq!(shown(&rows), "〉Also this\n");
    let unread = |sure| Steer::Unread { id: id(), sure };
    assert_eq!(steer(&mut rows, unread(true)), [RowChange::Changed(0)]);
    let line = |words| format!("〉Also this\n  {words}\n");
    assert_eq!(
        shown(&rows),
        line("opencode reads this with your next message")
    );
    assert_eq!(rows.read_on(), [RowChange::Changed(0)]);
    assert_eq!(shown(&rows), "〉Also this\n");
    steer(&mut rows, unread(false));
    assert_eq!(shown(&rows), line("opencode may not have read this yet"));
    assert_eq!(steer(&mut rows, Steer::Read(id())), [RowChange::Changed(0)]);
    assert_eq!(shown(&rows), "〉Also this\n");
    assert_eq!(steer(&mut rows, unread(true)), []);
}

/// The next process gives its ids from the start again, and says nothing of what the one before had.
#[test]
fn the_process_after_gives_the_same_ids_again() {
    let mut rows = rows();
    let _ = rows.steered("one", "steer-4");
    steer(&mut rows, Steer::Joined("steer-4".to_owned()));
    assert_eq!(rows.process_ended(), [RowChange::Changed(0)]);
    let _ = rows.steered("two", "steer-4");
    assert!(rows.steer_waits());
    steer(&mut rows, Steer::Joined("steer-4".to_owned()));
    steer(&mut rows, Steer::Read("steer-4".to_owned()));
    assert_eq!(
        shown(&rows),
        "〉one\n  opencode may not have read this yet\n\n〉two\n"
    );
}

/// With no word of whether it was taken, it stands as unconfirmed, and is not sent again.
#[test]
fn one_opencode_does_not_answer_for_is_unconfirmed() {
    let mut rows = rows();
    let _ = rows.steered("Also this", "steer-4");
    steer(&mut rows, Steer::Unsaid("steer-4".to_owned()));
    assert!(sending(&rows).starts_with("✗ Also this\n"));
    assert!(!rows.steer_waits());
}

/// Those that joined and may be unread count among the most that wait.
#[test]
fn at_most_eight_may_be_unread() {
    let mut rows = rows();
    for at in 0..8 {
        assert!(rows.may_steer());
        let id = format!("steer-{at}");
        let _ = rows.steered("more", &id);
        steer(&mut rows, Steer::Joined(id));
    }
    assert!(!rows.may_steer());
    steer(&mut rows, Steer::Read("steer-0".to_owned()));
    assert!(rows.may_steer());
}
