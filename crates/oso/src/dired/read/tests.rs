//! Tests of reading a listing on scratch directories.
//!
//! Must not depend on: `app` or winit.

use std::fs;
use std::path::PathBuf;

use super::super::{Answer, Options, Request, Sort};
use super::{header_of, list, reaches_out, shown_name};

struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("osodired-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(directory: PathBuf, sort: Sort) -> Request {
    Request {
        buffer: oso_core::editor::Editor::default().window().buffer(),
        generation: 7,
        directory,
        options: Options {
            sort,
            ..Options::default()
        },
        icons: true,
        home: None,
        partials: true,
        marked: std::sync::Arc::default(),
        flagged: std::sync::Arc::default(),
        remarks: Vec::new(),
    }
}

fn answers(request: &Request) -> Vec<Answer> {
    let mut answers = Vec::new();
    list(request, &|| false, &mut |answer| answers.push(answer));
    answers
}

#[test]
fn a_listing_reads_every_entry_with_dots_first_and_no_backups() {
    let scratch = Scratch::new("read");
    fs::write(scratch.0.join("b.txt"), b"12").unwrap();
    fs::write(scratch.0.join("a.txt~"), b"").unwrap();
    fs::create_dir(scratch.0.join("sub")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("sub", scratch.0.join("to-sub")).unwrap();
    let answers = answers(&request(scratch.0.clone(), Sort::default()));
    let last = answers.last().unwrap();
    assert_eq!(last.generation, 7);
    let built = last.built.as_ref().unwrap();
    assert!(built.done);
    let names: Vec<_> = built
        .rows
        .iter()
        .map(|row| row.name.to_str().unwrap())
        .collect();
    let expected: &[&str] = if cfg!(unix) {
        &[".", "..", "sub", "to-sub", "b.txt"]
    } else {
        &[".", "..", "sub", "b.txt"]
    };
    assert_eq!(names, expected);
    let text = built.text.text().to_string();
    assert!(!text.contains("a.txt~"));
    let face_at = |needle: &str| built.highlights.at(text.find(needle).unwrap());
    assert_eq!(
        face_at("sub\n"),
        Some(oso_core::syntax::Highlight::DiredDirectory),
        "{text}"
    );
    #[cfg(unix)]
    assert!(text.contains("to-sub -> sub"), "{text}");
    assert!(built.resolved.is_some());
}

#[test]
fn a_missing_directory_says_why() {
    let scratch = Scratch::new("missing");
    let answers = answers(&request(scratch.0.join("nowhere"), Sort::default()));
    assert_eq!(answers.len(), 1);
    let built = answers[0].built.as_ref().unwrap();
    assert!(built.rows.is_empty());
    let text = built.text.text().to_string();
    assert!(
        text.lines()
            .nth(1)
            .unwrap()
            .starts_with("  cannot be read: "),
        "{text}"
    );
}

#[test]
fn a_header_writes_home_as_a_tilde() {
    let home = PathBuf::from("/home/me");
    assert_eq!(
        header_of(&PathBuf::from("/home/me/src"), Some(&home)),
        "~/src/"
    );
    assert_eq!(header_of(&home, Some(&home)), "~/");
    assert_eq!(header_of(&PathBuf::from("/etc"), Some(&home)), "/etc/");
    assert_eq!(header_of(&PathBuf::from("/"), None), "/");
}

#[test]
fn a_database_name_shows_only_when_it_is_plain_ascii() {
    assert_eq!(shown_name(Some("root".to_owned()), 0), "root");
    assert_eq!(shown_name(Some("b\u{202e}d".to_owned()), 12), "12");
    assert_eq!(shown_name(Some("a b".to_owned()), 13), "13");
    assert_eq!(shown_name(None, 14), "14");
}

#[test]
fn a_link_that_may_reach_another_machine_is_not_followed() {
    let here = PathBuf::from("/Users/me/src");
    assert!(reaches_out(&here, &PathBuf::from("//host/share")));
    assert!(reaches_out(&here, &PathBuf::from("\\\\host\\share")));
    #[cfg(unix)]
    {
        assert!(reaches_out(&here, &PathBuf::from("/net/host/x")));
        assert!(reaches_out(&here, &PathBuf::from("../../../net/host")));
        assert!(!reaches_out(&here, &PathBuf::from("../lib")));
        assert!(!reaches_out(&here, &PathBuf::from("/usr/local")));
        assert!(!reaches_out(&here, &PathBuf::from("network")));
    }
    #[cfg(windows)]
    {
        let here = PathBuf::from(r"C:\Users\me\src");
        assert!(!reaches_out(&here, &PathBuf::from(r"..\lib")));
        assert!(!reaches_out(&here, &PathBuf::from(r"D:\work")));
        assert!(reaches_out(&here, &PathBuf::from(r"\\?\UNC\host\share")));
    }
}

#[test]
fn a_stale_listing_stops_and_sends_nothing() {
    let scratch = Scratch::new("stale");
    for index in 0..600 {
        fs::write(scratch.0.join(format!("f{index:04}")), b"").unwrap();
    }
    let mut sent = 0;
    list(
        &request(scratch.0.clone(), Sort::default()),
        &|| true,
        &mut |_| sent += 1,
    );
    assert_eq!(sent, 0);
}

#[test]
fn rows_are_found_by_what_they_are_ordered_by() {
    use super::super::{Row, position, position_of_name};
    let row = |name: &str, enters: bool| Row {
        name: name.into(),
        enters,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    };
    let rows = vec![
        row(".", true),
        row("..", true),
        row("alpha", true),
        row("zeta", true),
        row("A.md", false),
        row("b.md", false),
    ];
    for (index, shown) in rows.iter().enumerate() {
        assert_eq!(
            position(&rows, Sort::default(), shown),
            Some(index),
            "{shown:?}"
        );
    }
    // One whose kind changed is still found, by its name.
    assert_eq!(
        position(&rows, Sort::default(), &row("b.md", true)),
        Some(5)
    );
    assert_eq!(position(&rows, Sort::default(), &row("gone", false)), None);
    assert_eq!(position_of_name(&rows, "zeta".as_ref()), Some(3));
}

#[test]
fn an_inverted_listing_marks_every_other_row_and_says_which() {
    let scratch = Scratch::new("invert");
    for name in ["a", "b", "c"] {
        fs::write(scratch.0.join(name), b"").unwrap();
    }
    let mut asked = request(scratch.0.clone(), Sort::default());
    asked.marked = std::sync::Arc::new(["b".into()].into_iter().collect());
    asked.remarks = vec![super::Remark::Invert];
    let answers = answers(&asked);
    let built = answers.last().unwrap().built.as_ref().unwrap();
    assert_eq!(sorted(&built.remarked.as_ref().unwrap().marked), ["a", "c"]);
    assert_eq!(built.marked, 2);
}

/// The names of `set`, in order.
fn sorted(set: &std::collections::HashSet<std::ffi::OsString>) -> Vec<&str> {
    let mut names: Vec<_> = set.iter().map(|name| name.to_str().unwrap()).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_flagged_row_shows_d_and_t_leaves_it_as_dired_does() {
    let scratch = Scratch::new("flag");
    for name in ["a", "b", "c"] {
        fs::write(scratch.0.join(name), b"").unwrap();
    }
    let mut asked = request(scratch.0.clone(), Sort::default());
    asked.flagged = std::sync::Arc::new(["b".into()].into_iter().collect());
    let answered = answers(&asked);
    let built = answered.last().unwrap().built.as_ref().unwrap();
    let text = built.text.text().to_string();
    assert!(text.contains("\nD "), "{text}");
    assert_eq!((built.marked, built.flagged), (0, 1));
    asked.remarks = vec![super::Remark::Invert];
    let answered = answers(&asked);
    let built = answered.last().unwrap().built.as_ref().unwrap();
    let remarked = built.remarked.as_ref().unwrap();
    assert_eq!(sorted(&remarked.marked), ["a", "c"]);
    assert_eq!(sorted(&remarked.flagged), ["b"]);
    assert_eq!((built.marked, built.flagged), (2, 1));
}

#[test]
fn a_regexp_marks_the_names_it_matches_and_says_how_many_changed() {
    let scratch = Scratch::new("regexp");
    for name in ["a.md", "b.md", "c.txt", "README.md"] {
        fs::write(scratch.0.join(name), b"").unwrap();
    }
    let regexp = |pattern: &str, within: Option<&[&str]>, on| super::Remark::Regexp {
        regex: std::sync::Arc::new(oso_core::editor::compile_regex(pattern).unwrap()),
        within: within
            .map(|names| std::sync::Arc::new(names.iter().map(std::ffi::OsString::from).collect())),
        on,
    };
    let mut asked = request(scratch.0.clone(), Sort::default());
    asked.marked = std::sync::Arc::new(["a.md".into()].into_iter().collect());
    asked.flagged = std::sync::Arc::new(["b.md".into()].into_iter().collect());
    // Smart case: `\.md$` matches README.md too; a.md was marked already; b.md's flag goes.
    asked.remarks = vec![regexp(r"\.md$", None, true)];
    let answers_now = answers(&asked);
    let built = answers_now.last().unwrap().built.as_ref().unwrap();
    let remarked = built.remarked.as_ref().unwrap();
    assert_eq!(sorted(&remarked.marked), ["README.md", "a.md", "b.md"]);
    assert!(remarked.flagged.is_empty());
    assert_eq!(remarked.said.as_deref(), Some("2 matching files marked"));
    // An uppercase letter makes it case-sensitive; unmarking takes a flag too; in a region,
    // only its rows.
    asked.remarks = vec![regexp("^[A-Z]", None, false)];
    let answers_now = answers(&asked);
    let built = answers_now.last().unwrap().built.as_ref().unwrap();
    let remarked = built.remarked.as_ref().unwrap();
    assert_eq!(remarked.said.as_deref(), Some("0 matching files unmarked"));
    asked.remarks = vec![regexp("", Some(&["b.md", "c.txt"]), false)];
    let answers_now = answers(&asked);
    let built = answers_now.last().unwrap().built.as_ref().unwrap();
    let remarked = built.remarked.as_ref().unwrap();
    assert!(remarked.flagged.is_empty());
    assert_eq!(remarked.said.as_deref(), Some("1 matching file unmarked"));
    // `.` and `..` match an empty regexp but are never marked.
    asked.remarks = vec![regexp("", None, true)];
    let answers_now = answers(&asked);
    let built = answers_now.last().unwrap().built.as_ref().unwrap();
    let remarked = built.remarked.as_ref().unwrap();
    assert_eq!(remarked.marked.len(), 4);
    assert_eq!(built.marked, 4);
}
