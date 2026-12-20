//! `+` in the list of a space of four repositories, none of which has a buffer open (ADR 0243,
//! as amended): the trusted ones are read for the list, and the fourth is not; the prompt names
//! them; one typed by its name on GitHub or as an address is added; one that cannot be leaves the
//! list open as it was; and `a` lists every space's and goes back.
//!
//! Must not depend on: the app's internals, a real `gh` or the network. What a name means, why one
//! was not added and the list's text have their own tests.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use super::{list_shown, open_list, rows, rows_until, stand_in_gh, state_dir};
use crate::harness::App;
use crate::spaces::{answer, switch_space};
use crate::starts::record_line;
use crate::worktrees::{DEADLINE, Flow, asks};

/// Writes `text` to `path`, for this user alone.
fn write_private(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// A space `repo` of four repositories on GitHub, `api` and `site` called otherwise there,
/// with all but `tools` in the record of trusted projects; and the stand-in `gh`'s directory.
fn space_of_four() -> (Flow, PathBuf) {
    let flow = Flow::new("space-pulls-four", "");
    let mut members = Vec::new();
    let mut trusted = String::new();
    for (name, github) in [
        ("api", "api-server"),
        ("docs", "docs"),
        ("site", "Web"),
        ("tools", "tools"),
    ] {
        let root = flow.scratch.path().join(name);
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let address = format!("https://github.com/o/{github}.git");
        flow.git(&root, &["init", "-q", "-b", "main"]);
        let base = [
            "commit",
            "-q",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "base",
        ];
        flow.git(&root, &base);
        flow.git(&root, &["remote", "add", "origin", &address]);
        // Nothing is fetched from that address.
        flow.git(&root, &["config", "protocol.https.allow", "never"]);
        let meta = fs::metadata(&root).unwrap();
        members.push(format!(
            r#"{{"root":"{}","identity":[{},{}]}}"#,
            root.display(),
            meta.dev(),
            meta.ino()
        ));
        if name != "tools" {
            trusted.push_str(&record_line(&root));
        }
    }
    write_private(&flow.scratch.path().join("trusted-projects"), &trusted);
    let state = state_dir(&flow.repo);
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let space = format!(
        r#"{{"id":"{}","name":"repo","description":"Four","issue":"","members":[{}],"archived":false,"earlier":[],"worktrees":[],"created":1,"changed":1}}"#,
        "7".repeat(32),
        members.join(",")
    );
    write_private(&state.join("spaces"), &(space + "\n"));
    let bin = flow.scratch.path().join("bin");
    stand_in_gh(&bin);
    (flow, bin)
}

/// What the stand-in `gh` was asked that holds `part`.
fn asked(bin: &Path, part: &str) -> Vec<String> {
    let asked = fs::read_to_string(bin.join("asked")).unwrap_or_default();
    let of = asked.lines().filter(|line| line.contains(part));
    of.map(str::to_owned).collect()
}

/// What the stand-in `gh` was asked that holds `part`, once it was `times`.
fn asked_until(bin: &Path, part: &str, times: usize) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let of = asked(bin, part);
        if of.len() >= times {
            assert_eq!(of.len(), times, "{of:?}");
            return of;
        }
        assert!(Instant::now() < deadline, "{part} was not asked: {of:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// `+` answered with `typed`, the prompt naming the repositories; then the list is back.
fn add(app: &mut App, typed: &str) {
    app.send_keys("+");
    let state = app.wait_for("the prompt", |state| asks(state).is_some());
    assert!(list_shown(&state).is_none(), "the prompt hides it");
    let prompt = asks(&state).unwrap();
    assert!(prompt.contains("REPO: api, docs, site, tools"), "{prompt}");
    answer(app, "Add pull request (", typed);
    app.wait_for("the list again", |state| list_shown(state).is_some());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_of_four_repositories_is_read_and_one_not_added_leaves_the_list_open() {
    let (flow, bin) = space_of_four();
    let gh = bin.join("gh");
    let (mut app, _) = flow.start_with(&[("OSO_DEV_GH", gh.as_os_str())]);
    switch_space(&mut app, "repo");

    // The three trusted ones are read though no buffer of theirs is open; `tools` is not.
    open_list(&mut app);
    asked_until(&bin, "| pr list ", 3);
    assert!(asked(&bin, "github.com/o/tools").is_empty());
    assert!(rows(&mut app).is_empty());

    // Those that cannot be added: no such repository, one not trusted, one `gh` does not know.
    // The list stays open, with the reason in it and not in the echo area.
    for typed in ["wbe#30", "tools#30", "seven", "web#31"] {
        add(&mut app, typed);
        if typed == "web#31" {
            asked_until(&bin, "| pr view 31 --repo github.com/o/Web ", 1);
        }
        app.wait_for("nothing under way", |state| {
            list_shown(state) == Some("*pulls: repo*") && state["echo"] == ""
        });
        assert!(rows(&mut app).is_empty(), "{typed}");
    }
    assert!(asked(&bin, "| pr view 30 ").is_empty());

    // An address adds it, its repository called otherwise in the space.
    add(&mut app, "https://github.com/O/api-server/pull/30/files");
    // Before any key: what is said of an add takes the place of what `w` answered.
    app.wait_for("#30 added", |state| {
        state["echo"] == "Added PR #30: the space waits on it too"
    });
    rows_until(&mut app, "#30", &["o/api-server#30"]);
    let views = asked_until(&bin, "| pr view 30 ", 1);
    assert!(
        views[0].contains("--repo github.com/o/api-server "),
        "{views:?}"
    );

    // `a` lists every space's, and goes back.
    app.send_keys("a");
    app.wait_for("every space's", |state| {
        list_shown(state) == Some("*pulls: every space*")
    });
    assert_eq!(rows(&mut app), ["o/api-server#30"]);
    app.send_keys("a");
    app.wait_for("the space's", |state| {
        list_shown(state) == Some("*pulls: repo*")
    });

    // A key the list does not have closes it.
    app.send_keys("C-f");
    app.wait_for("the list closed", |state| state["float"].is_null());
    assert!(!app.state()["buffers"].to_string().contains("*pulls: "));
}
