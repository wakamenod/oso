//! Files a native session's `SendUserFile` call sends the person (ADR 0318), with the fake
//! `claude -p`: a call sends a PNG by its absolute path and a Markdown file by a path relative to
//! the session's directory, with a caption. The caption shows, the PNG is copied into the
//! session's private directory and shows as a picture, the Markdown file as a card, and `RET` on
//! the card opens it beside the session. The copy is a snapshot: a later change to the file
//! changes nothing kept. Once the turn ends and folds, the caption and the picture stay in sight
//! under its line, before the turn's other pictures.
//!
//! Must not depend on: the app's internals, or what the reader's and rows' tests cover: the
//! checks, the bounds and a turn read from the transcript.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::image::kept;
use super::pictures::{FOLD, after, blocks, folding_fake, png, side_shown, started};
use super::{Flow, MESSAGE, text, untimed};

/// The picture's size and colour.
const SIZE: (u32, u32) = (48, 29);
const COLOUR: [u8; 3] = [40, 160, 60];

/// The id of the `SendUserFile` call.
const CALL: &str = "toolu_e2esend";

/// The caption the call gives.
const CAPTION: &str = "the render";

/// The card's file, relative to the session's directory, and its text.
const REPORT: (&str, &str) = ("report.md", "# Report\n");

/// What the fake prints: the person's message replayed, then a `SendUserFile` call of the PNG at
/// `picture`, absolute, and of [`REPORT`], relative, and its result, which nothing reads but
/// whether it is an error. No turn's result: the turn stays open, its rows in sight.
fn stream(picture: &Path) -> String {
    let files = [picture.display().to_string(), REPORT.0.to_owned()];
    let input =
        json!({"files": files, "caption": CAPTION, "status": "normal", "display": "render"});
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": CALL, "name": "SendUserFile", "input": input},
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": CALL, "content": [
                {"type": "text", "text": "2 files delivered to user."},
            ]},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// The picture kept for the flow's session, once it is there: a private file of `picture`'s
/// bytes, named by the call's id.
fn kept_privately(flow: &Flow, picture: &[u8]) -> std::path::PathBuf {
    let deadline = Instant::now() + Duration::from_secs(10);
    let files = loop {
        let files = kept(flow);
        if !files.is_empty() || Instant::now() > deadline {
            break files;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let names: Vec<String> = (files.iter())
        .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [format!("{CALL}-sent-0.png")]);
    assert_eq!(fs::read(&files[0]).unwrap(), picture);
    let mode = fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    files[0].clone()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_sent_picture_shows_kept_privately_and_a_sent_files_card_opens() {
    let picture = png(SIZE, COLOUR);
    // The stream names the picture by its absolute path, which only the flow's scratch knows.
    let flow = Flow::with("native-sent-files", &folding_fake(), "");
    let at = flow.scratch.path().join("out").join("render.png");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, &picture).unwrap();
    fs::write(flow.project.join(REPORT.0), REPORT.1).unwrap();
    flow.scratch.write("stream.jsonl", stream(&at).as_bytes());
    let mut app = started(&flow);

    // The caption, then the picture by its file's name, then the card by its path as written.
    let state = app.wait_for("the sent files", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("file · report.md")
    });
    let shown = text(&state);
    let size = format!("{:.1} KiB", picture.len() as f64 / 1024.0);
    assert!(
        shown.contains(&format!(
            "    sent · {CAPTION}\n    image · render.png · {size}\n    file · {} · {} B\n",
            REPORT.0,
            REPORT.1.len()
        )),
        "{shown}"
    );

    // Kept privately, and a snapshot: the file changed since keeps its copy as it was.
    let copy = kept_privately(&flow, &picture);
    fs::write(&at, b"changed").unwrap();
    assert_eq!(fs::read(&copy).unwrap(), picture);

    // Where the helper reads pictures, a block below its label, a pixel to a logical pixel.
    if crate::images::PICTURES {
        let state = app.wait_for("the picture's block", |state| blocks(state).len() == 1);
        let scale = state["scale"].as_f64().expect("the window's scale");
        assert_eq!(blocks(&state), [side_shown(SIZE.1, scale)], "{state}");
    }

    // `RET` on the card opens the file beside the session.
    let card = (shown.lines())
        .position(|line| line.starts_with("    file · report.md"))
        .unwrap();
    app.send_keys("M-<");
    app.run_command("next-line", Some(i64::try_from(card).unwrap()))
        .unwrap();
    app.send_keys("RET");
    let state = app.wait_for("the card's file", |state| {
        state["buffer"]["name"] == REPORT.0
    });
    let windows = state["windows"].as_array().map_or(0, Vec::len);
    assert!(windows >= 2, "beside the session: {state}");
    app.send_keys("C-x o");
    app.wait_for("the session again", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });

    // The turn ends and folds: the caption and the picture stay under its line.
    flow.scratch.write("after.jsonl", after().as_bytes());
    flow.scratch.write(FOLD, b"");
    let state = app.wait_for("the folded turn", |state| {
        let shown = text(state);
        shown.contains("Here it is.") && shown.contains("▸ Worked")
    });
    // The call's name is there where the window is wide enough.
    let shown = untimed(&text(&state)).replace(" (SendUserFile 1)", "");
    assert!(
        shown.contains(&format!(
            "▸ Worked 1.0 s · 1 tool\n  sent · {CAPTION}\n  image · \
             render.png · {size}\n  file · {} · {} B\n\n  Here it is.",
            REPORT.0,
            REPORT.1.len()
        )),
        "{shown}"
    );

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
