//! An annotation's text: the columns before each line in Emacs's shape, `uncommitted`, a name
//! column only past a rename, the columns hidden, wide authors cut to their cells, and each
//! line's own text in its age's face, its columns and line break in none.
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
        orig: 1,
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

/// The face of each line's first byte, and of the byte at `column` in it.
fn faces(text: &str, laid: &Laid, column: usize) -> Vec<(Option<Highlight>, Option<Highlight>)> {
    let mut at = 0;
    let mut out = Vec::new();
    let face = |at: usize| {
        laid.highlights
            .runs(at..at + 1)
            .next()
            .and_then(|(_, face)| face)
    };
    for row in text.split_inclusive('\n') {
        out.push((face(at), face(at + column)));
        at += row.len();
    }
    out
}

#[test]
fn each_line_follows_its_columns_in_emacss_shape_and_only_its_text_takes_its_age() {
    let (text, laid) = laid(&blame(), true);
    let rows: Vec<&str> = text.lines().collect();
    // The authors as wide as the widest, Ann's and Bob's three cells.
    assert_eq!(rows[0], "aaaaaaaa (Ann day-0000   1) one");
    assert_eq!(rows[1], "bbbbbbbb (Bob day-0001   2) two");
    assert_eq!(rows[2], format!("{:9}({UNCOMMITTED:14} 3) three", ""));
    // The columns line up.
    let end = |row: &str| row.find(") ");
    assert_eq!(end(rows[0]), end(rows[2]));
    // The columns are in the text's face, but for `uncommitted`; the newest commit's text takes
    // the first age, the oldest's the last, and what no commit has its own.
    let code = end(rows[0]).unwrap() + 2;
    assert_eq!(
        faces(&text, &laid, code),
        [
            (None, Some(Highlight::GitAge17)),
            (None, Some(Highlight::GitAge0)),
            (None, Some(Highlight::GitUncommitted)),
        ]
    );
    let label = rows[2].find(UNCOMMITTED).unwrap() + text.find(rows[2]).unwrap();
    let face = |at: usize| {
        laid.highlights
            .runs(at..at + 1)
            .next()
            .and_then(|(_, face)| face)
    };
    assert_eq!(face(label), Some(Highlight::GitUncommitted));
    assert_eq!(face(label + UNCOMMITTED.len()), None);
    // A line's break takes no face, so that a light theme fills only the text.
    assert_eq!(face(rows[0].len()), None);
}

#[test]
fn the_authors_are_as_wide_as_the_widest_up_to_twelve_cells() {
    let mut blame = blame();
    blame.commits[0].author = b"wakamenod".to_vec();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows[0], "aaaaaaaa (wakamenod day-0000   1) one");
    assert_eq!(rows[1], "bbbbbbbb (Bob       day-0001   2) two");
    // Past twelve cells an author is cut, and the others padded to twelve.
    blame.commits[0].author = b"Annabel Lee-Smith".to_vec();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows[0], "aaaaaaaa (Annabel Lee- day-0000   1) one");
    assert_eq!(
        rows[1],
        format!("bbbbbbbb (Bob{} day-0001   2) two", " ".repeat(AUTHOR - 3))
    );
    // Wide characters count their cells.
    blame.commits[0].author = "山田".as_bytes().to_vec();
    let (text, _) = laid(&blame, true);
    assert!(text.starts_with("aaaaaaaa (山田 day-0000"), "{text}");
    assert!(text.contains("bbbbbbbb (Bob  day-0001"), "{text}");
}

#[test]
fn the_lines_numbers_are_right_aligned_to_the_last_ones() {
    let mut blame = blame();
    blame.lines = (0..12).map(|n| line(0, 0, &format!("l{n}"))).collect();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[0].ends_with("day-0000    1) l0"), "{text}");
    assert!(rows[11].ends_with("day-0000   12) l11"), "{text}");
}

#[test]
fn an_empty_line_ends_at_its_columns_with_no_trailing_space() {
    let mut blame = blame();
    blame.lines[1].text.clear();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[1].ends_with(" 2)"), "{text}");
}

#[test]
fn hidden_columns_leave_the_files_lines() {
    let (text, laid) = laid(&blame(), false);
    assert_eq!(text, "one\ntwo\nthree\n");
    assert_eq!(faces(&text, &laid, 0)[2].0, Some(Highlight::GitUncommitted));
}

#[test]
fn a_line_from_another_name_adds_a_name_column() {
    let mut blame = blame();
    blame.lines[0].name = 1;
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[0].starts_with("aaaaaaaa old.txt (Ann "), "{text}");
    assert!(rows[1].starts_with("bbbbbbbb a.txt   (Bob "), "{text}");
    assert!(
        rows[2].starts_with(&format!("{:17}({UNCOMMITTED} ", "")),
        "{text}"
    );
    let end = |row: &str| row.find(") ");
    assert_eq!(end(rows[0]), end(rows[2]));
}

