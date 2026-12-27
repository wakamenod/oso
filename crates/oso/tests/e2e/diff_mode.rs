//! Diff mode through a running instance (ADR 0334): a `.patch` file opens read-only in diff mode
//! and is highlighted; `n` goes to a hunk's header, and `RET` on an added line opens the file it
//! changes, found under the patch's directory with git's `b/` taken off, at its new line; a
//! file that is not there is said, and `C-x C-q` lets the patch take typing.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which line is which
//! kind, where each move goes and the source's line and column are in oso-core's tests, and the
//! places looked at in the tip crate's.

use super::harness::{App, Scratch};

/// A patch of two files, one of which is not in the scratch directory.
const PATCH: &str = "\
From 0123456789abcdef0123456789abcdef01234567 Mon Sep 17 00:00:00 2001
Subject: [PATCH] Rain

diff --git a/src/rain.txt b/src/rain.txt
--- a/src/rain.txt
+++ b/src/rain.txt
@@ -2,3 +2,4 @@
 two
-three
+drizzle
+shower
 four
diff --git a/gone.txt b/gone.txt
--- a/gone.txt
+++ b/gone.txt
@@ -1 +1 @@
-a
+b
";

const RAIN: &str = "one\ntwo\ndrizzle\nshower\nfour\nfive\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn ret_on_a_patch_s_line_opens_its_file_at_the_line() {
    let scratch = Scratch::new("diff-mode");
    scratch.write("src/rain.txt", RAIN.as_bytes());
    let patch = scratch.write("patches/0001-rain.patch", PATCH.as_bytes());
    // The patch is one level down: the file is found under the project's root, the scratch
    // directory, whose `.git` makes it one.
    scratch.write(".git/HEAD", b"ref: refs/heads/main\n");
    let mut app = App::start(Some(&patch), scratch.path());
    app.wait_until_ready();
    app.wait_for("highlights", |state| state["buffer"]["highlighted"] == true);
    let state = app.state();
    assert_eq!(state["buffer"]["read_only"], "diff", "{state}");

    // The first hunk's header, then its second added line, `+shower`, the new file's line 4.
    app.send_keys("n");
    assert_eq!(app.state()["cursor"]["row"], 6);
    app.send_keys("C-n C-n C-n C-n C-f C-f RET");
    app.wait_for("the file", |state| state["buffer"]["name"] == "rain.txt");
    // Its name shows before its text has come, and the cursor goes to the line with that.
    let state = app.wait_until_ready();
    assert_eq!(state["cursor"]["row"], 3, "at `shower`: {state}");
    assert_eq!(state["cursor"]["column"], 1, "at its column");

    // Back in the patch, the second file is not there, and the echo area says so.
    app.send_keys("C-x b RET");
    app.wait_for("the patch", |state| {
        state["buffer"]["name"] == "0001-rain.patch"
    });
    app.send_keys("n RET");
    app.wait_for("the miss said", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("No file b/gone.txt in "))
    });
    assert_eq!(app.state()["buffer"]["name"], "0001-rain.patch");

    // `C-x C-q` lets it take typing, and again makes it read-only.
    app.send_keys("C-x C-q");
    assert_eq!(app.state()["buffer"]["read_only"], serde_json::Value::Null);
    app.send_keys("C-x C-q");
    assert_eq!(app.state()["buffer"]["read_only"], "diff");
}
