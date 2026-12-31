//! Tests of the breakpoints' file (ADR 0371).
//!
//! Must not depend on: the UI thread.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};

use super::*;

/// A fresh private directory for one test, removed when dropped.
pub(in crate::app::debug::kept) struct Scratch(pub PathBuf);

impl Scratch {
    pub(in crate::app::debug::kept) fn new() -> Self {
        let test = std::thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-kept-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }

    pub(in crate::app::debug::kept) fn put(&self, text: &str) {
        fs::write(self.0.join(FILE), text).unwrap();
        fs::set_permissions(self.0.join(FILE), fs::Permissions::from_mode(0o600)).unwrap();
    }

    pub(in crate::app::debug::kept) fn text(&self) -> String {
        fs::read_to_string(self.0.join(FILE)).unwrap()
    }

    pub(in crate::app::debug::kept) fn entries(&self) -> Vec<Entry> {
        match read(&self.0).unwrap() {
            Held::Entries(entries) => entries,
            Held::Later => panic!("a later form"),
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(path: &str, at: u64, rows: &[usize]) -> Entry {
    let mark = |row: usize| (!row.is_multiple_of(7)).then_some(u32::MAX - row as u32);
    Entry {
        path: path.into(),
        at,
        lines: (rows.iter())
            .map(|&row| KeptLine {
                row,
                mark: mark(row),
                condition: None,
            })
            .collect(),
    }
}

fn paths(entries: &[Entry]) -> Vec<&str> {
    (entries.iter())
        .map(|entry| entry.path.to_str().unwrap())
        .collect()
}

#[test]
fn what_is_written_reads_back_the_newest_first_in_a_private_file() {
    let scratch = Scratch::new();
    assert_eq!(scratch.entries(), []);
    let (a, b) = (entry("/w/a", 3, &[0, 1, 9]), entry("/w/b", 2, &[4]));
    assert!(write(&scratch.0, vec![b.clone(), a.clone()], 10).unwrap());
    assert_eq!(scratch.entries(), [a, b]);
    let text = scratch.text();
    assert_eq!(text.lines().next(), Some(r#"{"form":1}"#));
    assert!(text.contains(r#""lines":[[1,null],[2,4294967294],[10,4294967286]]"#));
    for name in [FILE, LOCK] {
        let meta = fs::metadata(scratch.0.join(name)).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);
    }
    assert!(!scratch.0.join(PART).exists());
}

#[test]
fn a_write_keeps_what_another_oso_wrote_and_the_newest_of_each_file() {
    let scratch = Scratch::new();
    let theirs = [
        entry("/w/a", 5, &[1]),
        entry("/w/b", 5, &[2]),
        entry("/w/c", 5, &[3]),
    ];
    write(&scratch.0, theirs.to_vec(), 10).unwrap();
    // Taken away here since, set before theirs here, and one of this oso's own.
    let ours = [
        entry("/w/a", 6, &[]),
        entry("/w/b", 4, &[8]),
        entry("/w/d", 7, &[4]),
    ];
    write(&scratch.0, ours.to_vec(), 10).unwrap();
    let now = scratch.entries();
    assert_eq!(paths(&now), ["/w/d", "/w/b", "/w/c", "/w/a"]);
    assert_eq!(now[1], theirs[1]);
    // One that still has the old ones does not bring them back.
    write(&scratch.0, vec![entry("/w/a", 5, &[1])], 10).unwrap();
    assert_eq!(scratch.entries()[3], entry("/w/a", 6, &[]));
}

#[test]
fn an_empty_entry_goes_after_its_time_and_first_past_the_bounds() {
    let all = |now| {
        to_keep(
            [entry("/w/a", 5, &[]), entry("/w/b", 5, &[1])].into_iter(),
            now,
        )
    };
    assert_eq!(paths(&all(5 + EMPTY_FOR - 1)), ["/w/b", "/w/a"]);
    assert_eq!(paths(&all(5 + EMPTY_FOR)), ["/w/b"]);

    let many = (0..MAX_FILES as u64).map(|n| entry(&format!("/w/{n}"), n, &[1]));
    let kept = to_keep(many.clone().chain([entry("/w/gone", 999, &[])]), 999);
    assert_eq!(kept.len(), MAX_FILES);
    assert!(!paths(&kept).contains(&"/w/gone"));
    let kept = to_keep(many.chain([entry("/w/new", 999, &[1])]), 999);
    assert_eq!(
        (kept.len(), &*kept[0].path),
        (MAX_FILES, Path::new("/w/new"))
    );
    assert!(
        !paths(&kept).contains(&"/w/0"),
        "the one changed longest ago"
    );
}

#[test]
fn at_most_so_many_breakpoints_and_bytes_are_written() {
    let rows: Vec<usize> = (0..MAX_LINES).collect();
    let full = (0..6).map(|n| entry(&format!("/w/{n}"), n, &rows));
    let kept = to_keep(full, 10);
    assert_eq!(paths(&kept), ["/w/5", "/w/4", "/w/3", "/w/2", "/w/1"]);

    let scratch = Scratch::new();
    let long = "x".repeat(4000);
    let many = (0..100).map(|n| entry(&format!("/w/{n:03}/{long}"), n, &[1]));
    write(&scratch.0, many.collect(), 200).unwrap();
    assert!(scratch.text().len() as u64 <= MAX_BYTES);
    let now = scratch.entries();
    assert!(now.len() > 60 && now[0].at == 99);
}

#[test]
fn a_later_form_is_neither_read_nor_written() {
    let scratch = Scratch::new();
    let text = "{\"form\":3,\"new\":1}\n{\"path\":\"/w/a\",\"at\":1,\"lines\":[[1,2,\"x > 3\"]]}\n";
    scratch.put(text);
    assert_eq!(read(&scratch.0).unwrap(), Held::Later);
    assert!(!write(&scratch.0, vec![entry("/w/b", 2, &[1])], 10).unwrap());
    assert_eq!(scratch.text(), text);
}

#[test]
fn what_is_damaged_or_may_not_be_kept_is_left_out() {
    let scratch = Scratch::new();
    scratch.put("not a form\n{\"path\":\"/w/a\",\"at\":1,\"lines\":[[1,2]]}\n");
    assert_eq!(scratch.entries(), []);
    let lines = [
        r#"{"path":"/w/good","at":1,"lines":[[9,2],[3,null],[9,2]]}"#,
        r#"{"path":"/w/zero","at":1,"lines":[[0,2]]}"#,
        r#"{"path":"/w/large","at":1,"lines":[[1,4294967296]]}"#,
        r#"{"path":"/w/more","at":1,"lines":[[1,2],[2,3,4]]}"#,
        r#"{"path":"/w/.env","at":1,"lines":[[1,2]]}"#,
        r#"{"path":"/w/a\u0007b","at":1,"lines":[[1,2]]}"#,
        r#"{"path":"w/relative","at":1,"lines":[[1,2]]}"#,
        r#"{"path":"/w/cut","at":1,"lines":[[1"#,
    ];
    scratch.put(&format!("{{\"form\":1}}\n{}\n", lines.join("\n")));
    let good = Entry {
        path: "/w/good".into(),
        at: 1,
        lines: vec![
            KeptLine {
                row: 2,
                mark: None,
                condition: None,
            },
            KeptLine {
                row: 8,
                mark: Some(2),
                condition: None,
            },
        ],
    };
    assert_eq!(scratch.entries(), [good]);
    // Nor written, given by whom it may be.
    write(&scratch.0, vec![entry("/w/.ssh/config", 2, &[1])], 10).unwrap();
    assert_eq!(paths(&scratch.entries()), ["/w/good"]);
    assert!(!scratch.text().contains(".env"));
}

#[test]
fn a_file_that_may_not_be_read_is_not_replaced() {
    let ours = || vec![entry("/w/a", 1, &[1])];
    // A link.
    let scratch = Scratch::new();
    let other = scratch.0.join("other");
    fs::write(&other, "{\"form\":1}\n").unwrap();
    symlink(&other, scratch.0.join(FILE)).unwrap();
    assert!(read(&scratch.0).is_err() && write(&scratch.0, ours(), 10).is_err());
    assert_eq!(fs::read_to_string(&other).unwrap(), "{\"form\":1}\n");
    // A second name.
    fs::remove_file(scratch.0.join(FILE)).unwrap();
    fs::hard_link(&other, scratch.0.join(FILE)).unwrap();
    assert!(write(&scratch.0, ours(), 10).is_err());
    // Too large.
    fs::remove_file(scratch.0.join(FILE)).unwrap();
    scratch.put(&"\n".repeat(MAX_BYTES as usize + 1));
    assert!(write(&scratch.0, ours(), 10).is_err());
    assert_eq!(scratch.text().len() as u64, MAX_BYTES + 1);
}

#[test]
fn a_write_waits_for_another_oso_and_not_for_long() {
    let scratch = Scratch::new();
    let private = PrivateDir::open(&scratch.0).unwrap();
    let held = record::lock_file(&private, LOCK, LOCK_WAIT).unwrap();
    let refused = write(&scratch.0, vec![entry("/w/a", 1, &[1])], 10);
    assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::WouldBlock);
    drop(held);
    assert!(write(&scratch.0, vec![entry("/w/a", 1, &[1])], 10).unwrap());
}

/// `/w/PATH` changed at `at`, with a breakpoint on each line that has a condition beside it, or is empty.
fn conditioned(path: &str, at: u64, conditions: &[&str]) -> Entry {
    let rows: Vec<usize> = (0..conditions.len()).collect();
    let mut entry = entry(path, at, &rows);
    for (line, condition) in entry.lines.iter_mut().zip(conditions) {
        line.condition = Condition::new(condition);
    }
    entry
}

#[test]
fn a_condition_is_kept_in_a_form_that_an_older_oso_leaves_alone_and_only_then() {
    let scratch = Scratch::new();
    let form = || scratch.text().lines().next().unwrap().to_owned();
    let some = conditioned("/w/a", 1, &["w == \"\u{8336}\"", ""]);
    write(&scratch.0, vec![some.clone(), entry("/w/b", 2, &[1])], 10).unwrap();
    assert_eq!(form(), r#"{"form":2}"#);
    assert_eq!(scratch.entries(), [entry("/w/b", 2, &[1]), some]);
    // With the last condition gone, an older oso can read it again.
    write(&scratch.0, vec![entry("/w/a", 3, &[0])], 10).unwrap();
    assert_eq!(form(), r#"{"form":1}"#);

    let bad = [
        r#"{"path":"/w/list","at":1,"lines":[[1,2,["x"]]]}"#,
        r#"{"path":"/w/none","at":1,"lines":[[1,2,null]]}"#,
        r#"{"path":"/w/blank","at":1,"lines":[[1,2],[2,2," "]]}"#,
        r#"{"path":"/w/break","at":1,"lines":[[1,2,"a\nb"]]}"#,
        r#"{"path":"/w/four","at":1,"lines":[[1,2,"a","b"]]}"#,
    ];
    scratch.put(&format!("{{\"form\":2}}\n{}\n", bad.join("\n")));
    assert_eq!(scratch.entries(), [], "none loses its condition alone");
}

#[test]
fn a_file_with_too_many_long_conditions_takes_no_other_s_room() {
    let scratch = Scratch::new();
    let long = "x".repeat(1024);
    let large = conditioned("/w/large", 9, &vec![&*long; 300]);
    let small = conditioned("/w/small", 1, &["i"]);
    write(&scratch.0, vec![large, small.clone()], 10).unwrap();
    assert_eq!(scratch.entries(), [small]);
}
