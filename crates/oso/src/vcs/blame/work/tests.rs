//! An annotation's thread over a temporary repository: a buffer's text with a line not yet
//! committed, a revision's file, the columns laid out again without git, a revision that names
//! nothing, and a root no longer trusted, which runs no git; from step 2 steps through a renamed
//! file's history, and past its ends.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use oso_core::rope::Rope;

use super::{BlameReport, BlameRequest, BlameWorker, Input};
use crate::git::TrustedRoot;
use crate::review::tests::{Repo, Template};

/// `a.txt` of two lines, the second changed by a later commit: a copy of [`CHANGED`].
fn repo(name: &str) -> Repo {
    CHANGED.copy(name)
}

/// What [`repo`] copies.
// `cfg(test)` again, as this file is a test module only through `work.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static CHANGED: Template = Template::new("blame-changed", |name| {
    let repo = Repo::new(name);
    repo.write("a.txt", b"one\ntwo\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "first", "--date=2020-01-01T00:00:00Z"]);
    repo.write("a.txt", b"one\nTWO\n");
    repo.git(&["add", "-A"]);
    repo.git(&[
        "commit",
        "-q",
        "-m",
        "second",
        "--date=2024-01-01T00:00:00Z",
    ]);
    repo
});

fn worker(root: TrustedRoot, repo: &Repo) -> (BlameWorker, mpsc::Receiver<BlameReport>) {
    let (sent, got) = mpsc::channel();
    let worker = BlameWorker::start(root, Some(repo.dir.join("state")), move |report| {
        sent.send(report).is_ok()
    })
    .unwrap();
    (worker, got)
}

fn next(got: &mpsc::Receiver<BlameReport>) -> BlameReport {
    got.recv_timeout(Duration::from_secs(30)).expect("a report")
}

fn text(report: BlameReport) -> (u64, String, Option<String>) {
    match report {
        BlameReport::Laid {
            generation,
            laid,
            commit,
            ..
        } => (generation, laid.text.text().to_string(), commit),
        BlameReport::Failed { why, .. } => panic!("failed: {why}"),
        BlameReport::Said { said, .. } => panic!("said: {said}"),
        BlameReport::File { .. } => panic!("a file"),
    }
}

#[test]
fn a_buffers_text_says_which_lines_are_not_committed() {
    let repo = repo("blame-text");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let input = Input::Text {
        text: Rope::from("one\nTWO\nthree\n"),
        bom: false,
    };
    assert!(worker.ask(BlameRequest::Read {
        generation: 1,
        path: b"a.txt".to_vec(),
        input,
        columns: true,
    }));
    let (generation, shown, commit) = text(next(&got));
    assert_eq!(generation, 1);
    assert_eq!(commit, None);
    let rows: Vec<&str> = shown.lines().collect();
    assert_eq!(rows.len(), 3, "{shown}");
    assert!(
        rows[0].contains(" (t ") && rows[0].ends_with(" 2020-01-01 1) one"),
        "{shown}"
    );
    assert!(
        rows[1].contains(" (t ") && rows[1].ends_with(" 2024-01-01 2) TWO"),
        "{shown}"
    );
    assert!(
        rows[2].trim_start().starts_with("(uncommitted ") && rows[2].ends_with(" 3) three"),
        "{shown}"
    );
    // The columns go and come back without git.
    assert!(worker.ask(BlameRequest::Lay {
        generation: 2,
        columns: false
    }));
    let (generation, shown, _) = text(next(&got));
    assert_eq!(generation, 2);
    assert_eq!(shown, "one\nTWO\nthree\n");
}

#[test]
fn a_revision_annotates_its_file() {
    let repo = repo("blame-revision");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    assert!(worker.ask(BlameRequest::Read {
        generation: 3,
        path: b"a.txt".to_vec(),
        input: Input::Revision("HEAD~1".into()),
        columns: true,
    }));
    let (_, shown, commit) = text(next(&got));
    let first = String::from_utf8(repo.git(&["rev-parse", "HEAD~1"])).unwrap();
    assert_eq!(commit.as_deref(), Some(first.trim()));
    let rows: Vec<&str> = shown.lines().collect();
    assert!(rows[1].ends_with(" 2020-01-01 2) two"), "{shown}");
    // A revision that names nothing, or reads as an option, says so.
    for revision in ["no-such-branch", "--all"] {
        assert!(worker.ask(BlameRequest::Read {
            generation: 4,
            path: b"a.txt".to_vec(),
            input: Input::Revision(revision.into()),
            columns: true,
        }));
        assert!(
            matches!(next(&got), BlameReport::Failed { generation: 4, .. }),
            "{revision}"
        );
    }
}

#[test]
fn a_root_no_longer_trusted_runs_no_git() {
    let repo = repo("blame-revoked");
    let root = TrustedRoot::for_tests(repo.root.clone());
    let (worker, got) = worker(root.clone(), &repo);
    root.revoke();
    assert!(worker.ask(BlameRequest::Read {
        generation: 5,
        path: b"a.txt".to_vec(),
        input: Input::Revision("HEAD".into()),
        columns: true,
    }));
    assert!(matches!(
        next(&got),
        BlameReport::Failed { generation: 5, .. }
    ));
}

/// `old.txt` made, renamed to `new.txt`, then changed: three revisions, newest last; a copy
/// of [`RENAMED`].
fn renamed(name: &str) -> (Repo, Vec<String>) {
    let repo = RENAMED.copy(name);
    let ids = ["HEAD", "HEAD~1", "HEAD~2"]
        .map(|revision| String::from_utf8(repo.git(&["rev-parse", revision])).unwrap())
        .map(|id| id.trim().to_owned());
    (repo, ids.to_vec())
}

