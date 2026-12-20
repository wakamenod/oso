//! Tests of `C-x C-f`'s rows as drawn (ADR 0330): a file's age and size, its lock, where a link
//! leads, and which directory a row is in where several match.
//!
//! Must not depend on: the host or the file system; what a look found is written here.

use super::*;

/// The rows the prompt shows, as drawn in 80 cells.
fn drawn(editor: &Editor) -> Vec<String> {
    use crate::minibuffer::{PickedRows, cells_of};
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let rows = PickedRows::of(candidates, 18, 80).unwrap();
    (candidates.shown(18))
        .map(|(_, candidate)| {
            let mut text = String::new();
            for piece in rows.pieces(candidate, candidates.query()).unwrap() {
                text.push_str(&" ".repeat(piece.column - cells_of(&text)));
                text.push_str(piece.text);
            }
            text
        })
        .collect()
}

#[test]
fn a_row_says_a_file_s_age_and_size_or_where_a_link_leads_and_which_directory_it_is_in() {
    use NameKind::{Directory as D, File as F, Link as L};
    let file = |age: &str, size: &str| crate::editor::Looked {
        age: age.to_owned(),
        size: size.to_owned(),
        ..crate::editor::Looked::default()
    };
    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/h/", PathBuf::from("/"))
        .unwrap();
    let names = [("src", D), ("LICENSE", F), ("a.csv", F), ("old.md", L)];
    let tree: &[(&str, &[(&str, NameKind)])] = &[("/", &[("h", D)]), ("/h", &names)];
    serve(&mut editor, tree, false);
    // Before anyone looked, the names alone.
    assert_eq!(drawn(&editor), ["src/", "a.csv", "old.md", "LICENSE"]);
    let mut license = file("1 year ago", "1.0k");
    license.locked = true;
    let mut old = file("", "");
    old.leads = "../2025.md".to_owned();
    old.word = "missing".to_owned();
    let looks = vec![
        ("src".to_owned(), looked("", 96, true)),
        ("LICENSE".to_owned(), license),
        ("a.csv".to_owned(), file("40 min ago", "3.4M")),
        ("old.md".to_owned(), old),
    ];
    editor.file_looked(Path::new("/h"), looks);
    assert_eq!(
        drawn(&editor),
        [
            "src/",
            "a.csv      40 min ago  3.4M",
            "old.md     → ../2025.md · missing",
            "LICENSE %  1 year ago  1.0k",
        ]
    );

    let mut editor = Editor::default();
    editor
        .open_file_prompt("Find file:", "file", "/h/", PathBuf::from("/"))
        .unwrap();
    typing(&mut editor, "D/");
    let tree: &[(&str, &[(&str, NameKind)])] = &[
        ("/", &[("h", D)]),
        ("/h", &[("Desktop", D), ("Documents", D)]),
        ("/h/Desktop", &[("a.txt", F)]),
        ("/h/Documents", &[("a.txt", F), ("sub", D)]),
    ];
    serve(&mut editor, tree, false);
    assert_eq!(drawn(&editor)[0], "sub/   Documents/");
    let look = || vec![("a.txt".to_owned(), file("now", "12"))];
    editor.file_looked(Path::new("/h/Desktop"), look());
    editor.file_looked(Path::new("/h/Documents"), look());
    let rows = drawn(&editor);
    assert!(
        rows.contains(&"a.txt  Desktop/    now     12".to_owned()),
        "{rows:?}"
    );
    assert!(
        rows.contains(&"a.txt  Documents/  now     12".to_owned()),
        "{rows:?}"
    );
}
