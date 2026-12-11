//! A space's pull requests (ADR 0243), against a stand-in `gh` a dev build takes from
//! `OSO_DEV_GH`: a remembered session's worktree makes a space that holds it; `C-c a p` reads
//! the repository and lists the worktree's open pull request; the stand-in merges it, and the
//! merged test of `worktree-list` turns it merged in the list and on the worktree's row of
//! `*Spaces*`, where `y` copies its address; the worktree's removal leaves it listed, its
//! session named with `(gone)`; and `w` copies the address oso builds.
//!
//! Must not depend on: the app's internals, a real `gh` or the network. The record, its file,
//! the reads' bounds and the list's text have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::harness::{App, emergency_dir};
use super::sessions_tree::point_at;
use super::worktrees::{Flow, asks, keys, text_until};

/// The tip of the worktree's branch, which the merged pull request's head must be.
const TIP: &str = "TIP";

/// A `gh` in `bin` that logs where it ran and what it was asked to `asked`: the worktree's open
/// pull request until `bin/merged` exists, then that one merged, with its head at the branch's
/// tip, which `bin/tip` holds, opened and merged as it is asked: after the worktree was made, as
/// a space's record keeps no older pull request of a branch.
fn stand_in_gh(bin: &Path) -> PathBuf {
    fs::create_dir_all(bin).unwrap();
    let b = bin.display();
    let open = r#"[{"number":7,"title":"Add side","headRefName":"side","author":{"login":"ann"},"isDraft":false,"reviewDecision":"","statusCheckRollup":[],"url":"https://github.com/o/r/pull/7","isCrossRepository":false}]"#;
    let merged = r#"[{"number":7,"headRefOid":"TIP","baseRefName":"main","title":"Add side","createdAt":"NOW","mergedAt":"NOW"}]"#;
    let script = format!(
        "#!/bin/sh\nprintf '%s | %s\\n' \"$(pwd)\" \"$*\" >> '{b}/asked'\n\
         case \"$*\" in\n\
         'pr list'*'--state open'*) if [ -e '{b}/merged' ]; then echo '[]'; else echo '{open}'; fi ;;\n\
         'pr list'*'--state merged'*) if [ -e '{b}/merged' ]; then \
         now=$(date -u +%Y-%m-%dT%H:%M:%SZ); \
         sed -e \"s/{TIP}/$(cat '{b}/tip')/\" -e \"s/NOW/$now/g\" <<'EOF'\n{merged}\nEOF\n else echo '[]'; fi ;;\n\
         *) exit 1 ;;\nesac\n"
    );
    let gh = bin.join("gh");
    fs::write(&gh, script).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    gh
}

/// oso's state directory for an instance started in `cwd`: beside its emergency copies.
fn state_dir(cwd: &Path) -> PathBuf {
    emergency_dir(cwd)
        .parent()
        .expect("the emergency copies' directory has a parent")
        .to_path_buf()
}

/// `C-c a p`, then the list's lines once one holds `part`.
fn list_until(app: &mut App, what: &str, part: &str) -> Vec<String> {
    app.send_keys("C-c a p");
    app.wait_for("*pulls: repo*", |state| {
        state["buffer"]["name"] == "*pulls: repo*"
    });
    text_until(app, what, |lines| {
        lines.iter().any(|line| line.contains(part))
    })
}

/// A repository on GitHub, for `gh`, with a worktree `side` holding a commit main does not, and
/// an earlier oso's session `side-work` in it, so that a space holds it; and the stand-in `gh`.
/// Returns the flow, the worktree and the stand-in's directory.
fn space_with_a_worktree() -> (Flow, PathBuf, PathBuf) {
    let flow = Flow::new("space-pulls", "");
    // A worktree with work of its own, a commit main does not hold.
    let side = flow.repo.join(".claude/worktrees/side");
    fs::create_dir_all(side.parent().unwrap()).unwrap();
    flow.git(
        &flow.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side",
            side.to_str().unwrap(),
        ],
    );
    flow.scratch
        .write("repo/.claude/worktrees/side/work.txt", b"work\n");
    flow.git(&side, &["add", "work.txt"]);
    flow.git(&side, &["commit", "-q", "--no-gpg-sign", "-m", "work"]);
    let tip = flow.git(&side, &["rev-parse", "HEAD"]);
    // Pushed, so that only a merged pull request can say it is merged.
    flow.git(&side, &["push", "-q", "-u", "origin", "side"]);
    // The repository is on GitHub, for `gh`; nothing is fetched or pushed from here on.
    flow.git(
        &flow.repo,
        &["remote", "set-url", "origin", "https://github.com/o/r.git"],
    );
    // A landed judgment's fetch (ADR 0275) of that address fails at once, with no network.
    flow.git(&flow.repo, &["config", "protocol.https.allow", "never"]);
    let bin = flow.scratch.path().join("bin");
    stand_in_gh(&bin);
    fs::write(bin.join("tip"), tip.trim()).unwrap();

    // An earlier oso's session in the worktree: its space holds it.
    let side = fs::canonicalize(&side).unwrap();
    let state = state_dir(&flow.repo);
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let place = side.display();
    let line = format!(
        r#"{{"id":"00000001-0000-4000-8000-000000000000","name":"side-work","directory":"{place}","root":"{place}","origin":"person","pinned":false,"archived":false,"changed":1794512815000}}"#
    );
    let record = state.join("sessions");
    fs::write(&record, line + "\n").unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();

    (flow, side, bin)
}

