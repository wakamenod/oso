//! Inline images through a running instance (ADR 0246, PR 8): an Org file opens with none;
//! `C-c C-x C-v` puts a block below each line whose link names a local picture, as tall as the
//! picture shows 500 logical pixels wide, a small one enlarged and its `#+attr_org` width
//! ignored, as the author's Emacs shows them; a missing file, an address and a link in a src
//! block or a folded entry have none; a block goes with its line's link and comes with a link
//! typed; the key again takes them all away. In a Markdown file `C-c C-x C-i` shows an image's
//! picture at its own size.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which links name a
//! picture, how a picture is sized and how blocks follow edits are in unit tests.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::harness::{App, Scratch};
use super::images::{PICTURES, bmp};
use super::png::{PICTURE_LEVELS, Png, near};

/// The red picture's size, in pixels: enlarged in Org, at its own size in Markdown. Both
/// pictures are short, so that the file's lines and blocks all show in the window.
const RED_SIZE: (u32, u32) = (80, 12);

/// The blue picture's, under `#+attr_org: :width 50`, which Org's width overrides.
const BLUE_SIZE: (u32, u32) = (50, 10);

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// Lines 2 and 3 have pictures, blue's first so that it shows whole in the window; 4 a missing
/// one, 5 an address, 7 a src block's and 10 one under a heading, which Org opens folded.
const ORG: &str = "#+title: Pictures
#+attr_org: :width 50
[[file:blue.bmp]]
[[file:red.bmp]]
[[file:missing.png]]
[[https://127.0.0.1:9/x.png]]
#+begin_src sh
[[file:red.bmp]]
#+end_src
* Heading
[[file:red.bmp]]
";

const MARKDOWN: &str = "# Pictures\n\n![red](red.bmp)\n\n![far](https://127.0.0.1:9/x.png)\n";

/// The heights of the blocks the screen shows, in physical pixels.
fn blocks(state: &Value) -> Vec<u64> {
    (state["text"]["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row["block"].as_u64())
        .collect()
}

/// The window's scale of logical pixels to physical ones.
fn scale(state: &Value) -> f64 {
    state["scale"].as_f64().expect("the window's scale")
}

/// The height a picture of `size` shows at, `width` physical pixels wide, as oso floors it.
fn height_at((width, height): (u32, u32), shown_width: f64) -> u64 {
    (f64::from(height) * shown_width / f64::from(width)).floor() as u64
}

/// The widest row of `colour` in `shot`, and how many rows have it, within
/// [`PICTURE_LEVELS`].
fn extent(shot: &Png, colour: [u8; 3]) -> (usize, usize) {
    let rows = (shot.rgba.chunks_exact(shot.width as usize * 4))
        .map(|row| {
            row.chunks_exact(4)
                .filter(|pixel| near(pixel, colour, PICTURE_LEVELS))
                .count()
        })
        .filter(|count| *count > 0);
    rows.fold((0, 0), |(widest, rows), count| {
        (widest.max(count), rows + 1)
    })
}

/// Waits, at most 10 s, until the blue picture's drawn extent passes `done`, and gives it.
fn blue_drawn(app: &mut App, done: impl Fn((usize, usize)) -> bool) -> (usize, usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let drawn = extent(&app.screenshot(), BLUE);
        if done(drawn) || Instant::now() > deadline {
            return drawn;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn org_and_markdown_show_their_links_pictures_below_their_lines() {
    let scratch = Scratch::new("inline-images");
    scratch.write("red.bmp", &bmp(RED_SIZE, RED));
    scratch.write("blue.bmp", &bmp(BLUE_SIZE, BLUE));
    let org = scratch.write("pictures.org", ORG.as_bytes());
    let markdown = scratch.write("pictures.md", MARKDOWN.as_bytes());
    let mut app = App::start(Some(&org), scratch.path());
    app.visual_aids_off();
    app.wait_until_ready();
    assert!(blocks(&app.state()).is_empty(), "off as a file opens");

    app.send_keys("C-c C-x C-v");
    let state = app.state();
    assert_eq!(state["echo"], "Inline images on");
    if !PICTURES {
        return;
    }
    // The window's text is wider than 500 logical pixels, so neither picture is cut to it.
    let scale = scale(&state);
    let wide = 500.0 * scale;
    let cell = state["grid"]["cell"][0].as_f64().expect("a cell's width");
    let window = &state["windows"][0];
    let columns = window["area"]["columns"]
        .as_f64()
        .expect("the window's columns");
    assert!(columns * cell > wide + 8.0 * cell, "{state}");
    // Blue's and red's, each 500 logical pixels wide; none for the rest.
    let org_blocks = [height_at(BLUE_SIZE, wide), height_at(RED_SIZE, wide)];
    let state = app.wait_for("blue's and red's blocks", |state| {
        blocks(state) == org_blocks
    });
    let rows = state["text"]["rows"].as_array().expect("rows");
    let at = |line: &str| rows.iter().position(|row| row == line).expect(line);
    assert!(
        rows[at("[[file:red.bmp]]") + 1]["block"].is_u64(),
        "{state}"
    );
    assert!(
        rows[at("[[file:blue.bmp]]") + 1]["block"].is_u64(),
        "{state}"
    );
    // Blue is drawn 500 logical pixels wide: enlarged ten times, `:width 50` ignored.
    let size = (wide as usize, org_blocks[0] as usize);
    // Its edges may fall between pixels and be filtered.
    let fits = |(width, height): (usize, usize)| {
        (size.0 - 2..=size.0).contains(&width) && (size.1 - 2..=size.1).contains(&height)
    };
    let (width, height) = blue_drawn(&mut app, fits);
    assert!(
        fits((width, height)),
        "blue drawn {width}×{height} for {size:?}"
    );

    // Killing red's line takes its block; a link typed brings one.
    app.send_keys("M-< C-n C-n C-n C-k C-k");
    app.wait_for("blue's block alone", |state| {
        blocks(state) == org_blocks[..1]
    });
    let link: Vec<String> = "[[file:red.bmp]]".chars().map(String::from).collect();
    app.send_keys(&format!("{} RET", link.join(" ")));
    app.wait_for("red's block again", |state| blocks(state) == org_blocks);

    // Unfolded, the heading's entry shows its picture too; folded, it goes.
    app.send_keys("C-c C-n TAB");
    app.wait_for("three blocks", |state| blocks(state).len() == 3);
    app.send_keys("TAB");
    app.wait_for("two blocks", |state| blocks(state).len() == 2);

    // Off: no block, no picture.
    app.send_keys("C-c C-x C-v");
    let state = app.wait_for("no blocks", |state| blocks(state).is_empty());
    assert_eq!(state["echo"], "Inline images off");
    assert_eq!(blue_drawn(&mut app, |drawn| drawn == (0, 0)), (0, 0));

    // Markdown's at its own size, a pixel of it a logical pixel; none for an address.
    app.open_file(&markdown);
    app.wait_until_ready();
    app.send_keys("C-c C-x C-i");
    let own = height_at(RED_SIZE, f64::from(RED_SIZE.0) * scale);
    app.wait_for("red's block at its own size", |state| {
        blocks(state) == [own]
    });
}
