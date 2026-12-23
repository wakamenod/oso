//! The pictures a tool's result and the person's message bring, as rows show them (ADR 0231,
//! step 8): a call that brought one opens on its label, past twelve a line says how many more,
//! and the person's show under their message, never folded away with the turn. A folded
//! turn's own calls' pictures show under its line (ADR 0200, as amended).
//!
//! Must not depend on: `app`, files or threads; the lines are made here, the pictures synthetic.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{call, read, shown};
use crate::carry::base64::base64;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::images::{Image, Images, Source};
use crate::sessions::native::render::{PictureLine, render};
use crate::sessions::native::rows::{Kind, RowChange, Rows};

pub(super) fn png(bytes: &[u8]) -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": base64(bytes)}})
}

/// A user line of one result of call `id`, whose content is `parts`.
pub(super) fn result(id: &str, parts: &[Value]) -> String {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": parts}
    ]}})
    .to_string()
}

#[test]
fn a_read_of_a_picture_opens_on_its_label_and_keeps_no_bytes() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(
        &mut rows,
        &call("m", "toolu_1", "Read", &json!({"file_path": "/w/shot.png"})),
    );
    read(&mut rows, &result("toolu_1", &[png(b"0123456789")]));
    let row = &rows.rows()[0];
    assert!(!row.folded, "it opens");
    let Kind::Tools(tools) = &row.kind else {
        panic!("a call's row");
    };
    let images = &tools[0].result.as_ref().unwrap().images;
    assert_eq!(images.read[0].name.as_deref(), Some("toolu_1-0.png"));
    let drawn = render(row, rows.directory(), 80);
    assert_eq!(
        drawn.text,
        "▾ ≡ Read                shot.png\n    image · shot.png · 10 B\n"
    );
    let label = drawn.text.find("    image").unwrap();
    assert_eq!(
        drawn.pictures,
        [(label..drawn.text.len() - 1, PictureLine::Shown(0))]
    );
}

#[test]
fn past_twelve_a_line_counts_the_rest_until_ret_shows_them() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, &call("m", "t", "mcp__shots__take", &json!({})));
    let parts: Vec<Value> = (0..14).map(|n| png(&[n])).collect();
    read(&mut rows, &result("t", &parts));
    let text = shown(&rows);
    assert!(
        text.ends_with("    12 of 14 images · t-0.png · 1 B\n    … 2 more images\n"),
        "{text}"
    );
    assert!(rows.show_all_images(0, None).is_some());
    assert!(rows.show_all_images(0, None).is_none(), "once");
    let text = shown(&rows);
    assert!(text.ends_with("    14 images · t-0.png · 1 B\n"), "{text}");
}

#[test]
fn a_rows_label_names_the_picture_point_went_to() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Show me");
    read(&mut rows, &call("m", "t", "mcp__shots__take", &json!({})));
    read(&mut rows, &result("t", &[png(b"a"), png(b"bc"), png(b"d")]));
    let call = rows.rows().len() - 1;
    let grid = 0..3;
    let change = rows.picture_at_point(call, (None, false), (&grid, 1));
    assert_eq!(change, Some(RowChange::Changed(call)));
    let text = shown(&rows);
    assert!(text.ends_with("    3 images · t-1.png · 2 B\n"), "{text}");
    // The folded turn's grid is one of its own, and keeps its picture as its line draws again.
    read(&mut rows, &reply("m2", "Here."));
    read(&mut rows, &ended());
    let text = shown(&rows);
    assert!(text.contains("\n  3 images · t-0.png · 1 B\n"), "{text}");
    let change = rows.picture_at_point(0, (None, true), (&grid, 2));
    assert_eq!(change, Some(RowChange::Changed(0)));
    let _ = rows.toggle_turn(0);
    let _ = rows.toggle_turn(0);
    let text = shown(&rows);
    assert!(text.contains("\n  3 images · t-2.png · 1 B\n"), "{text}");
    // No pictures, nothing to go to.
    assert_eq!(rows.picture_at_point(1, (Some(9), false), (&grid, 1)), None);
}

#[test]
fn the_persons_pictures_show_under_their_message() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let _ = rows.sent("Look");
    let replay = json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": [
        {"type": "text", "text": "Look"}, png(b"a")
    ]}});
    read(&mut rows, &replay.to_string());
    assert_eq!(shown(&rows), "〉Look\n  image · u-1-0.png · 1 B\n");
    // As read from the transcript, too, and a turn's line never folds them away.
    let mut rows = Rows::new(PathBuf::from("/w"));
    let mut images = Images::default();
    images.read.push(Image {
        source: Source::Unreadable,
        name: None,
        bytes: None,
        sent: None,
    });
    let Event::Message(called) =
        parse(call("m", "t", "Bash", &json!({"command": "ls"})).as_bytes())
    else {
        panic!("a call");
    };
    let said = vec![
        Said::Prompt {
            text: "Look".into(),
            uuid: Some("u-1".into()),
            images,
        },
        Said::Assistant(called),
    ];
    let _ = rows.past(said, true);
    let kinds: Vec<_> = (rows.rows().iter())
        .map(|row| std::mem::discriminant(&row.kind))
        .collect();
    assert_eq!(
        kinds[1],
        std::mem::discriminant(&Kind::Pictures(Images::default()))
    );
    assert!(!rows.rows()[1].hidden);
    let text = shown(&rows);
    assert!(text.starts_with("〉Look\n  image · unreadable\n"), "{text}");
}

/// The person's message `text`, as the CLI replays it.
pub(super) fn said(rows: &mut Rows, text: &str) {
    let _ = rows.sent(text);
    let replay = json!({"type": "user", "isReplay": true, "message": {"content": text}});
    read(rows, &replay.to_string());
}

