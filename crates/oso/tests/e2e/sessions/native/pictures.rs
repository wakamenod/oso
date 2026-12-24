//! Pictures in a native session's transcript (ADR 0231, step 8), with the fake `claude -p`: the
//! person's message and a `Read`'s result each bring a synthetic PNG; each shows as a label line,
//! is kept as a private file in the session's directory, and `RET` on a label opens the kept
//! file in image-mode beside the session, or says the picture was not kept when its file is gone.
//! Where the view helper has a sandbox, macOS and Linux on x86_64 and aarch64 (ADR 0251), each
//! label has a block below it exactly as tall as its thumbnail (ADR 0246, PR 5), which shows a
//! picture's pixel to a logical pixel, and `C-c C-x C-v` turns them off and on. Once the turn
//! ends and folds, the `Read`'s picture stays in sight under its line, with its block (ADR 0200,
//! as amended).
//!
//! Must not depend on: the app's internals, or what the wire, rows and keeper's tests cover:
//! names refused, sizes, crafted base64 and the cap on past turns.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::png::Png;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::image::kept;
use super::{FAKE, Flow, MESSAGE, in_composer, squeezed, text, untimed};

/// What the fake waits for after the stream, then prints `after.jsonl`, the turn's end.
pub(super) const FOLD: &str = "fold";

/// The picture's size and colour: not a whole number of rows of text tall, so that a block of
/// whole rows would leave a band below it.
const SIZE: (u32, u32) = (64, 37);
const COLOUR: [u8; 3] = [200, 40, 40];

/// The id of the `Read` that brings the picture.
const CALL: &str = "toolu_e2e1";

/// A PNG of `width` by `height` pixels of `colour`: 8-bit RGB, its pixels in stored deflate
/// blocks, so that no encoder is needed.
pub(super) fn png((width, height): (u32, u32), colour: [u8; 3]) -> Vec<u8> {
    // Each row: filter type 0, then its pixels.
    let row: Vec<u8> = std::iter::once(0)
        .chain(colour.into_iter().cycle().take(width as usize * 3))
        .collect();
    let raw = row.repeat(height as usize);
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (n, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(n + 1 == blocks.len()));
        let len = u16::try_from(block.len()).unwrap();
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", header), (b"IDAT", zlib), (b"IEND", Vec::new())] {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(&data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    out
}

/// PNG's CRC-32 of `bytes`.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// `bytes` in base64, with padding.
pub(super) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let at = |i: usize| chunk.get(i).copied().map_or(0, u32::from);
        let n = (at(0) << 16) | (at(1) << 8) | at(2);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(match i <= chunk.len() {
                true => char::from(ALPHABET[(n >> shift) as usize & 63]),
                false => '=',
            });
        }
    }
    out
}