#[test]
fn a_wide_author_is_cut_to_the_columns_cells_and_a_line_break_escaped() {
    let mut blame = blame();
    blame.commits[0].author = "山田太郎山田太郎".as_bytes().to_vec();
    blame.commits[1].author = "山田\nX".as_bytes().to_vec();
    let (text, _) = laid(&blame, true);
    let rows: Vec<&str> = text.lines().collect();
    // Six wide characters fill the twelve cells.
    assert_eq!(rows[0], "aaaaaaaa (山田太郎山田 day-0000   1) one");
    // A line break in a name is shown, not written: the file's lines stay three.
    assert_eq!(rows[1], "bbbbbbbb (山田\\nX      day-0001   2) two");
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
            .map(|at| (at.commit.id.clone(), at.name.to_vec()))
    };
    assert_eq!(at(0), Some(("aaaaaaaaaaaa".into(), b"old.txt".to_vec())));
    assert_eq!(at(1), Some(("bbbbbbbbbbbb".into(), b"a.txt".to_vec())));
    assert!(laid.built.line(2).is_some_and(|at| at.commit.uncommitted));
    assert_eq!(at(3), None);
}

proptest::proptest! {
    /// Whatever its authors, names and lines, an annotation keeps the file's lines, ends every
    /// line's columns in the same cell, and colours none of them but `uncommitted`.
    #[test]
    fn any_annotation_keeps_its_lines_and_lines_its_columns_up(
        authors in proptest::collection::vec(proptest::collection::vec(proptest::num::u8::ANY, 0..40), 3),
        names in proptest::collection::vec(proptest::collection::vec(proptest::num::u8::ANY, 1..40), 2),
        lines in proptest::collection::vec((0..3usize, 0..2usize, "[^\r\n]{0,20}"), 0..15),
    ) {
        let mut blame = blame();
        for (commit, author) in blame.commits.iter_mut().zip(authors) {
            commit.author = author;
        }
        blame.names = names;
        blame.lines = (lines.iter())
            .map(|(commit, name, text)| line(*commit, *name, text))
            .collect();
        let (text, laid) = laid(&blame, true);
        let rows: Vec<&str> = text.lines().collect();
        proptest::prop_assert_eq!(rows.len(), lines.len());
        let mut at = 0;
        let mut ends = Vec::new();
        for (row, (commit, _, own)) in rows.iter().zip(&lines) {
            proptest::prop_assert!(row.ends_with(own.as_str()), "{row:?}");
            let columns = &row[..row.len() - own.len()];
            let end = if own.is_empty() { ")" } else { ") " };
            proptest::prop_assert!(columns.ends_with(end), "{row:?}");
            ends.push(super::cells(columns.as_bytes()));
            for (run, face) in laid.highlights.runs(at..at + columns.len()) {
                let label = *commit == 2 && row[run.start - at..run.end - at] == *UNCOMMITTED;
                proptest::prop_assert!(face.is_none() || label, "{row:?}");
            }
            if !own.is_empty() {
                let end = at + row.len();
                proptest::prop_assert!(
                    laid.highlights.runs(at + columns.len()..end).all(|(_, face)| face.is_some())
                );
            }
            at += row.len() + 1;
        }
        // Each line's columns end where the widest author's, name's and number's put them, an
        // empty line's a cell sooner, at `)`.
        let author = (blame.commits.iter())
            .filter(|commit| !commit.uncommitted)
            .map(|commit| super::cells(&super::escaped(&commit.author)))
            .max()
            .unwrap_or(0)
            .min(AUTHOR);
        let renamed = lines.iter().any(|(_, name, _)| blame.names[*name] != b"a.txt");
        let name = (lines.iter())
            .map(|(_, name, _)| super::cells(&super::escaped(&blame.names[*name])))
            .max()
            .unwrap_or(0)
            .min(super::NAME);
        let digits = lines.len().to_string().len();
        let wide = 8 + if renamed { 1 + name } else { 0 } + 2 + author + 1 + 10 + 1 + digits + 2;
        if !lines.is_empty() {
            proptest::prop_assert_eq!(ends[0] + usize::from(lines[0].2.is_empty()), wide);
        }
        let ends: Vec<usize> = (ends.iter().zip(&lines))
            .map(|(end, (_, _, own))| end + usize::from(own.is_empty()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        proptest::prop_assert!(ends.len() <= 1, "{text}");
    }
}
