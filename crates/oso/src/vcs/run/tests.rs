//! A repository's run thread over temporary repositories: a commit with its message and its
//! output, a hook that fails and the name the failure gives, `--no-verify`, the message an
//! amend starts from, a stop that ends a hook and leaves no lock, and a root it refuses; with a
//! remote (`remote`), over what is stopped (`sequence`, step 3a), and over stashes (`stash`)
//! and branches (`branch`, step 3b), and a graph's runs (`graph`, step 4b), and the index's
//! lock a stop leaves or a failure finds (`lock`), a commit refused once `HEAD` moved
//! (`head`), and a run refused while another worktree's goes (`slot`).
//!
//! Must not depend on: `app`, `dispatch` or winit.

#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use oso_core::editor::{CommitKind, CommitSwitches};

use super::{RunEnd, RunReport, RunRequest, Runner};
use crate::git::TrustedRoot;
use crate::review::tests::{Repo, Template};
use crate::vcs::commit::Head;

mod branch;
mod graph;
mod head;
mod lock;
mod merge;
mod pr;
mod remote;
mod sequence;
#[cfg(unix)]
mod slot;
mod stash;
mod tag;

/// A repository with a first commit, its own identity and no signing, its files as written:
/// a machine's `core.autocrlf`, as Windows' runners set, would turn `\n` into `\r\n` on checkout.
pub(super) fn repo(name: &str) -> Repo {
    FIRST.copy(name)
}

/// What [`repo`] copies.
// `cfg(test)` again, as this file is a test module only through `run.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static FIRST: Template = Template::new("run-first", |name| {
    let repo = Repo::new(name);
    repo.configure(
        "[core]\n\tautocrlf = false\n[user]\n\tname = t\n\temail = t@t\n\
         [commit]\n\tgpgsign = false\n",
    );
    std::fs::write(repo.root.join("a.txt"), "one\n").unwrap();
    repo.git(&["add", "a.txt"]);
    repo.git(&["commit", "-q", "-m", "first"]);
    repo
});

pub(super) fn runner(repo: &Repo) -> (Runner, mpsc::Receiver<RunReport>) {
    let (sent, got) = mpsc::channel();
    let runner = Runner::start(
        TrustedRoot::for_tests(repo.root.clone()),
        (Some(repo.dir.join("state")), super::Slots::default()),
        move |report| sent.send(report).is_ok(),
    )
    .unwrap();
    (runner, got)
}

/// The reports until a run ends, the end, and the output it wrote.
pub(super) fn until_end(got: &mpsc::Receiver<RunReport>) -> (RunEnd, String, bool) {
    let mut output = String::new();
    let mut began = false;
    loop {
        match got.recv_timeout(Duration::from_secs(30)).expect("a report") {
            RunReport::Began { line } => {
                began = true;
                output.push_str(&line);
            }
            RunReport::Output(text) => output.push_str(&text),
            RunReport::Elapsed(_)
            | RunReport::Progress(_)
            | RunReport::Planned(_)
            | RunReport::Sources(_)
            | RunReport::Branches(_)
            | RunReport::DeletePlanned { .. }
            | RunReport::MergePlanned(_)
            | RunReport::Tag(_)
            | RunReport::Message(_)
            | RunReport::Subjects { .. }
            | RunReport::Discarded(_)
            | RunReport::Restored(_)
            | RunReport::Locked(_)
            | RunReport::LockRemoved { .. } => {}
            RunReport::Ended(end) => return (end, output, began),
        }
    }
}

pub(super) fn commit(message: &str, switches: CommitSwitches) -> RunRequest {
    RunRequest::Commit {
        kind: CommitKind::New,
        switches,
        message: Some(message.as_bytes().to_vec()),
        pass: Vec::new(),
        target: None,
        head: Head {
            id: None,
            branch: Some(b"main".to_vec()),
        },
    }
}

/// Where `HEAD` of `repo` is, as the status would give it.
pub(super) fn head_of(repo: &Repo) -> Head {
    let line = |args: &[&str]| {
        let out = String::from_utf8(repo.git(args)).unwrap();
        out.trim().to_owned()
    };
    let branch = line(&["symbolic-ref", "--short", "HEAD"]);
    Head {
        id: Some(line(&["rev-parse", "HEAD"])),
        branch: Some(branch.into_bytes()),
    }
}

pub(super) fn subject(repo: &Repo) -> String {
    String::from_utf8(repo.git(&["log", "-1", "--format=%s"]))
        .unwrap()
        .trim()
        .to_owned()
}

