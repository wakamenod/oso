//! Reviewing a pull request in a running instance (ADR 0122, step 12b), against a stand-in
//! `gh` a dev build takes from `OSO_DEV_GH`: `r` on a pull request in `*pull requests*` opens
//! its review, of where its head left the base against its head, which the review menu's `p`
//! shows again, and `gh` is asked about the remote's repository, outside the project.
//!
//! Must not depend on: the app's internals, a real `gh` or the network: the pull request's
//! commits are this clone's own, so nothing is fetched. The fetch, the sides and the worktree
//! found have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::git_pr::{status_with_gh, wait_echo, wait_text};
use super::git_remote::identity;
use super::git_status::project;
use super::harness::Scratch;
use super::review::git;
use super::typing;

/// A branch's commit, as its loose ref names it.
pub(super) fn tip(root: &Path, branch: &str) -> String {
    let path = root.join(".git/refs/heads").join(branch);
    fs::read_to_string(path).unwrap().trim().to_owned()
}

/// A `gh` in `bin` that logs where it ran and what it was asked, and answers `pr view` with
/// the pull request #7 from `base` to `head`, open, and `pr list` with it.
pub(super) fn stand_in_gh(scratch: &Scratch, base: &str, head: &str) -> PathBuf {
    let bin = scratch.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let sides = format!(
        r#"{{"number":7,"title":"Add b","baseRefName":"main","baseRefOid":"{base}",
        "headRefName":"feature","headRefOid":"{head}","isCrossRepository":false,
        "state":"OPEN","isDraft":false}}"#
    );
    let list = r#"[{"number":7,"title":"Add b","headRefName":"feature","author":{"login":"ann"},
"isDraft":false,"reviewDecision":"","statusCheckRollup":[],"url":"https://github.com/o/r/pull/7"}]"#;
    fs::write(bin.join("sides.json"), sides).unwrap();
    fs::write(bin.join("list.json"), list).unwrap();
    let b = bin.display();
    let script = format!(
        "#!/bin/sh\nprintf '%s | %s\\n' \"$(pwd)\" \"$*\" >> '{b}/asked'\n\
         case \"$1 $2\" in\n\
         'pr view') cat '{b}/sides.json' ;;\n\
         'pr list') cat '{b}/list.json' ;;\n\
         *) exit 1 ;;\nesac\n"
    );
    let gh = bin.join("gh");
    fs::write(&gh, script).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn r_on_a_listed_pull_request_reviews_its_changes_and_the_menu_s_p_shows_it_again() {
    let scratch = Scratch::new("review-pr");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    git(
        &root,
        &["remote", "add", "origin", "https://github.com/o/r.git"],
    );
    // `feature`, checked out in a worktree of its own, adds b.txt; `main` moves on after.
    let tree = scratch.path().join("feature-tree");
    let tree_text = tree.to_str().unwrap();
    git(
        &root,
        &["worktree", "add", "-q", "-b", "feature", tree_text],
    );
    fs::write(tree.join("b.txt"), "from the pull request\n").unwrap();
    git(&tree, &["add", "b.txt"]);
    git(&tree, &["commit", "-q", "-m", "Add b"]);
    let head = tip(&root, "feature");
    let bin = stand_in_gh(&scratch, &tip(&root, "main"), &head);
    let mut app = status_with_gh(&scratch, &file, &bin);

    // `N l`, then `r` on the listed one: it opens on the worktree its head is checked out in
    // (ADR 0321, A), whose work tree is its new side.
    app.send_keys("N l");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*pull requests: proj-git*"
    });
    wait_text(&mut app, "the listed one", "#7");
    app.send_keys("M-< C-n r");
    let name = "*review: pull request #7 feature-tree*";
    app.wait_for("the review", |state| state["buffer"]["name"] == name);
    wait_echo(
        &mut app,
        "what gh said",
        "Reviewing #7, checked out here, so the work tree shows \u{b7} feature \u{b7} Add b",
    );
    let shown = wait_text(&mut app, "the pull request's line", "from the pull request");
    assert!(shown.contains("added  b.txt"), "{shown}");
    // The work tree's own changes on `main` are not the pull request's.
    assert!(
        !shown.contains("a.txt") && !shown.contains("new.txt"),
        "{shown}"
    );

    // The review menu's `p` reads the number and, from the main checkout's file, shows the same
    // review again, on the head's worktree: with a review open, `C-u C-c a v` opens the menu
    // (ADR 0160).
    app.send_keys(&format!("C-x b {} RET", typing("a.txt")));
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("C-u C-c a v p 7 RET");
    app.wait_for("the same review", |state| state["buffer"]["name"] == name);
    let names = app.state()["buffers"].to_string();
    assert!(
        !names.contains("pull request #7 feature-tree*<2>")
            && !names.contains("pull request #7 proj-git*"),
        "{names}"
    );

    // Reading it again asked gh again, about the remote's repository, outside the project.
    let views = |asked: &str| {
        (asked.lines())
            .filter(|line| line.contains("pr view 7"))
            .count()
    };
    let mut asked = String::new();
    for _ in 0..200 {
        asked = fs::read_to_string(bin.join("asked")).unwrap_or_default();
        if views(&asked) >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(views(&asked) >= 2, "{asked}");
    for line in asked.lines() {
        let (cwd, args) = line.split_once(" | ").unwrap();
        assert!(!Path::new(cwd).starts_with(&root), "{line}");
        assert!(args.contains("--repo github.com/o/r"), "{line}");
    }
}