/// `worktree-list` from `readme`, once a row says `part`.
fn worktrees_until(app: &mut App, readme: &serde_json::Value, what: &str, part: &str) {
    app.show_buffer(readme);
    app.send_keys(&format!("M-x {} RET", keys("worktree-list")));
    app.wait_for("*Worktrees*", |state| {
        state["buffer"]["name"] == "*Worktrees*"
    });
    text_until(app, what, |lines| {
        lines.iter().any(|line| line.contains(part))
    });
}

/// The worktree's row in `*Spaces*` says its pull request landed, and `y` on it copies the
/// address; `q` goes back.
fn row_copies(app: &mut App) {
    let text = |state: &serde_json::Value| {
        state["sessions"]["list"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    app.send_keys("C-c a s");
    let state = app.wait_for("the row's landed line", |state| {
        state["buffer"]["name"] == "*Spaces*" && text(state).contains("PR #7 landed")
    });
    let rows = text(&state);
    let at = rows
        .lines()
        .position(|row| row.contains("PR #7 landed"))
        .unwrap();
    point_at(app, at);
    app.send_keys("y");
    app.wait_for("the row's copy", |state| {
        state["echo"] == "Copied https://github.com/o/r/pull/7"
    });
    app.send_keys("q");
    app.wait_for("back from *Spaces*", |state| {
        state["buffer"]["name"] != "*Spaces*"
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_s_pull_request_is_listed_open_then_merged_and_past_its_worktree() {
    let (flow, side, bin) = space_with_a_worktree();
    let gh = bin.join("gh");
    let (mut app, readme) = flow.start_with(&[("OSO_DEV_GH", gh.as_os_str())]);
    app.send_keys(&format!("C-c a j {} RET", keys("repo")));
    app.wait_for("the space in front", |state| {
        state["sessions"]["space"] == "repo"
    });

    // The list reads the repository, and shows the worktree's open pull request.
    let lines = list_until(&mut app, "the open pull request", "#7  open");
    let row = lines.iter().find(|line| line.contains("#7")).unwrap();
    assert!(
        row.contains("side-work") && row.ends_with("Add side"),
        "{lines:?}"
    );
    assert!(
        lines[0].starts_with("Pull requests of repo, read "),
        "{lines:?}"
    );

    // Merged on GitHub: the worktrees' merged test finds it, and the list says so.
    fs::write(bin.join("merged"), "").unwrap();
    worktrees_until(&mut app, &readme, "the merge", "merged (pull request #7)");
    list_until(&mut app, "the merged pull request", "#7  landed ");
    row_copies(&mut app);

    // Its worktree removed, it stays listed, its session's name saying so.
    let row = ".claude/worktrees/side  side";
    worktrees_until(&mut app, &readme, "the row", row);
    app.send_keys("M-< C-n C-n D");
    app.wait_for("the question", |state| {
        asks(state).is_some_and(|q| q.starts_with("Remove worktree "))
    });
    app.send_keys("y");
    app.wait_for("the removal", |state| {
        !side.exists()
            && state["echo"]
                .as_str()
                .is_some_and(|echo| echo.starts_with("Removed worktree "))
    });
    let lines = list_until(&mut app, "the gone worktree", "side-work (gone)");
    assert!(
        lines.iter().any(|line| line.contains("#7  landed ")),
        "{lines:?}"
    );

    // `w` copies the address oso builds.
    let at = lines.iter().position(|line| line.contains("#7")).unwrap();
    app.send_keys(&format!("M-< {}w", "C-n ".repeat(at)));
    app.wait_for("the copy", |state| {
        state["echo"] == "Copied https://github.com/o/r/pull/7"
    });

    // `gh` ran in oso's own directory, never in the repository or its worktree; here the
    // state directory lies inside the repository's directory.
    let asked = fs::read_to_string(bin.join("asked")).unwrap();
    let state = fs::canonicalize(state_dir(&flow.repo)).unwrap();
    let repo = fs::canonicalize(&flow.repo).unwrap();
    assert!(
        asked.lines().all(|line| {
            let cwd = Path::new(line.split(" | ").next().unwrap_or_default());
            cwd.starts_with(&state) || !cwd.starts_with(&repo)
        }),
        "{asked}"
    );
}