#[cfg(unix)]
pub(super) fn hook(repo: &Repo, name: &str, script: &str) {
    let path = repo.root.join(".git/hooks").join(name);
    std::fs::write(&path, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// A pre-commit hook in `repo` that marks the first path as it starts and the second if it
/// goes on for 30 s.
#[cfg(unix)]
pub(super) fn slow_hook(repo: &Repo) -> (PathBuf, PathBuf) {
    let began = repo.dir.join("hook-began");
    let went_on = repo.dir.join("hook-went-on");
    let script = format!(
        "#!/bin/sh\ntouch '{}'\nsleep 30\ntouch '{}'\n",
        began.display(),
        went_on.display()
    );
    hook(repo, "pre-commit", &script);
    (began, went_on)
}

/// Waits for the hook to mark `began`, by when git holds the index's lock. A stop timed by a
/// sleep instead can come while a loaded machine still starts git, before the hook, and git
/// stopped as it takes the lock can leave it behind.
#[cfg(unix)]
pub(super) fn hook_began(began: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !began.exists() {
        assert!(Instant::now() < deadline, "the hook did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_commit_takes_its_message_and_leaves_out_comment_lines() {
    let repo = repo("run-commit");
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let (runner, got) = runner(&repo);
    assert!(runner.ask(commit(
        "Change a\n\n# not this\nBody\n",
        CommitSwitches::default()
    )));
    let (end, output, began) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(began);
    assert!(output.starts_with("$ git -c core.commentChar=# commit --cleanup=strip --file=-\n"));
    assert_eq!(subject(&repo), "Change a");
    let body = String::from_utf8(repo.git(&["log", "-1", "--format=%b"])).unwrap();
    assert_eq!(body.trim(), "Body");
}

#[cfg(unix)]
#[test]
fn a_failing_hook_is_named_and_no_verify_leaves_it_out() {
    let repo = repo("run-hook");
    hook(
        &repo,
        "pre-commit",
        "#!/bin/sh\necho checks failed >&2\nexit 1\n",
    );
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let (runner, got) = runner(&repo);
    runner.ask(commit("Change a\n", CommitSwitches::default()));
    let (end, output, _) = until_end(&got);
    assert_eq!(
        end,
        RunEnd::Failed {
            said: "commit failed (hook pre-commit): $ shows the output".into(),
            hooks: vec!["pre-commit"],
        }
    );
    assert!(output.contains("checks failed\n"), "{output}");
    assert_eq!(subject(&repo), "first");
    let switches = CommitSwitches {
        no_verify: true,
        ..CommitSwitches::default()
    };
    runner.ask(commit("Change a\n", switches));
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert!(output.contains("--no-verify"));
    assert_eq!(subject(&repo), "Change a");
}

#[test]
fn an_amend_starts_from_the_message_of_head() {
    let repo = repo("run-message");
    let (runner, got) = runner(&repo);
    runner.ask(RunRequest::Message);
    let Ok(RunReport::Message(read)) = got.recv_timeout(Duration::from_secs(30)) else {
        panic!("a message");
    };
    let (message, head) = read.unwrap();
    assert_eq!(message.trim(), "first");
    assert_eq!(head, head_of(&repo));
    runner.ask(RunRequest::Commit {
        kind: CommitKind::Reword,
        switches: CommitSwitches::default(),
        message: Some(b"First, reworded\n".to_vec()),
        pass: Vec::new(),
        target: None,
        head,
    });
    let (end, output, _) = until_end(&got);
    assert_eq!(end, RunEnd::Done, "{output}");
    assert_eq!(subject(&repo), "First, reworded");
    let count = String::from_utf8(repo.git(&["rev-list", "--count", "HEAD"])).unwrap();
    assert_eq!(count.trim(), "1");
}

/// The subjects the run thread of `repo` reads.
fn subjects_of(repo: &Repo) -> Vec<String> {
    let (thread, got) = runner(repo);
    thread.ask(RunRequest::Subjects);
    match got.recv_timeout(Duration::from_secs(30)).expect("a report") {
        RunReport::Subjects { subjects, id } => {
            if cfg!(unix) {
                assert_eq!(id.map(|id| id.len()), Ok(8));
            }
            subjects
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_last_subjects_are_read_newest_first_and_none_before_the_first_commit() {
    let repo = repo("run-subjects");
    let changes: Vec<(String, String)> = (2..=7)
        .map(|n| (format!("{n}\n"), format!("change {n}")))
        .collect();
    let commits: Vec<(&str, &[u8], &str)> = changes
        .iter()
        .map(|(text, message)| ("a.txt", text.as_bytes(), message.as_str()))
        .collect();
    repo.import(&commits);
    assert_eq!(
        subjects_of(&repo),
        ["change 7", "change 6", "change 5", "change 4", "change 3"]
    );
    assert!(subjects_of(&Repo::new("run-subjects-none")).is_empty());
}

#[cfg(unix)]
#[test]
fn a_stop_ends_the_hook_and_leaves_no_lock() {
    let repo = repo("run-stop");
    let (began, marker) = slow_hook(&repo);
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let (runner, got) = runner(&repo);
    runner.ask(commit("Change a\n", CommitSwitches::default()));
    let Ok(RunReport::Began { .. }) = got.recv_timeout(Duration::from_secs(30)) else {
        panic!("the run begins");
    };
    hook_began(&began);
    runner.stop();
    let (end, _, _) = until_end(&got);
    assert_eq!(end, RunEnd::Stopped);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!marker.exists());
    assert!(!repo.root.join(".git/index.lock").exists());
    assert_eq!(subject(&repo), "first");
}

#[test]
fn a_root_no_longer_trusted_runs_nothing() {
    let repo = repo("run-revoked");
    let root = TrustedRoot::for_tests(repo.root.clone());
    let (sent, got) = mpsc::channel();
    let runner = Runner::start(
        root.clone(),
        (Some(repo.dir.join("state")), super::Slots::default()),
        move |report| sent.send(report).is_ok(),
    )
    .unwrap();
    root.revoke();
    runner.ask(commit("Nothing\n", CommitSwitches::default()));
    let (end, output, began) = until_end(&got);
    assert!(matches!(end, RunEnd::Refused(_)), "{end:?}");
    assert!(!began && output.is_empty());
    assert_eq!(subject(&repo), "first");
}

#[test]
fn a_flood_is_sent_as_its_end_with_what_was_left_out() {
    let mut waiting = super::stream::Waiting::default();
    assert_eq!(waiting.take(), None);
    let line = format!("{}\n", "y".repeat(99));
    for _ in 0..(3 * super::MAX_FLUSH / line.len()) {
        waiting.push(&line);
    }
    let sent = waiting.take().unwrap();
    let (said, rest) = sent.split_once('\n').unwrap();
    assert!(
        said.starts_with("[… ") && said.ends_with(" bytes left out]"),
        "{said}"
    );
    assert!(rest.len() <= super::MAX_FLUSH);
    assert!(rest.ends_with(&line) && rest.starts_with('y'));
    waiting.push("last\n");
    assert_eq!(waiting.take().as_deref(), Some("last\n"));
}

#[cfg(unix)]
#[test]
fn a_root_revoked_while_a_hook_runs_stops_it() {
    let repo = repo("run-revoke-mid");
    let (began, marker) = slow_hook(&repo);
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let root = TrustedRoot::for_tests(repo.root.clone());
    let (sent, got) = mpsc::channel();
    let runner = Runner::start(
        root.clone(),
        (Some(repo.dir.join("state")), super::Slots::default()),
        move |report| sent.send(report).is_ok(),
    )
    .unwrap();
    runner.ask(commit("Change a\n", CommitSwitches::default()));
    let Ok(RunReport::Began { .. }) = got.recv_timeout(Duration::from_secs(30)) else {
        panic!("the run begins");
    };
    hook_began(&began);
    let revoked = Instant::now();
    root.revoke();
    let (end, _, _) = until_end(&got);
    assert_eq!(end, RunEnd::Stopped);
    assert!(revoked.elapsed() < crate::git::GRACE);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!marker.exists());
    assert_eq!(subject(&repo), "first");
}

#[cfg(unix)]
#[test]
fn the_runner_ends_its_run_as_oso_ends() {
    let repo = repo("run-end");
    let marker = repo.dir.join("hook-went-on");
    let script = format!("#!/bin/sh\nsleep 30\ntouch '{}'\n", marker.display());
    hook(&repo, "pre-commit", &script);
    std::fs::write(repo.root.join("a.txt"), "two\n").unwrap();
    repo.git(&["add", "a.txt"]);
    let (runner, got) = runner(&repo);
    runner.ask(commit("Change a\n", CommitSwitches::default()));
    let Ok(RunReport::Began { .. }) = got.recv_timeout(Duration::from_secs(30)) else {
        panic!("the run begins");
    };
    runner.end();
    let (end, _, _) = until_end(&got);
    assert!(matches!(end, RunEnd::Failed { .. }), "{end:?}");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!marker.exists());
}