/// Work pushed under another name is reviewed where it was made (ADR 0321, A, as amended): its
/// worktree's branch is `fix`, the pull request's head branch `feature`, and a branch just cut
/// from it to stack on is at the same commit.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_pull_request_pushed_under_another_name_opens_on_the_worktree_that_made_its_head() {
    let scratch = Scratch::new("review-pr-renamed");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    let origin = "https://github.com/o/r.git";
    git(&root, &["remote", "add", "origin", origin]);
    let [tree, next] = ["fix-tree", "next-tree"].map(|name| scratch.path().join(name));
    let [tree_text, next_text] = [&tree, &next].map(|path| path.to_str().unwrap());
    git(&root, &["worktree", "add", "-q", "-b", "fix", tree_text]);
    fs::write(tree.join("b.txt"), "from the pull request\n").unwrap();
    git(&tree, &["add", "b.txt"]);
    git(&tree, &["commit", "-q", "-m", "Add b"]);
    git(
        &root,
        &["worktree", "add", "-q", "-b", "next", next_text, "fix"],
    );
    let bin = stand_in_gh(&scratch, &tip(&root, "main"), &tip(&root, "fix"));
    let mut app = status_with_gh(&scratch, &file, &bin);

    // Asked from the main checkout.
    app.send_keys("N l");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*pull requests: proj-git*"
    });
    wait_text(&mut app, "the listed one", "#7");
    app.send_keys("M-< C-n r");
    let name = "*review: pull request #7 fix-tree*";
    app.wait_for("the review", |state| state["buffer"]["name"] == name);
    wait_echo(
        &mut app,
        "what gh said",
        "Reviewing #7, checked out here, so the work tree shows \u{b7} feature \u{b7} Add b",
    );

    // Asked from the worktree itself, it is the same review.
    app.open_file(&tree.join("b.txt"));
    app.wait_for("the worktree's file", |state| {
        state["buffer"]["name"] == "b.txt"
    });
    app.send_keys("C-u C-c a v p 7 RET");
    app.wait_for("the same review", |state| state["buffer"]["name"] == name);
    let names = app.state()["buffers"].to_string();
    assert!(
        !names.contains("pull request #7 fix-tree*<2>")
            && !names.contains("pull request #7 proj-git*")
            && !names.contains("pull request #7 next-tree*"),
        "{names}"
    );
}

/// Work rebased in its worktree and not pushed yet holds no head (ADR 0321, "A tied worktree's
/// file"): the review shows the head's commit from the main checkout, which has no b.rs, and `RET`
/// opens the worktree's file where it is the version under review, else shows that version
/// read-only, where `M-.` says which version it is rather than that it is undefined.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn ret_opens_the_rebased_worktree_s_file_where_it_is_the_version_under_review() {
    let scratch = Scratch::new("review-pr-rebased");
    let file = project(&scratch);
    let root = scratch.path().join("proj-git");
    identity(&root);
    let origin = "https://github.com/o/r.git";
    git(&root, &["remote", "add", "origin", origin]);
    let tree = scratch.path().join("fix-tree");
    let tree_text = tree.to_str().unwrap();
    git(&root, &["worktree", "add", "-q", "-b", "fix", tree_text]);
    fs::write(tree.join("b.rs"), "fn b() {}\n").unwrap();
    git(&tree, &["add", "b.rs"]);
    git(&tree, &["commit", "-q", "-m", "Add b"]);
    let (base, head) = (tip(&root, "main"), tip(&root, "fix"));
    // `main` moves on, and `fix` is rebased onto it.
    fs::write(root.join("c.txt"), "later\n").unwrap();
    git(&root, &["add", "c.txt"]);
    git(&root, &["commit", "-q", "-m", "Add c"]);
    git(&tree, &["rebase", "-q", "main"]);
    let bin = stand_in_gh(&scratch, &base, &head);
    let mut app = status_with_gh(&scratch, &file, &bin);

    app.send_keys("N l");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*pull requests: proj-git*"
    });
    wait_text(&mut app, "the listed one", "#7");
    app.send_keys("M-< C-n r");
    let name = "*review: pull request #7 proj-git*";
    app.wait_for("the review", |state| state["buffer"]["name"] == name);
    wait_echo(
        &mut app,
        "what gh said",
        "Reviewing #7, its head commit shows",
    );
    wait_text(&mut app, "the pull request's line", "+fn b() {}");

    // The worktree's b.rs is the version under review: its file, not a side.
    app.send_keys("M-< n C-n RET");
    app.wait_for("the worktree's file", |state| {
        state["buffer"]["name"] == "b.rs"
            && (state["buffer"]["path"].as_str())
                .is_some_and(|path| path.ends_with("fix-tree/b.rs"))
    });
    wait_echo(
        &mut app,
        "where",
        "#7's version, in fix-tree: the worktree of its branch, which does not hold its head",
    );

    // Edited, unsaved, it is another version: the side, where `M-.` says which.
    app.send_keys("M-< / / SPC");
    wait_text(&mut app, "the edit", "// fn b() {}");
    app.send_keys("C-c a v");
    app.wait_for("the review again", |state| state["buffer"]["name"] == name);
    app.send_keys("RET");
    let side = "*new: b.rs \u{b7} pull request #7*";
    app.wait_for("the side", |state| state["buffer"]["name"] == side);
    wait_echo(&mut app, "why", "Not this checkout's version");
    app.send_keys("M-.");
    wait_echo(
        &mut app,
        "no server",
        "This is pull request #7's version of b.rs, read-only, which no language server follows \u{b7} o in the review opens the checkout's file",
    );
}
