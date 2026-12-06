//! Org's visibility through a running instance (ADR 0228, step 10): an Org file opens in
//! Org's content view, and `revert-buffer` folds it so again; `TAB` on a heading folds its
//! subtree behind ` ▼`, shows its children, then all of it; `TAB` on a drawer's line folds it,
//! and it stays folded as `S-TAB` cycles the buffer from the overview; `C-c C-n`, `C-c C-p`,
//! `C-c C-f` and `C-c C-u` go by the headings that show; typing at a folded heading's end
//! shows its entry first, and a search that ends in a fold shows Org's context around it.
//! `TAB` on a plain list item folds it, shows its children, then all of it; on an empty item
//! it moves the item under the one before it. `TAB` and `RET` in a src block indent its code by
//! its language (ADR 0242).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which text each
//! state hides is in oso-core's tests, against Emacs, and each key's state and echo in the
//! dispatcher's.

use serde_json::{Value, json};

use super::harness::{App, Scratch};

// `* A` with a drawer, a body and `** A1`, then `* B`.
const TEXT: &str = "* A\n:LOG:\nl\n:END:\nbody\n** A1\nx\n* B\nb\n";

fn rows(state: &Value) -> Value {
    state["text"]["rows"].clone()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn tab_and_s_tab_fold_an_org_file_as_org_does() {
    let scratch = Scratch::new("org-cycle");
    let file = scratch.write("notes.org", TEXT.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    // Opened as Org opens a file: the headings, each body folded.
    let contents = json!(["* A ▼", "** A1 ▼", "* B ▼", ""]);
    app.wait_for("the content view", |state| rows(state) == contents);
    app.send_keys("C-u C-u C-u TAB");
    let state = app.state();
    assert_eq!(state["echo"], "Entire buffer visible, including drawers");
    assert_eq!(
        rows(&state),
        json!([
            "* A", ":LOG:", "l", ":END:", "body", "** A1", "x", "* B", "b", ""
        ])
    );

    app.send_keys("TAB");
    let state = app.state();
    assert_eq!(state["echo"], "FOLDED");
    assert_eq!(rows(&state), json!(["* A ▼", "* B", "b", ""]));
    app.send_keys("TAB");
    let state = app.state();
    assert_eq!(state["echo"], "CHILDREN");
    assert_eq!(
        rows(&state),
        json!([
            "* A",
            ":LOG:",
            "l",
            ":END:",
            "body",
            "** A1 ▼",
            "* B",
            "b",
            ""
        ])
    );
    app.send_keys("TAB");
    let state = app.state();
    assert_eq!(state["echo"], "SUBTREE");
    assert_eq!(
        rows(&state),
        json!([
            "* A", ":LOG:", "l", ":END:", "body", "** A1", "x", "* B", "b", ""
        ])
    );

    // The drawer's line toggles it, and it stays folded through the cycles.
    app.send_keys("C-n TAB");
    let drawer = json!(["* A", ":LOG: ▼", "body", "** A1", "x", "* B", "b", ""]);
    assert_eq!(rows(&app.state()), drawer);

    app.send_keys("M-< S-TAB");
    let state = app.state();
    assert_eq!(state["echo"], "OVERVIEW");
    assert_eq!(rows(&state), json!(["* A ▼", "* B ▼", ""]));
    app.send_keys("S-TAB");
    let state = app.state();
    assert_eq!(state["echo"], "CONTENTS...done");
    assert_eq!(rows(&state), json!(["* A ▼", "** A1 ▼", "* B ▼", ""]));
    app.send_keys("S-TAB");
    let state = app.state();
    assert_eq!(state["echo"], "SHOW ALL");
    assert_eq!(rows(&state), drawer);

    // A revert runs Org's opening again.
    app.run_command("revert-buffer", None).unwrap();
    app.wait_for("the content view again", |state| rows(state) == contents);

    goes_by_headings(&mut app);
    shows_context_at_folds(&mut app);
    cycles_a_list_item(&mut app, &scratch);
    moves_an_empty_item(&mut app, &scratch);
    indents_src_code(&mut app, &scratch);
}

/// `C-c C-n`, `C-c C-p`, `C-c C-u` and `C-c C-f` in the content view, from the start; they end
/// on `* B`.
fn goes_by_headings(app: &mut App) {
    // By the headings that show in the content view; the cursor's row is its buffer line.
    let row = |app: &mut App| app.state()["cursor"]["row"].clone();
    app.send_keys("M-< C-c C-n");
    assert_eq!(row(app), 5, "`** A1`");
    app.send_keys("C-c C-n");
    assert_eq!(row(app), 7, "`* B`");
    app.send_keys("C-c C-u");
    assert_eq!(app.state()["echo"], "Already at top level of the outline");
    app.send_keys("C-c C-p C-c C-u");
    assert_eq!(row(app), 0, "`* A`, above `** A1`");
    app.send_keys("C-c C-f");
    assert_eq!(row(app), 7, "`* B`, `* A`'s sibling");
}

/// From the end of the folded `* B`'s line: typing there shows its entry first, and a search
/// into `** A1`'s fold shows Org's context around it.
fn shows_context_at_folds(app: &mut App) {
    // Typing at the end of the folded `* B` shows its entry, then types.
    app.send_keys("C-e !");
    let state = app.state();
    assert_eq!(
        state["echo"],
        "Unfolding invisible region around point before editing"
    );
    assert_eq!(rows(&state), json!(["* A ▼", "** A1 ▼", "* B!", "b", ""]));
    // A search into `** A1`'s fold shows its entry and the headings above, not `* A`'s.
    app.send_keys("M-< C-s x RET");
    assert_eq!(
        rows(&app.state()),
        json!(["* A ▼", "** A1", "x", "* B!", "b", ""])
    );
}

/// In another Org file, `TAB` on a list item with a child: FOLDED, CHILDREN, SUBTREE.
fn cycles_a_list_item(app: &mut App, scratch: &Scratch) {
    let list = scratch.write("list.org", b"* L\n- a\n  body\n  - a1\n    x\n- b\n");
    app.open_file(&list);
    app.wait_for("the list's content view", |state| {
        rows(state) == json!(["* L ▼", ""])
    });
    app.send_keys("C-u C-u C-u TAB M-< C-n TAB");
    let state = app.state();
    assert_eq!(state["echo"], "FOLDED");
    assert_eq!(rows(&state), json!(["* L", "- a ▼", "- b", ""]));
    app.send_keys("TAB");
    let state = app.state();
    assert_eq!(state["echo"], "CHILDREN");
    assert_eq!(
        rows(&state),
        json!(["* L", "- a", "  body", "  - a1 ▼", "- b", ""])
    );
    app.send_keys("TAB");
    let state = app.state();
    assert_eq!(state["echo"], "SUBTREE");
    assert_eq!(
        rows(&state),
        json!(["* L", "- a", "  body", "  - a1", "    x", "- b", ""])
    );
}

/// In a third Org file, `TAB` at an empty item's end moves it under the item before it, and
/// the next `TAB` puts it back.
fn moves_an_empty_item(app: &mut App, scratch: &Scratch) {
    let empty = scratch.write("empty.org", b"* H\n- a\n- \n");
    app.open_file(&empty);
    // The space after the bullet ends the text, and Org shows the white space there.
    app.wait_for("the empty item's content view", |state| {
        rows(state) == json!(["* H ▼ ", ""])
    });
    app.send_keys("C-u C-u C-u TAB M-< C-n C-n C-e TAB");
    assert_eq!(rows(&app.state()), json!(["* H", "- a", "  - ", ""]));
    app.send_keys("TAB");
    assert_eq!(rows(&app.state()), json!(["* H", "- a", "- ", ""]));
}

/// In a fourth Org file, `TAB` on a shell block's code line puts the block at its base, 2
/// columns past it, and the line where the shell puts it; `RET` after it starts a line there.
fn indents_src_code(app: &mut App, scratch: &Scratch) {
    let src = scratch.write(
        "src.org",
        b"#+begin_src sh\nif a; then\necho\nfi\n#+end_src\n",
    );
    app.open_file(&src);
    app.wait_for("the src file", |state| rows(state)[2] == "echo");
    app.send_keys("M-< C-n C-n TAB");
    let block = json!([
        "#+begin_src sh",
        "  if a; then",
        "    echo",
        "  fi",
        "#+end_src",
        ""
    ]);
    assert_eq!(rows(&app.state()), block);
    app.send_keys("C-e RET x");
    assert_eq!(
        rows(&app.state()),
        json!([
            "#+begin_src sh",
            "  if a; then",
            "    echo",
            "    x",
            "  fi",
            "#+end_src",
            ""
        ])
    );
}
