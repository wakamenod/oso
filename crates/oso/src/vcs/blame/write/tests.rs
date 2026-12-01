//! An annotation's text: the columns before each line, `uncommitted`, a name column only past
//! a rename, the columns hidden, wide authors cut to their cells, and each line in its age's
//! face, the line break too.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use oso_core::syntax::Highlight;

use super::{AUTHOR, Laid, UNCOMMITTED, lay};
use crate::vcs::blame::{Blame, Commit, Line};

fn commit(id: &str, author: &str, time: i64, uncommitted: bool) -> Commit {
    Commit {
        id: id.into(),
        author: author.as_bytes().to_vec(),
        time,
        uncommitted,
        previous: None,
    }
}

fn line(commit: usize, name: usize, text: &str) -> Line {
    Line {
        commit,
        name,
        text: text.as_bytes().to_vec(),
    }
}

/// A file of three lines: an old commit's, a new one's, and one no commit has.
fn blame() -> Blame {
    Blame {
        commits: vec![
            commit("aaaaaaaaaaaa", "Ann", 0, false),
            commit("bbbbbbbbbbbb", "Bob", 86_400, false),
            commit("000000000000", "Not Committed Yet", 0, true),
        ],
        names: vec![b"a.txt".to_vec(), b"old.txt".to_vec()],
        lines: vec![line(0, 0, "one"), line(1, 0, "two"), line(2, 0, "three")],
        cut: false,
    }
}

fn days(time: i64) -> String {
    format!("day-{:04}", time / 86_400)
}

fn laid(blame: &Blame, columns: bool) -> (String, Laid) {
    let laid = lay(blame, b"a.txt", columns, &mut days);
    (laid.text.text().to_string(), laid)
}

/// The face of the first byte of each line.
fn faces(text: &str, laid: &Laid) -> Vec<Option<Highlight>> {
    let mut at = 0;
    let mut out = Vec::new();
    for row in text.split_inclusive('\n') {
        out.push(
            laid.highlights
                .runs(at..at + 1)
                .next()
                .and_then(|(_, face)| face),
        );
        at += row.len();
    }
    out
}

#[test]
fn each_line_follows_its_columns_in_its_ages_face() {
    let (text, laid) = laid(&blame(), true);
    let rows: Vec<&str> = text.lines().collect();
    let pad = " ".repeat(AUTHOR - 3);
    assert_eq!(rows[0], format!("aaaaaaaa day-0000   Ann{pad} │ one"));
    assert_eq!(rows[1], format!("bbbbbbbb day-0001   Bob{pad} │ two"));
    assert!(rows[2].starts_with(UNCOMMITTED), "{text}");
    assert!(rows[2].ends_with(" │ three"), "{text}");
    // The columns line up.
    let bar = |row: &str| row.chars().position(|c| c == '│');
    assert_eq!(bar(rows[0]), bar(rows[2]));
    // The newest takes the first age, the oldest the last, and what no commit has its own.
    assert_eq!(
        faces(&text, &laid),
        [
            Some(Highlight::GitAge17),
            Some(Highlight::GitAge0),
            Some(Highlight::GitUncommitted)
        ]
    );
    // Every byte, the line breaks too, is in its line's face.
    let total: usize = laid
        .highlights
        .runs(0..text.len())
        .map(|(run, _)| run.len())
        .sum();
    assert_eq!(total, text.len());
    assert!(
        laid.highlights
            .runs(0..text.len())
            .all(|(_, face)| face.is_some())
    );
}

#[test]
fn hidden_columns_leave_the_files_lines() {
    let (text, laid) = laid(&blame(), false);
    assert_eq!(text, "one\ntwo\nthree\n");
    assert_eq!(faces(&text, &laid)[2], Some(Highlight::GitUncommitted));
}

#[test]
fn a_line_from_another_name_adds_a_name_column() {
    let mut blame = blame();
    blame.lines[0].name = 1;
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[0].contains(" old.txt │ one"), "{text}");
    assert!(rows[1].contains(" a.txt   │ two"), "{text}");
    let bar = |row: &str| row.chars().position(|c| c == '│');
    assert_eq!(bar(rows[0]), bar(rows[2]));
}

#[test]
fn a_wide_author_is_cut_to_the_columns_cells_and_a_line_break_escaped() {
    let mut blame = blame();
    blame.commits[0].author = "山田太郎山田太郎".as_bytes().to_vec();
    blame.commits[1].author = "山田\nX".as_bytes().to_vec();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    // Six wide characters fill the twelve cells.
    assert_eq!(rows[0], "aaaaaaaa day-0000   山田太郎山田 │ one");
    // A line break in a name is shown, not written: the file's lines stay three.
    assert_eq!(rows[1], "bbbbbbbb day-0001   山田\\nX      │ two");
    assert_eq!(rows.len(), 3);
}

#[test]
fn an_empty_file_has_no_lines() {
    let blame = Blame::default();
    let (text, _) = laid(&blame, true);
    assert_eq!(text, "");
}

#[test]
fn the_table_tells_each_line_its_commit_and_name() {
    let mut blame = blame();
    blame.lines[0].name = 1;
    let (_, laid) = laid(&blame, false);
    let at = |line| {
        laid.built
            .line(line)
            .map(|(commit, name)| (commit.id.clone(), name.to_vec()))
    };
    assert_eq!(at(0), Some(("aaaaaaaaaaaa".into(), b"old.txt".to_vec())));
    assert_eq!(at(1), Some(("bbbbbbbbbbbb".into(), b"a.txt".to_vec())));
    assert!(
        laid.built
            .line(2)
            .is_some_and(|(commit, _)| commit.uncommitted)
    );
    assert_eq!(at(3), None);
}