pub(super) fn reply(id: &str, text: &str) -> String {
    json!({"type": "assistant", "message": {"id": id, "content": [{"type": "text", "text": text}]}})
        .to_string()
}

pub(super) fn ended() -> String {
    json!({"type": "result", "subtype": "success", "duration_ms": 2000}).to_string()
}

#[test]
fn a_folded_turn_shows_its_calls_pictures_under_its_line() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Show me");
    let shot = json!({"file_path": "/w/shot.png"});
    read(&mut rows, &call("m1", "toolu_1", "Read", &shot));
    read(&mut rows, &result("toolu_1", &[png(b"0123456789")]));
    read(&mut rows, &reply("m2", "Here."));
    read(&mut rows, &ended());
    let text = shown(&rows);
    assert!(
        text.starts_with(
            "〉Show me\n\n▸ Worked 2.0 s · 1 tool (Read 1)\n  image · shot.png · 10 B\n\n  Here.\n"
        ),
        "{text}"
    );
    // Its label is the turn's, where `RET` opens the kept file.
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    let label = drawn.text.find("  image").unwrap();
    assert_eq!(
        drawn.pictures,
        [(label..drawn.text.len() - 1, PictureLine::Turn(0))]
    );
    // Open, the turn shows it under its call alone.
    let _ = rows.toggle_turn(0);
    let text = shown(&rows);
    assert_eq!(text.matches("image · shot.png").count(), 1, "{text}");
    assert!(
        render(&rows.rows()[0], rows.directory(), 80)
            .pictures
            .is_empty()
    );
    assert!(text.contains("    image · shot.png · 10 B\n"), "{text}");
}

#[test]
fn past_twelve_a_folded_turn_counts_the_rest_of_all_its_calls() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Shots");
    for id in ["a", "b"] {
        read(
            &mut rows,
            &call(&format!("m-{id}"), id, "mcp__shots__take", &json!({})),
        );
        let parts: Vec<Value> = (0..8).map(|n| png(&[n])).collect();
        read(&mut rows, &result(id, &parts));
    }
    read(&mut rows, &reply("m", "Done."));
    read(&mut rows, &ended());
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    assert!(
        (drawn.text).ends_with("\n  12 of 16 images · a-0.png · 1 B\n  … 4 more images\n"),
        "{}",
        drawn.text
    );
    // In the order they came: the first call's eight, then four of the second's.
    let _ = rows.picture_at_point(0, (None, true), (&(0..12), 11));
    let text = render(&rows.rows()[0], rows.directory(), 80).text;
    assert!(text.contains("images · b-3.png · 1 B"), "{text}");
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    assert_eq!(
        drawn.pictures.last().map(|(_, line)| *line),
        Some(PictureLine::TurnMore)
    );
}

#[test]
fn a_subagents_pictures_stay_in_its_call() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Look into it");
    read(
        &mut rows,
        &call("m1", "task", "Task", &json!({"prompt": "look"})),
    );
    let mut nested: Value = serde_json::from_str(&call(
        "m2",
        "inner",
        "Read",
        &json!({"file_path": "/w/s.png"}),
    ))
    .unwrap();
    nested["parent_tool_use_id"] = json!("task");
    read(&mut rows, &nested.to_string());
    let mut seen: Value = serde_json::from_str(&result("inner", &[png(b"x")])).unwrap();
    seen["parent_tool_use_id"] = json!("task");
    read(&mut rows, &seen.to_string());
    read(
        &mut rows,
        &result("task", &[json!({"type": "text", "text": "seen"})]),
    );
    read(&mut rows, &reply("m3", "Looked."));
    read(&mut rows, &ended());
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    assert!(drawn.text.contains("▸ Worked"), "{}", drawn.text);
    assert!(drawn.pictures.is_empty(), "{}", drawn.text);
}

#[test]
fn a_result_that_comes_after_the_fold_shows_under_its_line() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Shoot");
    read(
        &mut rows,
        &call("m1", "late", "mcp__shots__take", &json!({})),
    );
    read(&mut rows, &reply("m2", "Taking it."));
    read(&mut rows, &ended());
    assert!(
        render(&rows.rows()[0], rows.directory(), 80)
            .pictures
            .is_empty()
    );
    let changes = read(&mut rows, &result("late", &[png(b"late")]));
    assert!(changes.contains(&RowChange::Changed(0)), "{changes:?}");
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    assert!(
        drawn.text.contains("  image · late-0.png · 4 B\n"),
        "{}",
        drawn.text
    );
    // Once: it changes nothing again.
    let again = read(&mut rows, &result("late", &[png(b"late")]));
    assert!(!again.contains(&RowChange::Changed(0)), "{again:?}");
}

#[test]
fn an_earlier_turn_read_from_its_transcript_shows_them_too() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let Event::Message(called) =
        parse(call("m", "toolu_1", "Read", &json!({"file_path": "/w/mock.png"})).as_bytes())
    else {
        panic!("a call");
    };
    let Event::User {
        message: answered, ..
    } = parse(result("toolu_1", &[png(b"mock")]).as_bytes())
    else {
        panic!("a result");
    };
    let Event::Message(replied) = parse(reply("m2", "A mockup.").as_bytes()) else {
        panic!("a reply");
    };
    let said = vec![
        Said::Prompt {
            text: "Mock it".into(),
            uuid: None,
            images: Images::default(),
        },
        Said::Assistant(called),
        Said::User(answered),
        Said::Assistant(replied),
    ];
    let _ = rows.past(said, false);
    let text = shown(&rows);
    assert!(
        text.contains("▸ Worked · 1 tool (Read 1)\n  image · mock.png · 4 B\n\n  A mockup."),
        "{text}"
    );
}
