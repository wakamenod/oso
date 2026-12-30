//! The agent channel's picture of the window in the running app (ADR 0259): a file the agent
//! may read is drawn where `text` gives it; a terminal the person has not let agents read and
//! a buffer only the person reads, inside the picture, are painted over to the last pixel; one
//! window alone is that window's area, or `text`'s reason; and a prompt the person opened holds
//! every picture. The dev socket's keys stand in for the person's.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. What is drawn,
//! painting over, scaling and the size steps have their own unit tests.

use serde_json::{Value, json};

use super::agent::let_in;
use super::config::with_config;
use super::harness::App;
use super::png::Png;

/// What a pixel the agent may not see is painted with: `channel::picture`'s.
const PAINT: [u8; 3] = [0x40, 0x40, 0x40];

/// `text` in base64, with padding, as bytes.
fn unbase64(text: &str) -> Vec<u8> {
    let value = |byte: u8| match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64: {byte}"),
    };
    let mut out = Vec::new();
    for chunk in text.as_bytes().chunks(4) {
        let data: Vec<u8> = chunk.iter().copied().filter(|&b| b != b'=').collect();
        let n = data
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(value(b)) << (18 - 6 * i));
        out.extend_from_slice(&n.to_be_bytes()[1..data.len()]);
    }
    out
}

/// The picture a reply carries, checked against its own `width` and `height`.
pub(super) fn picture(reply: &Value) -> Png {
    let png = Png::parse(&unbase64(reply["image"].as_str().expect("an image")))
        .unwrap_or_else(|e| panic!("the picture: {e}"));
    assert_eq!(u64::from(png.width), reply["width"].as_u64().unwrap());
    assert_eq!(u64::from(png.height), reply["height"].as_u64().unwrap());
    assert!(png.width <= 1280 && png.height <= 1280);
    png
}

/// The pixels of `rect` in `png`, two pixels in from each edge, past where scaling mixes a
/// window's pixels with what is beside it.
fn inside(png: &Png, rect: &Value) -> Vec<[u8; 3]> {
    let side = |name: &str| u32::try_from(rect[name].as_u64().unwrap()).unwrap();
    let (x, y, width, height) = (side("x"), side("y"), side("width"), side("height"));
    let mut pixels = Vec::new();
    for row in y + 2..(y + height).saturating_sub(2).min(png.height) {
        for column in x + 2..(x + width).saturating_sub(2).min(png.width) {
            let at = (row * png.width + column) as usize * 4;
            pixels.push([png.rgba[at], png.rgba[at + 1], png.rgba[at + 2]]);
        }
    }
    pixels
}

/// The tiled windows' ids and their buffers' names, in the frame's order.
fn windows(app: &mut App) -> Vec<(u64, String)> {
    let state = app.state();
    let names: Vec<(u64, String)> = (state["buffers"].as_array().unwrap().iter())
        .map(|buffer| {
            let name = buffer["name"].as_str().unwrap().to_owned();
            (buffer["id"].as_u64().unwrap(), name)
        })
        .collect();
    (state["windows"].as_array().unwrap().iter())
        .map(|window| {
            let buffer = window["buffer"].as_u64().unwrap();
            let (_, name) = names.iter().find(|(id, _)| *id == buffer).unwrap();
            (window["id"].as_u64().unwrap(), name.clone())
        })
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_picture_shows_only_what_text_gives_and_waits_for_the_persons_prompt() {
    // `/bin/sh`, not a login shell, so that no startup file of the person's runs.
    let text = b"[terminal]\nshell = \"/bin/sh\"\nlogin = false\n";
    let (scratch, config) = with_config("agent-picture", text);
    let notes = scratch.write("notes.txt", b"MMMM MMMM MMMM\nMMMM MMMM MMMM\n");
    // A list of the person's that agents never read, by its name (ADR 0206).
    let theirs = scratch.write("browser/agent-sites", b"example.com\n");
    let mut app = App::start_with_config(Some(&notes), scratch.path(), &config);
    app.wait_until_ready();

    // Four windows: the file at the top left and the bottom right, so that the picture spans
    // the frame; the person's list at the bottom left; a terminal at the top right. A split
    // selects the new window: the right, then its bottom, then, back at the left, its bottom.
    app.send_keys("C-x 3 C-x 2 C-x o C-x 2");
    app.open_file(&theirs);
    app.wait_for("the person's list", |state| {
        state["buffer"]["name"] == "agent-sites"
    });
    app.send_keys("C-x o");
    app.run_command("terminal", None).expect("terminal runs");
    app.wait_for("the shell's prompt", |state| {
        let terminal = &state["terminals"][0];
        let rows = terminal["rows"].as_array();
        terminal["running"] == true
            && rows.is_some_and(|rows| rows.iter().any(|row| row.as_str() != Some("")))
    });
    let shown = windows(&mut app);
    let names: Vec<&str> = shown.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names.len(), 4, "{names:?}");
    assert_eq!(names[0], "notes.txt");
    assert_eq!(names[1], "agent-sites");
    assert!(names[2].contains("terminal"), "{names:?}");
    assert_eq!(names[3], "notes.txt");

    let mut agent = let_in(&mut app);
    let reply = agent.call("picture", None).unwrap();
    let png = picture(&reply);
    let listed = reply["windows"].as_array().unwrap();
    let drawn: Vec<bool> = listed.iter().map(|w| w["drawn"] == true).collect();
    assert_eq!(drawn, [true, false, false, true], "{listed:?}");
    for (window, (id, _)) in listed.iter().zip(&shown) {
        assert_eq!(window["id"], *id);
        let pixels = inside(&png, &window["rect"]);
        assert!(!pixels.is_empty(), "{window}");
        let painted = pixels.iter().filter(|pixel| **pixel == PAINT).count();
        if window["drawn"] == true {
            // The file's text, on its background, neither painted over.
            assert_eq!(painted, 0, "{window}");
            let background = pixels[0];
            assert!(pixels.iter().any(|pixel| *pixel != background), "{window}");
        } else {
            assert_eq!(
                painted,
                pixels.len(),
                "painted over to the last pixel: {window}"
            );
        }
    }

    // One window alone: its area, or `text`'s reason.
    let one = agent
        .call("picture", Some(json!({ "window": shown[0].0 })))
        .unwrap();
    assert_eq!(one["windows"].as_array().map(Vec::len), Some(1));
    let alone = picture(&one);
    assert!(alone.width < png.width, "{} of {}", alone.width, png.width);
    let terminal = agent
        .call("picture", Some(json!({ "window": shown[2].0 })))
        .unwrap_err();
    assert!(terminal.contains("terminal-allow-agent-read"), "{terminal}");
    let list = agent
        .call("picture", Some(json!({ "window": shown[1].0 })))
        .unwrap_err();
    assert!(list.contains("only the person reads"), "{list}");

    // A prompt the person opened holds every picture: its typed text shows in the windows.
    app.send_keys("C-x C-f");
    app.wait_for("the prompt", |state| {
        state["prompts"].as_array().is_some_and(|p| !p.is_empty())
    });
    let held = agent.call("picture", None).unwrap_err();
    assert!(held.contains("answering a prompt"), "{held}");
    app.send_keys("C-g");
}
