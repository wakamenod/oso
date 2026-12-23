//! The files a `SendUserFile` call sends, as rows show them (ADR 0318): its input read, its
//! caption, pictures and cards under the call once the reader's answer lands, and under a
//! folded turn's line ahead of its other pictures.
//!
//! Must not depend on: `app`, files or threads; the lines are made here, the reader's answers
//! synthetic.

use std::path::PathBuf;

use oso_platform::clipboard::ImageKind;
use serde_json::json;

use super::pictures::{ended, png, reply, result, said};
use super::{call, read, shown};
use crate::sessions::driver::claude::wire::tools::decode;
use crate::sessions::driver::event::call::{MAX_SENT, Sent};
use crate::sessions::driver::event::images::{Image, Images, SentFrom, Source, Why};
use crate::sessions::native::render::{PictureLine, render};
use crate::sessions::native::rows::{Kind, RowChange, Rows, ToolState};

/// A file sent from `path`: a picture kept as `name` of `len` bytes, or else a card.
fn sent(path: &str, picture: Option<(&str, usize)>, caption: Option<&str>) -> Image {
    let (source, name) = match picture {
        Some((name, len)) => (
            Source::Data {
                kind: ImageKind::Png,
                len,
            },
            Some(name.to_owned()),
        ),
        None => (
            Source::File {
                len: Some(8),
                why: None,
            },
            None,
        ),
    };
    Image {
        source,
        name,
        bytes: None,
        sent: Some(Box::new(SentFrom {
            path: path.to_owned(),
            caption: caption.map(str::to_owned),
        })),
    }
}

fn sending(files: &[&str], caption: &str) -> String {
    call(
        "m-send",
        "send",
        "SendUserFile",
        &json!({"files": files, "caption": caption, "status": "normal", "display": "render"}),
    )
}

/// What the CLI says of a delivery, which nothing reads but whether it is an error.
fn delivered(id: &str) -> String {
    result(
        id,
        &[json!({"type": "text", "text": "1 file delivered to user."})],
    )
}

#[test]
fn its_input_gives_the_files_the_caption_and_attach() {
    let input = decode(
        "SendUserFile",
        Some(&json!({"files": ["/t/a.png", 7, "b.md"], "caption": "Before", "display": "attach"})),
    );
    assert_eq!(input.text.as_deref(), Some("Before"));
    assert_eq!(
        input.sent.as_deref(),
        Some(&Sent {
            files: vec!["/t/a.png".to_owned(), "b.md".to_owned()],
            more: 0,
            caption: Some("Before".to_owned()),
            attach: true,
        })
    );
    // With no caption, its line gives the first file; past the most, how many more.
    let many: Vec<String> = (0..MAX_SENT + 2).map(|n| format!("/t/{n}.png")).collect();
    let input = decode(
        "SendUserFile",
        Some(&json!({"files": many, "caption": " "})),
    );
    assert_eq!(input.text.as_deref(), Some("/t/0.png"));
    let sent = input.sent.unwrap();
    assert_eq!((sent.files.len(), sent.more), (MAX_SENT, 2));
    assert_eq!(sent.caption, None);
    assert!(!sent.attach);
}

#[test]
fn the_call_shows_its_caption_then_its_files_once_read() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(
        &mut rows,
        &sending(&["/t/shot.png", "notes.md"], "the failing row"),
    );
    read(&mut rows, &delivered("send"));
    let Kind::Tools(tools) = &rows.rows()[0].kind else {
        panic!("a call's row");
    };
    assert_eq!(tools[0].state, ToolState::Done);
    let files = Images {
        read: vec![
            sent(
                "/t/shot.png",
                Some(("send-sent-0.png", 10)),
                Some("the failing row"),
            ),
            sent("notes.md", None, None),
        ],
        unread: 0,
        ..Images::default()
    };
    let changes = rows.files_sent("send", files);
    assert_eq!(changes, [RowChange::Changed(0)]);
    let row = &rows.rows()[0];
    assert!(!row.folded, "it opens on them");
    let drawn = render(row, rows.directory(), 80);
    assert!(
        drawn.text.ends_with(
            "    sent · the failing row\n    image · shot.png · 10 B\n    file · notes.md · 8 B\n"
        ),
        "{}",
        drawn.text
    );
    // The caption is no label line; the picture and the card are.
    let lines: Vec<_> = drawn.pictures.iter().map(|(_, line)| *line).collect();
    assert_eq!(lines, [PictureLine::Shown(0), PictureLine::Shown(1)]);
}