/// What [`renamed`] copies.
#[cfg(test)]
static RENAMED: Template = Template::new("blame-renamed", |name| {
    let repo = Repo::new(name);
    repo.write("old.txt", b"one\ntwo\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "made", "--date=2020-01-01T00:00:00Z"]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.git(&[
        "commit",
        "-q",
        "-m",
        "renamed",
        "--date=2021-01-01T00:00:00Z",
    ]);
    repo.write("new.txt", b"one\nTWO\n");
    repo.git(&["add", "-A"]);
    repo.git(&[
        "commit",
        "-q",
        "-m",
        "changed",
        "--date=2022-01-01T00:00:00Z",
    ]);
    repo
});

/// Asks for a step of `by` from `from`, read as `shown`, in `new.txt`'s history.
fn step(from: Option<&str>, shown: &str, by: isize, generation: u64) -> BlameRequest {
    BlameRequest::Read {
        generation,
        path: b"new.txt".to_vec(),
        input: Input::Step {
            from: from.map(str::to_owned),
            shown: shown.as_bytes().to_vec(),
            by,
        },
        columns: true,
    }
}

#[test]
fn steps_go_through_a_renamed_files_history_and_stop_at_its_ends() {
    let (repo, ids) = renamed("blame-steps");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let laid = |report: BlameReport| match report {
        BlameReport::Laid {
            commit, name, laid, ..
        } => (
            commit,
            String::from_utf8(name).unwrap(),
            laid.text.text().to_string(),
        ),
        BlameReport::Failed { why, .. } => panic!("failed: {why}"),
        BlameReport::Said { said, .. } => panic!("said: {said}"),
        BlameReport::File { .. } => panic!("a file"),
    };
    // From the buffer's text, `p` is the newest commit that changed the file.
    assert!(worker.ask(step(None, "new.txt", -1, 1)));
    let (commit, name, shown) = laid(next(&got));
    assert_eq!(
        (commit.as_deref(), name.as_str()),
        (Some(ids[0].as_str()), "new.txt")
    );
    assert!(shown.lines().nth(1).unwrap().ends_with("2) TWO"), "{shown}");
    // Two earlier is the first, under its old name.
    assert!(worker.ask(step(Some(&ids[0]), "new.txt", -2, 2)));
    let (commit, name, shown) = laid(next(&got));
    assert_eq!(
        (commit.as_deref(), name.as_str()),
        (Some(ids[2].as_str()), "old.txt")
    );
    assert!(shown.lines().nth(1).unwrap().ends_with("2) two"), "{shown}");
    // `n` from it is the rename.
    assert!(worker.ask(step(Some(&ids[2]), "old.txt", 1, 3)));
    let (commit, name, _) = laid(next(&got));
    assert_eq!(
        (commit.as_deref(), name.as_str()),
        (Some(ids[1].as_str()), "new.txt")
    );
    // Past either end, it says so, and nothing is read.
    for (from, by) in [
        (Some(ids[2].as_str()), -1),
        (Some(ids[0].as_str()), 1),
        (None, 1),
    ] {
        assert!(worker.ask(step(from, "new.txt", by, 4)));
        assert!(
            matches!(next(&got), BlameReport::Said { generation: 4, .. }),
            "{from:?} {by}"
        );
    }
    // The columns of what was read last are laid out again: the step that said no kept it.
    assert!(worker.ask(BlameRequest::Lay {
        generation: 5,
        columns: false
    }));
    let (commit, _, shown) = laid(next(&got));
    assert_eq!(commit.as_deref(), Some(ids[1].as_str()));
    assert_eq!(shown, "one\ntwo\n");
}

#[test]
fn a_step_from_a_revision_that_did_not_change_the_file_starts_from_the_one_before_it() {
    let (repo, ids) = renamed("blame-step-between");
    // A commit after the last change, that changes another file.
    repo.write("other.txt", b"x\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "other"]);
    let head = String::from_utf8(repo.git(&["rev-parse", "HEAD"])).unwrap();
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    assert!(worker.ask(step(Some(head.trim()), "new.txt", -1, 1)));
    match next(&got) {
        BlameReport::Laid { commit, .. } => assert_eq!(commit.as_deref(), Some(ids[1].as_str())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_at_a_revision_is_read_at_its_line_and_a_binary_one_is_not() {
    let (repo, ids) = renamed("blame-show");
    repo.write("bin.dat", b"a\0b\n");
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-q", "-m", "binary"]);
    let head = String::from_utf8(repo.git(&["rev-parse", "HEAD"])).unwrap();
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let show = |id: &str, name: &str, generation| BlameRequest::Show {
        generation,
        id: id.to_owned(),
        name: name.as_bytes().to_vec(),
        line: 2,
    };
    assert!(worker.ask(show(&ids[2], "old.txt", 1)));
    match next(&got) {
        BlameReport::File {
            generation,
            id,
            name,
            line,
            text,
        } => {
            assert_eq!(
                (generation, id, name, line),
                (1, ids[2].clone(), b"old.txt".to_vec(), 2)
            );
            assert!(text.is_changed());
        }
        other => panic!("{other:?}"),
    }
    assert!(worker.ask(show(head.trim(), "bin.dat", 2)));
    assert!(matches!(
        next(&got),
        BlameReport::Said { generation: 2, .. }
    ));
    // A name the commit does not hold is git's failure.
    assert!(worker.ask(show(&ids[2], "new.txt", 3)));
    assert!(matches!(
        next(&got),
        BlameReport::Failed { generation: 3, .. }
    ));
}
