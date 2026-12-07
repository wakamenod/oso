//! The pictures a tool's result and the person's message bring, as rows show them (ADR 0231,
//! step 8): a call that brought one opens on its label, past six a line says how many more,
//! and the person's show under their message, never folded away with the turn.
//!
//! Must not depend on: `app`, files or threads; the lines are made here, the pictures synthetic.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{call, read, shown};
use crate::carry::base64::base64;
use crate::sessions::native::render::{PictureLine, render};
use crate::sessions::native::rows::{Kind, Rows};
use crate::sessions::native::wire::images::{Image, Images, Source};
use crate::sessions::native::wire::transcript::Said;
use crate::sessions::native::wire::{Event, parse};

fn png(bytes: &[u8]) -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": base64(bytes)}})
}

/// A user line of one result of call `id`, whose content is `parts`.
fn result(id: &str, parts: &[Value]) -> String {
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
        "▾ ≡ Read · shot.png\n    image · shot.png · 10 B\n"
    );
    let label = drawn.text.find("    image").unwrap();
    assert_eq!(
        drawn.pictures,
        [(label..drawn.text.len() - 1, PictureLine::Shown(0))]
    );
}

#[test]
fn past_six_a_line_counts_the_rest_until_ret_shows_them() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, &call("m", "t", "mcp__shots__take", &json!({})));
    let parts: Vec<Value> = (0..8).map(|n| png(&[n])).collect();
    read(&mut rows, &result("t", &parts));
    let text = shown(&rows);
    assert_eq!(text.matches("image · t-").count(), 6);
    assert!(text.ends_with("    … 2 more images\n"), "{text}");
    assert!(rows.show_all_images(0, None).is_some());
    assert!(rows.show_all_images(0, None).is_none(), "once");
    let text = shown(&rows);
    assert_eq!(text.matches("image · t-").count(), 8);
    assert!(!text.contains("more images"));
}

#[test]
fn the_persons_pictures_show_under_their_message() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let _ = rows.sent("Look");
    let replay = json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": [
        {"type": "text", "text": "Look"}, png(b"a")
    ]}});
    read(&mut rows, &replay.to_string());
    assert_eq!(shown(&rows), "〉 Look\n   image · u-1-0.png · 1 B\n");
    // As read from the transcript, too, and a turn's line never folds them away.
    let mut rows = Rows::new(PathBuf::from("/w"));
    let mut images = Images::default();
    images.read.push(Image {
        source: Source::Unreadable,
        name: None,
        bytes: None,
    });
    let Event::Assistant(called) =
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
    assert!(
        text.starts_with("〉 Look\n   image · unreadable\n"),
        "{text}"
    );
}
