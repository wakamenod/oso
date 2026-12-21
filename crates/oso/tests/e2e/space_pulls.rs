//! A space's pull requests (ADR 0243), against a stand-in `gh` a dev build takes from
//! `OSO_DEV_GH`: a remembered session's worktree makes a space that holds it; `C-c a p` reads
//! the repository and lists the worktree's open pull request; the stand-in merges it, and the
//! merged test of `worktree-list` turns it merged in the list and on the worktree's row of
//! `*Spaces*`, where `y` copies its address; the worktree's removal leaves it listed, its
//! session named with `(gone)`; and `w` copies the address oso builds. A space's orchestrator
//! adds a pull request by hand with `space_pull_add`, read once with `gh pr view`, which
//! `space_status` then gives with no title; the person's `+` adds another and `D` forgets one
//! (ADR 0275). And `review-start`'s `p` reads the space's pull requests as it opens, says so,
//! and takes what came into the open list, what is typed staying (ADR 0322, as amended). And a
//! pull request pushed from the worktree under another name is listed (ADR 0243, as amended).
//!
//! Must not depend on: the app's internals, a real `gh` or the network. The record, its file,
//! the reads' bounds and the list's text have their own tests: the list is a float, whose text
//! the dev socket never gives (ADR 0193), so its rows are told by the addresses `w` copies.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

use super::harness::{App, emergency_dir};
use super::session_tools::{Bridge, FAKE, run_in};
use super::sessions_tree::point_at;
use super::spaces::{PrivateRoot, answer as reply_with, space};
use super::worktrees::{DEADLINE, Flow, asks, keys, text_until};