/// What the fake prints: the person's message replayed with the picture, then a `Read` of the
/// picture and its result. No result: the turn stays open, its rows in sight.
fn stream(picture: &[u8]) -> String {
    let image = json!({"type": "image", "source": {
        "type": "base64", "media_type": "image/png", "data": base64(picture)
    }});
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "uuid": "u-1", "message": {"content": [
            {"type": "text", "text": MESSAGE}, image,
        ]}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": CALL, "name": "Read", "input": {"file_path": "/w/shot.png"}},
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": CALL, "content": [image]},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// [`FAKE`], which once the flow writes [`FOLD`] prints `after.jsonl`, then waits for `go`.
pub(super) fn folding_fake() -> String {
    let wait = r#"while [ ! -f "$dir/go" ]"#;
    assert!(FAKE.contains(wait));
    let fold = format!(
        "while [ ! -f \"$dir/{FOLD}\" ]; do sleep 0.1; done\ncat \"$dir/after.jsonl\"\n{wait}"
    );
    FAKE.replace(wait, &fold)
}

/// What the fake prints once the flow writes [`FOLD`]: the reply and the turn's result.
pub(super) fn after() -> String {
    let lines = [
        json!({"type": "assistant", "message": {"id": "m2", "content": [
            {"type": "text", "text": "Here it is."},
        ]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 1000}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// The flow's session started in its trusted project, its first message sent, the transcript
/// selected.
pub(super) fn started(flow: &Flow) -> App {
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    app
}

/// The pictures kept for the flow's session, once both are there: each a private file of
/// `picture`'s bytes in the session's private directory, named by its call's or its message's
/// id.
fn kept_privately(flow: &Flow, picture: &[u8]) -> Vec<PathBuf> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let files = loop {
        let files = kept(flow);
        if files.len() == 2 || Instant::now() > deadline {
            break files;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let names: Vec<String> = (files.iter())
        .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [format!("{CALL}-0.png"), "u-1-0.png".to_owned()]);
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    for file in &files {
        assert_eq!(fs::read(file).unwrap(), picture);
        assert_eq!(mode(file), 0o600);
    }
    assert_eq!(mode(files[0].parent().unwrap()), 0o700);
    files
}

/// How many of `shot`'s pixels are `colour`.
fn count(shot: &Png, colour: [u8; 3]) -> usize {
    (shot.rgba.chunks_exact(4))
        .filter(|pixel| pixel[..3] == colour)
        .count()
}

/// The heights of the blocks the screen shows, in physical pixels, but for the room around the
/// person's words, 3 points tall (ADR 0354), which no picture here is.
pub(super) fn blocks(state: &Value) -> Vec<u64> {
    (all_blocks(state).into_iter())
        .filter(|height| *height != said_room(state))
        .collect()
}

/// The heights of all the blocks the screen shows, in physical pixels.
pub(super) fn all_blocks(state: &Value) -> Vec<u64> {
    (state["text"]["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row["block"].as_u64())
        .collect()
}

/// The height of the room above or below the person's words, in physical pixels.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a few points times the scale"
)]
pub(super) fn said_room(state: &Value) -> u64 {
    (3.0 * state["scale"].as_f64().expect("the window's scale")).round() as u64
}

/// Waits, at most 10 s, until a screenshot's pixels of [`COLOUR`] pass `enough`, and gives how
/// many there are then.
fn colour_drawn(app: &mut App, enough: impl Fn(usize) -> bool) -> usize {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let drawn = count(&app.screenshot(), COLOUR);
        if enough(drawn) || Instant::now() > deadline {
            return drawn;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A picture's side as it shows, a pixel to a logical pixel, in physical pixels.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a side of the picture times the scale is small and positive"
)]
pub(super) fn side_shown(side: u32, scale: f64) -> u64 {
    (f64::from(side) * scale).floor() as u64
}

/// Both pictures' thumbnails show in blocks below their labels, a pixel to a logical pixel, and
/// `C-c C-x C-v` takes the blocks away, the labels staying, and brings them back (ADR 0231,
/// step 8). Only where the helper reads the pictures.
fn thumbnails_show_and_turn_off(app: &mut App) {
    if !crate::images::PICTURES {
        return;
    }
    let state = app.wait_for("the thumbnails' blocks", |state| blocks(state).len() == 2);
    let shown = (state["text"]["rows"].as_array().into_iter().flatten()).collect::<Vec<_>>();
    let label = (shown.iter())
        .position(|row| {
            row.as_str()
                .is_some_and(|row| row.starts_with("    image · shot"))
        })
        .unwrap();
    assert!(shown[label + 1]["block"].as_u64().is_some(), "{state}");
    // A pixel to a logical pixel, so each block is its picture's height times the scale, with no
    // band below.
    let scale = state["scale"].as_f64().expect("the window's scale");
    let (width, height) = (side_shown(SIZE.0, scale), side_shown(SIZE.1, scale));
    assert_eq!(blocks(&state), [height; 2], "{state}");
    // Each picture's inside is its colour itself; its edges may fall between pixels.
    let inside = usize::try_from((width - 2) * (height - 2) * 2).unwrap();
    let whole = usize::try_from((width + 2) * (height + 2) * 2).unwrap();
    let drawn = colour_drawn(app, |drawn| drawn >= inside);
    assert!(
        (inside..=whole).contains(&drawn),
        "both thumbnails at their own size: {drawn} pixels of their colour"
    );
    app.send_keys("C-c C-x C-v");
    let state = app.wait_for("no blocks", |state| blocks(state).is_empty());
    assert!(text(&state).contains("    image · shot.png"), "{state}");
    assert_eq!(colour_drawn(app, |drawn| drawn == 0), 0);
    app.send_keys("C-c C-x C-v");
    app.wait_for("the blocks again", |state| blocks(state).len() == 2);
    assert!(colour_drawn(app, |drawn| drawn >= inside) >= inside);
}

/// The turn ends and folds: the `Read`'s picture stays in sight under its line, with its block,
/// and the call's row is folded away (ADR 0200, as amended). `size` is the picture's, as its
/// label says it.
fn the_folded_turn_keeps_its_picture(flow: &Flow, app: &mut App, size: &str) {
    flow.scratch.write("after.jsonl", after().as_bytes());
    flow.scratch.write(FOLD, b"");
    let state = app.wait_for("the folded turn", |state| {
        let shown = text(state);
        shown.contains("Here it is.") && shown.contains("▸ Worked")
    });
    let shown = untimed(&text(&state));
    assert!(
        shown.contains(&format!(
            "▸ Worked 1.0 s · 1 tool (Read 1)\n  image · shot.png · {size}\n\n  Here it is."
        )),
        "{shown}"
    );
    assert!(!shown.contains("≡ Read"), "{shown}");
    assert!(shown.contains("\n  image · u-1-0.png"), "{shown}");
    if crate::images::PICTURES {
        let state = app.wait_for("the folded turn's block", |state| {
            let rows: Vec<&Value> = state["text"]["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .collect();
            (rows.iter().position(|row| {
                row.as_str()
                    .is_some_and(|row| row.starts_with("  image · shot.png"))
            }))
            .is_some_and(|label| {
                rows.get(label + 1)
                    .is_some_and(|row| row["block"].as_u64().is_some())
            })
        });
        let scale = state["scale"].as_f64().expect("the window's scale");
        assert!(
            blocks(&state).contains(&side_shown(SIZE.1, scale)),
            "{state}"
        );
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_pictures_label_shows_its_file_is_kept_private_and_ret_opens_it() {
    let picture = png(SIZE, COLOUR);
    let flow = Flow::with("native-pictures", &folding_fake(), &stream(&picture));
    let mut app = started(&flow);

    // The person's picture under their message, and the call that brought one open on its
    // label, which names the file the `Read` named; outside the project, the call's line names
    // it whole.
    let state = app.wait_for("the labels", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("image · shot.png")
    });
    let shown = text(&state);
    let size = format!("{:.1} KiB", picture.len() as f64 / 1024.0);
    assert!(
        shown.contains(&format!("〉{MESSAGE}\n  image · u-1-0.png · {size}\n")),
        "{shown}"
    );
    assert!(
        squeezed(&shown).contains(&format!(
            "▾ ≡ Read /w/shot.png\n image · shot.png · {size}\n"
        )),
        "{shown}"
    );

    let files = kept_privately(&flow, &picture);
    thumbnails_show_and_turn_off(&mut app);

    // `RET` on the call's label opens the kept file in image-mode beside the session.
    let label = (shown.lines())
        .position(|line| line.starts_with("    image · shot.png"))
        .unwrap();
    app.send_keys("M-<");
    app.run_command("next-line", Some(i64::try_from(label).unwrap()))
        .unwrap();
    app.send_keys("RET");
    let opened = format!("{CALL}-0.png");
    let state = app.wait_for("the kept file in image-mode", |state| {
        state["buffer"]["name"] == opened.as_str()
            && (state["buffers"].as_array().into_iter().flatten())
                .any(|buffer| buffer["name"] == opened.as_str() && buffer["kind"] == "image")
    });
    let windows = state["windows"].as_array().map_or(0, Vec::len);
    assert!(windows >= 2, "beside the session: {state}");

    // A picture whose file is gone says so, and opens no empty buffer in its place.
    fs::remove_file(&files[1]).unwrap();
    app.send_keys("C-x o");
    app.wait_for("the session again", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    let label = (shown.lines())
        .position(|line| line.starts_with("  image · u-1-0.png"))
        .unwrap();
    app.send_keys("M-<");
    app.run_command("next-line", Some(i64::try_from(label).unwrap()))
        .unwrap();
    app.send_keys("RET");
    let state = app.wait_for("the picture not kept", |state| {
        state["echo"].as_str() == Some("Picture not kept")
    });
    assert_eq!(state["buffer"]["name"], "*claude: proj*");
    assert!(
        !(state["buffers"].as_array().into_iter().flatten())
            .any(|buffer| buffer["name"] == "u-1-0.png"),
        "{state}"
    );

    the_folded_turn_keeps_its_picture(&flow, &mut app, &size);

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
