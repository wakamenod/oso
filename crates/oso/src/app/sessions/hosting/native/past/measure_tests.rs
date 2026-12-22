//! What resuming a session whose transcript holds 8 MiB of earlier turns costs the UI thread,
//! printed to be read: run by hand, in release (`cargo test -p oso --release
//! native::past::measure_tests -- --ignored --nocapture`).
//!
//! Must not depend on: the app or the person's transcripts; a synthetic one is drawn as
//! `native_past` draws it.

use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::window::Screen;

use super::{SLICE_BYTES, draw_added, draw_newest, draw_slice};
use crate::app::sessions::hosting::native::Native;
use crate::app::sessions::hosting::native::markdown::tests::native;
use crate::sessions::driver::claude::wire::transcript::{Said, head, said};
use crate::sessions::native::past::{MAX_BYTES, MAX_LINES};

fn id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// A reply's Markdown of about `bytes`: prose that names paths, addresses and code, a list and
/// a fence, as a coding session's replies do.
fn reply_text(turn: usize, bytes: usize) -> String {
    let mut text = format!("## Turn {turn}\\n\\n");
    let mut n = 0;
    while text.len() < bytes {
        n += 1;
        text.push_str(&format!(
            "The fix is in `crates/oso/src/app/mod{n}.rs:{n}` and src/main.rs, as \
             https://example.com/docs/{n} says; see ./docs/dev/adr/0207.md too.\\n\\n\
             - first: `x{n}` in lib/one.rs\\n- second: README.md\\n\\n"
        ));
        if n % 4 == 0 {
            text.push_str("```rust\\nfn main() { let path = \\\"src/a.rs\\\"; }\\n```\\n\\n");
        }
    }
    text
}

/// A transcript's lines: as many turns as the budget shows, each the person's message and a
/// long reply.
fn transcript() -> Vec<String> {
    let reply = MAX_BYTES as usize / (MAX_LINES / 2);
    let mut lines = Vec::new();
    let mut parent: Option<usize> = None;
    for turn in 0..MAX_LINES / 2 {
        let (p, r) = (turn * 2 + 1, turn * 2 + 2);
        let before = parent.map_or_else(|| "null".to_owned(), |n| format!("\"{}\"", id(n)));
        lines.push(format!(
            r#"{{"parentUuid":{before},"promptSource":"sdk","type":"user","message":{{"role":"user","content":"Look at src/lib.rs for turn {turn}"}},"uuid":"{}"}}"#,
            id(p)
        ));
        lines.push(format!(
            r#"{{"parentUuid":"{}","type":"assistant","message":{{"id":"m{r}","role":"assistant","content":[{{"type":"text","text":"{}"}}]}},"uuid":"{}"}}"#,
            id(p),
            reply_text(turn, reply - 300),
            id(r)
        ));
        parent = Some(r);
    }
    lines
}

fn said_of(lines: &[String]) -> Vec<Said> {
    (lines.iter())
        .filter_map(|line| {
            let head = head(line.as_bytes()).ok()??;
            said(line.as_bytes(), head.shows).ok()?
        })
        .collect()
}

fn setup() -> (Editor, Native) {
    let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
    editor.set_frame_size(FrameSize {
        rows: 64,
        columns: 120,
    });
    let buffer = editor.add_native_session_buffer("*claude: a*");
    editor.set_wraps(buffer, true);
    editor.show(buffer);
    let mut native = native(buffer);
    let _ = native.rows.set_width(116);
    (editor, native)
}

fn ms(took: Duration) -> String {
    format!("{:.1} ms", took.as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "a timing to read, run by hand in release"]
#[expect(clippy::disallowed_macros, reason = "the timing is printed to be read")]
fn what_resuming_8_mib_of_turns_costs_the_ui_thread() {
    let lines = transcript();
    let bytes: usize = lines.iter().map(String::len).sum();
    eprintln!(
        "{} lines, {:.2} MiB",
        lines.len(),
        bytes as f64 / f64::from(1 << 20)
    );
    let (mut whole, mut first, mut longest, mut slices) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for _ in 0..7 {
        // All in one event, as before slices.
        // Read on the start thread.
        let said = said_of(&lines);
        let (mut editor, mut native) = setup();
        let window = editor.window().id();
        let mut screen = Screen::default();
        let started = Instant::now();
        let _ = native.rows.past_at(said, &[], true);
        editor.refill_wraps();
        draw_added(&mut editor, &mut native, 0);
        editor.screen_of(window, &mut screen);
        whole.push(started.elapsed());
        let all = editor.buffer(native.buffer).unwrap().text().to_string();
        // The newest in the event, the rest in slices, one an event.
        let said = said_of(&lines);
        let (mut editor, mut native) = setup();
        let started = Instant::now();
        let _ = native.rows.past_at(said, &[], true);
        editor.refill_wraps();
        draw_newest(&mut editor, &mut native, 0, 0, Some(SLICE_BYTES));
        // The same event's look after it draws a slice too.
        draw_slice(&mut editor, &mut native, &mut SLICE_BYTES.clone());
        editor.screen_of(window, &mut screen);
        first.push(started.elapsed());
        let (mut most, mut count) = (Duration::ZERO, 0);
        while !native.earlier.is_empty() {
            let started = Instant::now();
            editor.refill_wraps();
            draw_slice(&mut editor, &mut native, &mut SLICE_BYTES.clone());
            editor.screen_of(window, &mut screen);
            most = most.max(started.elapsed());
            count += 1;
        }
        longest.push(most);
        slices = count;
        assert_eq!(
            editor.buffer(native.buffer).unwrap().text().to_string(),
            all
        );
    }
    for runs in [&mut whole, &mut first, &mut longest] {
        runs.sort_unstable();
    }
    eprintln!(
        "p50: in one event {} · sliced: first event {}, longest slice after it {} ({slices} more)",
        ms(whole[3]),
        ms(first[3]),
        ms(longest[3]),
    );
}
