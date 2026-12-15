//! Highlighting through a running instance (ADR 0111): a visited Rust file is highlighted, and
//! on macOS, the one OS that draws text so far, drawn in colour, which `global-font-lock-mode`
//! turns off and on. That a buffer that may hold
//! secrets is never parsed is pinned in the glue's unit tests, where it can fail.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which glyph takes
//! which face, and the colours, are in oso-render's tests.

use serde_json::Value;

use super::harness::{App, Scratch, window_px};

const CODE: &str =
    "// A comment.\nfn main() {\n    let name = \"oso\";\n    println!(\"{name}\");\n}\n";

fn highlighted(state: &Value) -> bool {
    state["buffer"]["highlighted"] == true
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_rust_file_is_drawn_in_colour_while_font_lock_is_on() {
    let scratch = Scratch::new("highlight");
    let file = scratch.write("main.rs", CODE.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", highlighted);
    let coloured = app.screenshot();

    app.run_command("global-font-lock-mode", None).unwrap();
    let state = app.state();
    assert!(!highlighted(&state), "turned off, the highlights go");
    // The text's rows, under the header and above the echo area, which says what changed
    // (ADR 0300).
    let text = window_px(&state).1.start..coloured.height / 2;
    let plain = app.screenshot();
    // Only macOS draws text so far (ADR 0036). Elsewhere the colour cannot show, and the check
    // is pinned to that one failure: when another system draws text, this fails, and the
    // split should go with it.
    assert_eq!(
        coloured.differs_in(&plain, text.clone()) > 0,
        cfg!(target_os = "macos"),
        "the colour is drawn, and goes with font-lock, on macOS and only there"
    );

    app.run_command("global-font-lock-mode", None).unwrap();
    app.wait_for("highlights again", highlighted);
    assert_eq!(app.screenshot().differs_in(&coloured, text), 0);
}

/// A synthetic Org file: a title, a heading with a drawer, markup and a src block, whose
/// comment only its grammar finds. It opens with everything shown, as it is read by row.
const ORG: &str = "#+title: Notes\n#+STARTUP: showeverything\n* Inbox :work:\n:PROPERTIES:\n\
                   :ID: 42\n:END:\n** TODO Read *this* /now/\n#+begin_src sh\necho hi # c\n\
                   #+end_src\n";

/// An `.org` file opens in Org's mode and is highlighted by Org's own engine, which has no
/// tree-sitter grammar (ADR 0228, step 3), its src block by its language's (step 4); on macOS,
/// drawn in colour, which `global-font-lock-mode` takes away.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_org_file_is_highlighted_by_orgs_engine() {
    let scratch = Scratch::new("highlight-org");
    let file = scratch.write("notes.org", ORG.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", highlighted);
    // Org's classes, not a grammar's: only Org's engine gives a heading's or a marker's.
    let state = app.state();
    assert_eq!(state["buffer"]["syntax"], true, "{state}");
    // A comment, a class of code: Bash's, in the block. Its query is compiled at the first
    // block, and may take a slice of its own.
    app.wait_for("the block's highlights", |state| {
        state["buffer"]["code"] == true
    });
    let pixels = cfg!(target_os = "macos");
    let coloured = pixels.then(|| app.screenshot());
    app.run_command("global-font-lock-mode", None).unwrap();
    assert!(!highlighted(&app.state()), "turned off, the highlights go");
    if let Some(coloured) = &coloured {
        let text = 0..coloured.height / 2;
        assert!(
            coloured.differs_in(&app.screenshot(), text) > 0,
            "the colour is drawn, and goes with font-lock"
        );
    }
}