mod add;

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
    // What `gh pr view` says of the pull requests added by hand (ADR 0275).
    let release = r#"{"number":30,"state":"OPEN","isDraft":false,"title":"Release 30","headRefName":"develop","baseRefName":"main","isCrossRepository":false,"createdAt":"2026-12-01T10:00:00Z"}"#;
    let hotfix = r#"{"number":32,"state":"MERGED","isDraft":false,"title":"Hotfix 32","headRefName":"hotfix","baseRefName":"main","isCrossRepository":false,"createdAt":"2026-12-01T10:00:00Z","mergedAt":"2026-12-02T10:00:00Z"}"#;
    let script = format!(
        "#!/bin/sh\nprintf '%s | %s\\n' \"$(pwd)\" \"$*\" >> '{b}/asked'\n\
         case \"$*\" in\n\
         'pr list'*'--state open'*) if [ -e '{b}/merged' ]; then echo '[]'; else echo '{open}'; fi ;;\n\
         'pr list'*'--state merged'*) if [ -e '{b}/merged' ]; then \
         now=$(date -u +%Y-%m-%dT%H:%M:%SZ); \
         sed -e \"s/{TIP}/$(cat '{b}/tip')/\" -e \"s/NOW/$now/g\" <<'EOF'\n{merged}\nEOF\n else echo '[]'; fi ;;\n\
         'pr view 30 '*) echo '{release}' ;;\n\
         'pr view 32 '*) echo '{hotfix}' ;;\n\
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

/// The name of the list whose float shows, if one does.
pub(super) fn list_shown(state: &serde_json::Value) -> Option<&str> {
    let float = &state["float"];
    (float["buffer"].as_str()).filter(|name| name.starts_with("*pulls: ") && float["shown"] == true)
}

/// `C-c a p`: the list of the space in front opens in its float.
fn open_list(app: &mut App) {
    app.send_keys("C-c a p");
    app.wait_for("the list's float", |state| list_shown(state).is_some());
}

/// The list's pull requests as `REPOSITORY#NUMBER` on GitHub, by the address `w` copies of each
/// from the first one down, the list staying open.
fn rows(app: &mut App) -> Vec<String> {
    let copied = |app: &mut App| {
        app.send_keys("w");
        let state = app.wait_for("what w copied", |state| {
            (state["echo"].as_str()).is_some_and(|echo| {
                echo.starts_with("Copied ") || echo == "No pull request in this list"
            })
        });
        assert!(list_shown(&state).is_some(), "{state}");
        let address = state["echo"]
            .as_str()?
            .strip_prefix("Copied https://github.com/")?;
        Some(address.replace("/pull/", "#"))
    };
    for _ in 0..4 {
        app.send_keys("p");
    }
    let mut rows = Vec::new();
    while let Some(row) = copied(app).filter(|row| !rows.contains(row)) {
        rows.push(row);
        app.send_keys("n");
    }
    rows
}

/// [`rows`] once they are `wanted`.
fn rows_until(app: &mut App, what: &str, wanted: &[&str]) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let rows = rows(app);
        if rows == wanted {
            return;
        }
        assert!(Instant::now() < deadline, "no {what}: {rows:?}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// [`open_list`], then [`rows_until`].
fn list_until(app: &mut App, what: &str, wanted: &[&str]) {
    open_list(app);
    rows_until(app, what, wanted);
}

/// A repository on GitHub, for `gh`, with a worktree `side` holding a commit main does not, and
/// an earlier oso's session `side-work` in it, so that a space holds it; and the stand-in `gh`.
/// Returns the flow, the worktree and the stand-in's directory.
fn space_with_a_worktree() -> (Flow, PathBuf, PathBuf) {
    // Pushed, so that only a merged pull request can say it is merged.
    space_with_a_worktree_pushed("space-pulls", &["-u", "origin", "side"])
}

/// [`space_with_a_worktree`] in the scratch `name`, its branch pushed with `push`.
fn space_with_a_worktree_pushed(name: &str, push: &[&str]) -> (Flow, PathBuf, PathBuf) {
    let flow = Flow::new(name, "");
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
    flow.git(&side, &[&["push", "-q"], push].concat());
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
    app.send_keys("C-c a C-u s");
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
    list_until(&mut app, "the open pull request", &["o/r#7"]);
    let asked = fs::read_to_string(bin.join("asked")).unwrap();
    assert!(asked.contains("| pr list "), "{asked}");
    let state = app.state();
    assert_eq!(list_shown(&state), Some("*pulls: repo*"));
    app.send_keys("q");
    app.wait_for("the list closed", |state| state["float"].is_null());

    // Merged on GitHub: the worktrees' merged test finds it, and the list says so.
    fs::write(bin.join("merged"), "").unwrap();
    worktrees_until(&mut app, &readme, "the merge", "merged (pull request #7)");
    list_until(&mut app, "the merged pull request", &["o/r#7"]);
    app.send_keys("q");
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
    list_until(&mut app, "the gone worktree", &["o/r#7"]);

    // `v` closes the list, and the pull request shows in the window beneath.
    app.send_keys("v");
    app.wait_for("the pull request's buffer", |state| {
        state["float"].is_null() && state["buffer"]["name"] == "*pr: #7*"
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

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_pull_request_pushed_under_another_name_is_listed() {
    let (flow, side, bin) =
        space_with_a_worktree_pushed("space-pulls-name", &["origin", "side:side-v2"]);
    // Its pull request's head is `side-v2` at what was pushed; #8 is another's.
    let tip = fs::read_to_string(bin.join("tip")).unwrap();
    let pull = |number: u32, branch: &str, head: &str| {
        json!({ "number": number, "title": format!("Pull {number}"), "headRefName": branch,
            "headRefOid": head, "isDraft": false, "isCrossRepository": false })
    };
    let open = json!([pull(8, "other", &"8".repeat(40)), pull(7, "side-v2", &tip)]);
    fs::write(bin.join("open.json"), open.to_string()).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n'pr list'*'--state open'*) cat '{}' ;;\n*) exit 1 ;;\nesac\n",
        bin.join("open.json").display()
    );
    let gh = bin.join("gh");
    fs::write(&gh, script).unwrap();
    // Committed to since: the worktree no longer stands at the pull request's head.
    flow.git(
        &side,
        &[
            "commit",
            "-q",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "more",
        ],
    );

    let (mut app, _) = flow.start_with(&[("OSO_DEV_GH", gh.as_os_str())]);
    app.send_keys(&format!("C-c a j {} RET", keys("repo")));
    app.wait_for("the space in front", |state| {
        state["sessions"]["space"] == "repo"
    });
    // #7 alone: #8 is in no list.
    list_until(&mut app, "the pull request", &["o/r#7"]);
}

/// A space of the flow's repository, on GitHub for the stand-in `gh`, made with `C-c a O`,
/// which starts its orchestrator: the instance, the orchestrator's bridge and the stand-in's
/// directory. With `pane` false `*Spaces*` is hidden before there is a space, so that its tree,
/// which reads a repository's pull requests as it first shows it, never does.
fn orchestrated_on_github(flow: &Flow, spaces: &PrivateRoot, pane: bool) -> (App, Bridge, PathBuf) {
    flow.git(
        &flow.repo,
        &["remote", "set-url", "origin", "https://github.com/o/r.git"],
    );
    flow.git(&flow.repo, &["config", "protocol.https.allow", "never"]);
    let bin = flow.scratch.path().join("bin");
    let gh = stand_in_gh(&bin);
    let (mut app, _) = flow.start_with(&[("OSO_DEV_GH", gh.as_os_str())]);
    if !pane {
        app.send_keys("C-c a C-u s");
        app.wait_for("*Spaces*", |state| state["buffer"]["name"] == "*Spaces*");
        app.send_keys("C-c a s");
        app.wait_for("no *Spaces*", |state| state["buffer"]["name"] != "*Spaces*");
    }
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Fix login");
    app.wait_for("the space's directory", |state| {
        space(state, "fix-login").is_some_and(|s| s["directory"].is_string())
    });
    let run = run_in(flow, &spaces.0.join("fix-login"));
    let bridge = Bridge::start(flow, &run);
    (app, bridge, bin)
}

/// The numbers and the states of the pull requests `space_status` gives, each checked to have no
/// title.
fn status_numbers(bridge: &mut Bridge) -> Vec<(u64, String)> {
    let (status, error) = bridge.tool_when_free("space_status", &json!({}));
    assert!(!error, "{status}");
    let pulls = status["pull_requests"].as_array().unwrap();
    assert!(
        pulls.iter().all(|pull| pull.get("title").is_none()),
        "{status}"
    );
    pulls
        .iter()
        .map(|pull| {
            let state = pull["state"].as_str().unwrap();
            (pull["number"].as_u64().unwrap(), state.to_owned())
        })
        .collect()
}

/// The orchestrator's `space_pull_add`: #30 read once and added, then said to be there
/// already; a number `gh` knows nothing of is refused; and `space_status` lists #30.
fn orchestrator_adds(bridge: &mut Bridge) {
    let add = json!({ "repo": "repo", "number": 30 });
    let (added, error) = bridge.tool_when_free("space_pull_add", &add);
    assert!(!error, "{added}");
    assert_eq!(added["added"], true, "{added}");
    assert_eq!(added["state"], "open", "{added}");
    assert_eq!(added["branch"], "develop", "{added}");
    assert_eq!(added["base"], "main", "{added}");
    assert_eq!(added["landed"], false, "{added}");
    assert_eq!(added["added_by_hand"], true, "{added}");
    let (again, error) = bridge.tool_when_free("space_pull_add", &add);
    assert!(!error && again["added"] == false, "{again}");
    let (unknown, error) =
        bridge.tool_when_free("space_pull_add", &json!({ "repo": "repo", "number": 31 }));
    assert!(error, "{unknown}");
    assert!(
        unknown.to_string().contains("PR #31 was not read"),
        "{unknown}"
    );
    let (other, error) =
        bridge.tool_when_free("space_pull_add", &json!({ "repo": "web", "number": 30 }));
    assert!(error, "{other}");
    assert_eq!(status_numbers(bridge), [(30, "open".to_owned())]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_pull_request_is_added_by_hand_and_forgotten() {
    let spaces = PrivateRoot::new("space-pulls-hand");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-pulls-hand", &config, FAKE);
    let (mut app, mut bridge, bin) = orchestrated_on_github(&flow, &spaces, true);
    orchestrator_adds(&mut bridge);

    // The person's list shows it, added by hand, and `+` adds #32 as `gh` says it is: merged.
    list_until(&mut app, "#30 in the list", &["o/r#30"]);
    app.send_keys("+");
    reply_with(
        &mut app,
        "Add pull request (NUMBER or REPO#NUMBER):",
        "repo#32",
    );
    app.wait_for("the add", |state| {
        state["echo"] == "Added PR #32: the space waits on it too"
    });
    rows_until(&mut app, "#32 in the list", &["o/r#30", "o/r#32"]);
    let both = [(30, "open".to_owned()), (32, "merged".to_owned())];
    let mut kept = status_numbers(&mut bridge);
    kept.sort_unstable();
    assert_eq!(kept, both);

    // `D` forgets #30, which no read brings back.
    app.send_keys("p");
    app.send_keys("D");
    app.wait_for("the forget", |state| state["echo"] == "Forgot PR #30");
    rows_until(&mut app, "#30 gone", &["o/r#32"]);
    assert_eq!(status_numbers(&mut bridge), both[1..]);

    // Each was read once, by number, in the repository on GitHub.
    let asked = fs::read_to_string(bin.join("asked")).unwrap();
    for number in [30, 31, 32] {
        let views = asked.lines().filter(|line| {
            line.contains(&format!("| pr view {number} --repo github.com/o/r --json "))
        });
        assert_eq!(views.count(), 1, "{asked}");
    }
}

/// Makes the stand-in `gh` in `bin` slow: `pr list` waits for `bin/go`, then lists none, and
/// `pr view` says from then on that #30 merged, before #32 did.
fn slow_gh(bin: &Path) {
    let b = bin.display();
    let view = |number: u32, state: &str, merged: &str| {
        format!(
            r#"{{"number":{number},"state":"{state}","isDraft":false,"title":"Release {number}","headRefName":"b{number}","baseRefName":"main","isCrossRepository":false,"createdAt":"2026-12-01T10:00:00Z"{merged}}}"#
        )
    };
    let open = view(30, "OPEN", "");
    let merged = view(30, "MERGED", r#","mergedAt":"2026-12-02T10:00:00Z""#);
    let later = view(32, "MERGED", r#","mergedAt":"2026-12-03T10:00:00Z""#);
    let script = format!(
        "#!/bin/sh\nprintf '%s | %s\\n' \"$(pwd)\" \"$*\" >> '{b}/asked'\n\
         case \"$*\" in\n\
         'pr list'*) while [ ! -e '{b}/go' ]; do sleep 0.05; done; echo '[]' ;;\n\
         'pr view 30 '*) if [ -e '{b}/go' ]; then echo '{merged}'; else echo '{open}'; fi ;;\n\
         'pr view 32 '*) echo '{later}' ;;\n\
         *) exit 1 ;;\nesac\n"
    );
    fs::write(bin.join("gh"), script).unwrap();
}

/// What the rows of the innermost prompt's list end with, such as `#30`, and which is selected.
fn rows_listed(state: &serde_json::Value) -> (Vec<String>, u64) {
    let completion = &state["prompts"][0]["completion"];
    let rows = (completion["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row.as_str()?.rsplit(' ').next().map(str::to_owned))
        .collect();
    (rows, completion["selected"].as_u64().unwrap_or(u64::MAX))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn in_a_space_p_reads_its_pull_requests_as_it_opens() {
    let spaces = PrivateRoot::new("space-pulls-read");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-pulls-read", &config, FAKE);
    let (mut app, mut bridge, bin) = orchestrated_on_github(&flow, &spaces, false);
    slow_gh(&bin);
    for number in [30, 32] {
        let add = json!({ "repo": "repo", "number": number });
        let (added, error) = bridge.tool_when_free("space_pull_add", &add);
        assert!(!error, "{added}");
    }

    // The rows kept show at once, and the prompt says a read is on its way.
    app.send_keys("C-u C-c a v");
    app.wait_for("review-start's menu", |state| {
        state["menu"] == "review-start"
    });
    let lists = || {
        let asked = fs::read_to_string(bin.join("asked")).unwrap();
        (asked.lines().filter(|line| line.contains("| pr list "))).count()
    };
    assert_eq!(lists(), 0, "neither the tree nor the menu read them");
    app.send_keys("p");
    let reading =
        |state: &serde_json::Value| state["prompts"][0]["message"] == "Reading from GitHub\u{2026}";
    let listed =
        |rows: &[&str], selected| (rows.iter().map(|r| (*r).to_owned()).collect(), selected);
    app.wait_for("the kept rows, read again", |state| {
        reading(state) && rows_listed(state) == listed(&["#30", "#32"], 0)
    });

    // It says so through typing; then #32 is moved to, and back to #30.
    app.send_keys(&format!("{} C-n C-p", keys("repo")));
    app.wait_for("what is typed, still reading", |state| {
        reading(state) && state["prompts"][0]["text"] == "repo"
    });

    // #30 merged before #32 did, so it comes after it now: still the one selected.
    fs::write(bin.join("go"), "").unwrap();
    app.wait_for("the rows as read", |state| {
        state["prompts"][0]["message"].is_null()
            && state["prompts"][0]["text"] == "repo"
            && rows_listed(state) == listed(&["#32", "#30"], 1)
    });

    // Opened again within the minute, it reads nothing.
    app.send_keys("C-g");
    app.send_keys("C-u C-c a v");
    app.wait_for("review-start's menu again", |state| {
        state["menu"] == "review-start"
    });
    app.send_keys("p");
    app.wait_for("the rows, with no read", |state| {
        state["prompts"][0]["message"].is_null() && rows_listed(state) == listed(&["#32", "#30"], 0)
    });
    assert_eq!(lists(), 1, "once a minute");
}
