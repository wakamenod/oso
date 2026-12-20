//! `+` in the list of a space of four repositories, none of which has a buffer open (ADR 0243,
//! as amended): the trusted ones are read for the list, and the fourth is said not to be
//! trusted; the prompt names them; one typed by its name on GitHub or as an address is added;
//! and why one was not stands in the list, until the next `+` or `g`.
//!
//! Must not depend on: the app's internals, a real `gh` or the network. What a name means and the
//! list's text have their own tests.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::{list_until, stand_in_gh, state_dir};
use crate::harness::App;
use crate::spaces::{answer, switch_space};
use crate::starts::record_line;
use crate::worktrees::{Flow, asks, text_until};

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

/// `+` answered with `typed`, the prompt naming the repositories; then the list once `shows`.
fn add(app: &mut App, typed: &str, shows: &dyn Fn(&[String]) -> bool) -> Vec<String> {
    app.send_keys("+");
    let state = app.wait_for("the prompt", |state| asks(state).is_some());
    let prompt = asks(&state).unwrap();
    assert!(prompt.contains("REPO: api, docs, site, tools"), "{prompt}");
    answer(app, "Add pull request (", typed);
    text_until(app, typed, |lines| shows(lines))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_of_four_repositories_is_read_and_says_why_one_was_not_added() {
    let (flow, bin) = space_of_four();
    let gh = bin.join("gh");
    let (mut app, _) = flow.start_with(&[("OSO_DEV_GH", gh.as_os_str())]);
    switch_space(&mut app, "repo");

    // The three trusted ones are read though no buffer of theirs is open; `tools` is not.
    let open = "3 are open in the repositories read: + adds one by number";
    let lines = list_until(&mut app, "the three open", open);
    let has = |lines: &[String], part: &str| lines.iter().any(|line| line.contains(part));
    let untrusted = "\u{2717} tools not read: oso does not trust it";
    assert!(has(&lines, untrusted), "{lines:?}");
    assert_eq!(asked(&bin, "| pr list ").len(), 3);
    assert!(asked(&bin, "github.com/o/tools").is_empty());

    // Why one was not added stands in the list, with the names that can be typed.
    let failed = |part: &'static str| move |lines: &[String]| has(lines, part);
    let lines = add(
        &mut app,
        "wbe#30",
        &failed("wbe#30 not added: no repository"),
    );
    assert!(
        has(&lines, "Its repositories: api (o/api-server), docs, site"),
        "{lines:?}"
    );
    let lines = add(
        &mut app,
        "tools#30",
        &failed("tools#30 not added: oso does"),
    );
    assert!(!has(&lines, "wbe"), "{lines:?}");
    add(
        &mut app,
        "web#31",
        &failed("web#31 not added: PR #31 was not"),
    );
    assert_eq!(
        asked(&bin, "| pr view 31 --repo github.com/o/Web ").len(),
        1
    );

    // An address adds it, its repository called otherwise in the space.
    let address = "https://github.com/O/api-server/pull/30/files";
    let lines = add(&mut app, address, &failed("Release 30"));
    assert!(!has(&lines, "not added"), "{lines:?}");
    let views = asked(&bin, "| pr view 30 ");
    assert_eq!(views.len(), 1, "{views:?}");
    assert!(
        views[0].contains("--repo github.com/o/api-server "),
        "{views:?}"
    );

    // `g` takes the last failure away.
    add(&mut app, "seven", &failed("seven not added: type a number"));
    app.send_keys("g");
    text_until(&mut app, "no failure", |lines| !has(lines, "not added"));
}