#[test]
fn a_card_says_why_it_is_no_picture() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, &sending(&["/t/a.png", "//h/b.png"], ""));
    read(&mut rows, &delivered("send"));
    let card = |path: &str, why| Image {
        source: Source::File { len: None, why },
        ..sent(path, None, None)
    };
    let files = Images {
        read: vec![
            card("/t/a.png", Some(Why::NoLongerKept)),
            card("//h/b.png", Some(Why::Elsewhere)),
        ],
        unread: 2,
        ..Images::default()
    };
    let _ = rows.files_sent("send", files);
    let text = shown(&rows);
    assert!(
        text.ends_with(
            "    file · /t/a.png · no longer kept\n    file · //h/b.png · on another computer\n    \
             … 2 more files, not read\n"
        ),
        "{text}"
    );
}

#[test]
fn past_six_the_line_counts_files() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, &sending(&["a"], ""));
    read(&mut rows, &delivered("send"));
    let files = Images {
        read: (0..14)
            .map(|n| sent(&format!("{n}.md"), None, None))
            .collect(),
        unread: 0,
        ..Images::default()
    };
    let _ = rows.files_sent("send", files);
    let text = shown(&rows);
    assert_eq!(text.matches("file · ").count(), 12, "{text}");
    assert!(text.ends_with("    … 2 more files\n"), "{text}");
}

#[test]
fn a_folded_turn_shows_its_sent_files_first() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Render it");
    let shot = json!({"file_path": "/w/before.png"});
    read(&mut rows, &call("m1", "toolu_1", "Read", &shot));
    read(&mut rows, &result("toolu_1", &[png(b"0123456789")]));
    read(&mut rows, &sending(&["/t/after.png"], "after"));
    read(&mut rows, &delivered("send"));
    read(&mut rows, &reply("m2", "Done."));
    read(&mut rows, &ended());
    // The reader's answer comes after the fold.
    let files = Images {
        read: vec![sent(
            "/t/after.png",
            Some(("send-sent-0.png", 4)),
            Some("after"),
        )],
        unread: 0,
        ..Images::default()
    };
    let changes = rows.files_sent("send", files);
    assert!(changes.contains(&RowChange::Changed(0)), "{changes:?}");
    let drawn = render(&rows.rows()[0], rows.directory(), 80);
    assert!(
        drawn
            .text
            .contains("\n  sent · after\n  2 images · after.png · 4 B\n"),
        "{}",
        drawn.text
    );
    let lines: Vec<_> = drawn.pictures.iter().map(|(_, line)| *line).collect();
    assert_eq!(lines, [PictureLine::TurnGrid { first: 0, count: 2 }]);
}

#[test]
fn a_failed_call_is_given_nothing_to_show() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, &sending(&["/t/a.png"], ""));
    let mut failed: serde_json::Value = serde_json::from_str(&delivered("send")).unwrap();
    failed["message"]["content"][0]["is_error"] = json!(true);
    read(&mut rows, &failed.to_string());
    let Kind::Tools(tools) = &rows.rows()[0].kind else {
        panic!("a call's row");
    };
    // The app sends only a call that is done to be read.
    assert_eq!(tools[0].state, ToolState::Failed);
    // And a call no row holds takes nothing.
    assert!(rows.files_sent("other", Images::default()).is_empty());
}
