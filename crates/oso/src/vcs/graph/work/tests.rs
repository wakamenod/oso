//! A graph's thread over a temporary repository: a read gives every commit's row, a page asked
//! past the end of history is answered at once with nothing new, and a root no longer trusted
//! runs no git; a file's log follows its renames in one lane and takes its name as itself; a
//! filtered read shows what matches, in one lane, under its badges (step 4c).
//!
//! Must not depend on: `app`, `dispatch` or winit.

use std::sync::mpsc;
use std::time::Duration;

use oso_core::editor::GraphFilters;

use super::{GraphReport, GraphRequest, GraphWorker};
use crate::git::TrustedRoot;
use crate::review::tests::{Repo, Template};

/// A copy of [`TWO_COMMITS`].
fn repo(name: &str) -> Repo {
    TWO_COMMITS.copy(name)
}

/// `a.txt` committed as `one`, then as `two`.
// `cfg(test)` again, as this file is a test module only through `work.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static TWO_COMMITS: Template = Template::new("graph-two-commits", |name| {
    let repo = Repo::new(name);
    repo.write("a.txt", b"one\n");
    repo.commit("first");
    repo.write("a.txt", b"two\n");
    repo.commit("second");
    repo
});

fn worker(root: TrustedRoot, repo: &Repo) -> (GraphWorker, mpsc::Receiver<GraphReport>) {
    let (sent, got) = mpsc::channel();
    let worker = GraphWorker::start(root, Some(repo.dir.join("state")), move |report| {
        sent.send(report).is_ok()
    })
    .unwrap();
    (worker, got)
}

fn read(generation: u64) -> GraphRequest {
    GraphRequest::Read {
        generation,
        refs: vec!["HEAD".into()],
        follow: None,
        filters: Box::default(),
        title: "Commits of HEAD".into(),
    }
}

fn next(got: &mpsc::Receiver<GraphReport>) -> GraphReport {
    got.recv_timeout(Duration::from_secs(30)).expect("a report")
}

#[test]
fn a_read_gives_each_commit_and_a_page_past_the_end_nothing_new() {
    let repo = repo("graph-read");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    assert!(worker.ask(read(1)));
    let GraphReport::Laid { generation, laid } = next(&got) else {
        panic!("not laid");
    };
    assert_eq!(generation, 1);
    let shown = laid.text.text().to_string();
    let rows: Vec<&str> = shown.lines().collect();
    assert_eq!(rows[0], "Commits of HEAD");
    assert!(
        rows[1].starts_with("● ") && rows[1].contains(" HEAD main second "),
        "{shown}"
    );
    assert!(
        rows[2].starts_with("● ") && rows[2].contains(" first "),
        "{shown}"
    );
    assert!(!laid.built.more);
    // Nothing is left to read: the page is answered at once, with nothing new.
    assert!(worker.ask(GraphRequest::More { generation: 1 }));
    assert!(matches!(
        next(&got),
        GraphReport::Unchanged { generation: 1 }
    ));
}

#[test]
fn a_root_no_longer_trusted_runs_no_git() {
    let repo = repo("graph-revoked");
    let root = TrustedRoot::for_tests(repo.root.clone());
    let (worker, got) = worker(root.clone(), &repo);
    root.revoke();
    assert!(worker.ask(read(2)));
    assert!(matches!(
        next(&got),
        GraphReport::Failed { generation: 2, .. }
    ));
}

/// The subjects of a laid graph's rows, after its heading, each checked to be in one lane.
fn one_lane_subjects(report: GraphReport, generation: u64) -> (String, Vec<String>) {
    let GraphReport::Laid {
        generation: laid_for,
        laid,
    } = report
    else {
        panic!("not laid");
    };
    assert_eq!(laid_for, generation);
    let shown = laid.text.text().to_string();
    let mut rows = shown.lines();
    let heading = rows.next().unwrap_or_default().to_owned();
    let subjects = rows
        .map(|row| {
            // `● ID [LABELS] SUBJECT AUTHOR DATE`: no other lane is drawn.
            let rest = row.strip_prefix("● ").unwrap_or_else(|| panic!("{shown}"));
            let mut words = rest.split(' ').skip(1);
            let subject = words.find(|word| !matches!(*word, "HEAD" | "main" | "master"));
            subject.unwrap_or_default().to_owned()
        })
        .collect();
    (heading, subjects)
}

fn file_log(generation: u64, from: &str, name: &str) -> GraphRequest {
    GraphRequest::Read {
        generation,
        refs: vec![from.to_owned()],
        follow: Some(name.as_bytes().to_vec()),
        filters: Box::default(),
        title: format!("Commits of {name}"),
    }
}

