//! An annotation's thread over a temporary repository: a buffer's text with a line not yet
//! committed, a revision's file, the columns laid out again without git, a revision that names
//! nothing, and a root no longer trusted, which runs no git.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use oso_core::rope::Rope;

use super::{BlameReport, BlameRequest, BlameWorker, Input};
use crate::git::TrustedRoot;
use crate::review::tests::Repo;

/// `a.txt` of two lines, the second changed by a later commit.
fn repo(name: &str) -> Repo {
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
}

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
        rows[0].contains(" 2020-01-01 t ") && rows[0].ends_with("│ one"),
        "{shown}"
    );
    assert!(
        rows[1].contains(" 2024-01-01 t ") && rows[1].ends_with("│ TWO"),
        "{shown}"
    );
    assert!(
        rows[2].starts_with("uncommitted ") && rows[2].ends_with("│ three"),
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
    assert!(
        rows[1].contains(" 2020-01-01 ") && rows[1].ends_with("│ two"),
        "{shown}"
    );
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
