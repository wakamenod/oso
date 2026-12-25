//! A picture put into a message for opencode (ADR 0341, step 6.9): its path in words, and nothing that
//! seems to say that the picture was sent, with the fake ACP agent in opencode's place.
//!
//! Must not depend on: the app's internals. What opencode's own tool does with the path was measured
//! with a real one, which no flow runs.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::opencode::{read, script, started_with};
use super::{in_composer, text};

fn echo(state: &Value) -> &str {
    state["echo"].as_str().unwrap_or_default()
}

/// `C-c C-y`, and the state once the echo area says `what`.
fn yank_image(app: &mut App, what: &str) -> Value {
    app.send_keys("C-c C-y");
    app.wait_for(what, |state| echo(state).contains(what))
}

/// The files oso keeps of the clipboard's pictures under `home`.
fn kept(home: &Path) -> Vec<std::path::PathBuf> {
    let images = home.join("Library/Caches/oso/images");
    let sessions = fs::read_dir(images).into_iter().flatten().flatten();
    (sessions.flat_map(|session| fs::read_dir(session.path()).into_iter().flatten().flatten()))
        .map(|file| file.path())
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_picture_goes_to_opencode_as_its_path_and_oso_says_so() {
    let (flow, mut app) = started_with("opencode-image", &script());
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys("s e e");

    app.call(
        "clipboard",
        Some(json!({ "image": "png", "bytes": crate::png::tiny_with_text() })),
    );
    let state = yank_image(&mut app, "Only the path of");
    assert!(echo(&state).contains("not the picture"), "{state}");
    assert!(!echo(&state).contains("attached"), "{state}");
    let files = kept(&flow.scratch.path().join("home"));
    assert_eq!(files.len(), 1, "{files:?}");
    let path = files[0].display().to_string();
    let words = format!("see image {path} ");
    assert_eq!(text(&state).replace('\n', ""), words);

    app.send_keys("C-c C-c");
    app.wait_for("the message sent", |_| {
        read(&flow, "session/prompt").len() == 2
    });
    let prompt = &read(&flow, "session/prompt")[1]["params"]["prompt"];
    assert_eq!(prompt.as_array().map(Vec::len), Some(1), "{prompt}");
    assert_eq!(prompt[0]["type"], "text");
    let sent = prompt[0]["text"].as_str().unwrap_or_default();
    assert_eq!(sent.trim_end(), words.trim_end());
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