#[test]
fn a_files_log_follows_its_renames_in_one_lane() {
    let repo = Repo::new("graph-file-log");
    repo.write("old.txt", b"one\n");
    repo.commit("made");
    repo.write("other.txt", b"x\n");
    repo.commit("unrelated");
    repo.write("old.txt", b"one\ntwo\n");
    repo.commit("grown");
    repo.git(&["mv", "old.txt", "new.txt"]);
    repo.commit("renamed");
    repo.write("new.txt", b"one\nTWO\n");
    repo.commit("changed");
    let id = |revision: &str| {
        let id = String::from_utf8(repo.git(&["rev-parse", revision])).unwrap();
        id.trim().to_owned()
    };
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    // From the newest, under its name there: back through the rename, not the other file's.
    assert!(worker.ask(file_log(1, &id("HEAD"), "new.txt")));
    let (heading, subjects) = one_lane_subjects(next(&got), 1);
    assert_eq!(heading, "Commits of new.txt");
    assert_eq!(subjects, ["changed", "renamed", "grown", "made"]);
    // From a commit before the rename, under the name the file had there.
    assert!(worker.ask(file_log(2, &id("HEAD~2"), "old.txt")));
    let (_, subjects) = one_lane_subjects(next(&got), 2);
    assert_eq!(subjects, ["grown", "made"]);
    // The whole repository again: every commit.
    assert!(worker.ask(read(3)));
    let GraphReport::Laid { laid, .. } = next(&got) else {
        panic!("not laid");
    };
    assert!(laid.text.text().to_string().contains(" unrelated "));
}

#[test]
fn a_files_log_takes_its_name_as_itself_not_a_pattern() {
    let repo = Repo::new("graph-file-log-literal");
    repo.write("a.txt", b"a\n");
    repo.commit("a");
    repo.write("[ab].txt", b"pattern\n");
    repo.commit("bracket");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    assert!(worker.ask(file_log(1, "HEAD", "[ab].txt")));
    let (_, subjects) = one_lane_subjects(next(&got), 1);
    assert_eq!(subjects, ["bracket"]);
}

fn filtered(generation: u64, filters: GraphFilters) -> GraphRequest {
    GraphRequest::Read {
        generation,
        refs: vec!["HEAD".into()],
        follow: None,
        filters: Box::new(filters),
        title: "Commits of HEAD".into(),
    }
}

#[test]
fn a_filtered_read_shows_only_what_matches_in_one_lane_under_its_badges() {
    let repo = Repo::new("graph-filtered");
    repo.write("a.txt", b"one\n");
    repo.commit("fix the first");
    repo.write("b.txt", b"needle\n");
    repo.commit("add a feature");
    repo.write("a.txt", b"two\n");
    repo.commit("Fix the second");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let message = GraphFilters {
        message: Some("^fix".into()),
        ..GraphFilters::default()
    };
    let cases = [
        (message.clone(), "  message ^fix", vec!["fix"]),
        (
            GraphFilters {
                ignore_case: true,
                ..message.clone()
            },
            "  message ^fix · ignore case",
            vec!["Fix", "fix"],
        ),
        (
            GraphFilters {
                invert: true,
                ignore_case: true,
                ..message
            },
            "  message not ^fix · ignore case",
            vec!["add"],
        ),
        (
            GraphFilters {
                pickaxe: Some("needle".into()),
                ..GraphFilters::default()
            },
            "  -S needle",
            vec!["add"],
        ),
        (
            GraphFilters {
                diff: Some("^tw".into()),
                ..GraphFilters::default()
            },
            "  -G ^tw",
            vec!["Fix"],
        ),
        (
            GraphFilters {
                since: Some("1 day ago".into()),
                no_merges: true,
                ..GraphFilters::default()
            },
            "  since 1 day ago · no merges",
            vec!["Fix", "add", "fix"],
        ),
    ];
    for (generation, (filters, badges, want)) in (1..).zip(cases) {
        assert!(worker.ask(filtered(generation, filters)));
        let (heading, subjects) = one_lane_subjects(next(&got), generation);
        assert_eq!(heading, format!("Commits of HEAD{badges}"));
        assert_eq!(subjects, want, "{badges}");
    }
}

#[test]
fn a_filtered_read_with_no_commit_says_so() {
    let repo = repo("graph-filtered-none");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let filters = GraphFilters {
        until: Some("2000-01-01".into()),
        ..GraphFilters::default()
    };
    assert!(worker.ask(filtered(1, filters)));
    let GraphReport::Laid { laid, .. } = next(&got) else {
        panic!("not laid");
    };
    let shown = laid.text.text().to_string();
    let rows: Vec<&str> = shown.lines().collect();
    assert_eq!(
        rows,
        [
            "Commits of HEAD  until 2000-01-01",
            super::super::write::NONE_MATCHES
        ]
    );
}

#[test]
fn a_value_refused_before_git_fails_the_read() {
    let repo = repo("graph-filtered-refused");
    let (worker, got) = worker(TrustedRoot::for_tests(repo.root.clone()), &repo);
    let filters = GraphFilters {
        message: Some("a\nb".into()),
        ..GraphFilters::default()
    };
    assert!(worker.ask(filtered(1, filters)));
    assert!(matches!(
        next(&got),
        GraphReport::Failed { generation: 1, .. }
    ));
}
