//! Tests of finding and reading the snippets' files (ADR 0383): what a look sees again, what is left out
//! and said once, a mistake that keeps what was there, and who may change them.
//!
//! Must not depend on: the app; these look at a scratch folder.

use std::time::{Duration, SystemTime};

use super::*;

/// A scratch configuration folder that only this user may change, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-snippets-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let scratch = Self(folder);
        scratch.folder("");
        scratch
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.0.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join("snippets").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn watch(&self) -> SnippetsWatch {
        SnippetsWatch::beside(&self.0.join("config.toml")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn words(report: &SnippetsReport, mode: Mode) -> Vec<(&str, &str)> {
    (report.snippets.of(mode))
        .map(|own| (&*own.word, &*own.text))
        .collect()
}

#[test]
fn a_folder_s_files_are_its_language_s_and_the_others_every_one_s() {
    let scratch = Scratch::new("languages");
    let mut watch = scratch.watch();
    assert!(watch.look(true).is_none(), "nothing is there");
    scratch.write("rust/tfn", "fn\n");
    scratch.write("rust/mod", "mod\n");
    scratch.write("todo", "TODO");
    let report = watch.look(false).unwrap();
    assert_eq!(report.notes, Vec::<String>::new());
    let rust = [("mod", "mod"), ("tfn", "fn"), ("todo", "TODO")];
    assert_eq!(words(&report, Mode::Rust), rust);
    assert_eq!(words(&report, Mode::Go), [("todo", "TODO")]);
    assert!(watch.look(true).is_none(), "nothing new");
}

#[test]
fn added_removed_and_replaced_files_are_seen_at_once_and_one_written_in_place_when_asked() {
    let scratch = Scratch::new("changes");
    scratch.write("rust/a", "one");
    let mut watch = scratch.watch();
    assert!(watch.look(false).is_some());
    let given = |watch: &mut SnippetsWatch, asked: bool| {
        let report = watch.look(asked)?;
        let words = words(&report, Mode::Rust);
        Some(format!("{words:?}"))
    };
    scratch.write("rust/b", "two");
    let both = given(&mut watch, false).unwrap();
    assert_eq!(both, r#"[("a", "one"), ("b", "two")]"#);
    fs::remove_file(scratch.0.join("snippets/rust/a")).unwrap();
    assert_eq!(given(&mut watch, false).unwrap(), r#"[("b", "two")]"#);
    // As an editor saves: written aside, and put in its place.
    let aside = scratch.0.join("snippets/rust/.b.new");
    fs::write(&aside, "three").unwrap();
    fs::rename(&aside, scratch.0.join("snippets/rust/b")).unwrap();
    assert_eq!(given(&mut watch, false).unwrap(), r#"[("b", "three")]"#);
    scratch.write("rust/b", "in its place");
    assert_eq!(
        given(&mut watch, true).unwrap(),
        r#"[("b", "in its place")]"#
    );
    // By itself within ten looks.
    scratch.write("rust/b", "once more");
    let by_itself = (0..EACH).find_map(|_| given(&mut watch, false));
    assert_eq!(by_itself.unwrap(), r#"[("b", "once more")]"#);
}

/// Writes `text` in the file `rust/a`, as if at `time`.
fn write_at(scratch: &Scratch, text: &str, time: SystemTime) {
    scratch.write("rust/a", text);
    let file = scratch.0.join("snippets/rust/a");
    let file = fs::OpenOptions::new().write(true).open(file).unwrap();
    file.set_modified(time).unwrap();
}

/// The clock that gives the times moves in steps, so the second change may leave the same stamp.
#[test]
fn a_second_change_within_one_step_of_the_clock_is_seen() {
    let scratch = Scratch::new("step");
    let mut watch = scratch.watch();
    let now = SystemTime::now();
    write_at(&scratch, "one", now);
    assert_eq!(
        words(&watch.look(true).unwrap(), Mode::Rust),
        [("a", "one")]
    );
    write_at(&scratch, "two", now);
    assert_eq!(
        words(&watch.look(true).unwrap(), Mode::Rust),
        [("a", "two")]
    );
    // One changed long before the look is told by its stamp alone, and not read each time.
    let before = now - Duration::from_secs(60);
    write_at(&scratch, "old", before);
    assert!(watch.look(true).is_some());
    write_at(&scratch, "new", before);
    assert!(watch.look(true).is_none());
}

#[cfg(unix)]
#[test]
fn a_file_in_another_s_place_within_one_step_of_the_clock_is_seen_at_the_next_look() {
    let scratch = Scratch::new("step-folder");
    scratch.write("rust/a", "one");
    let folder = scratch.0.join("snippets/rust");
    let at = |time| fs::File::open(&folder).unwrap().set_modified(time).unwrap();
    let now = SystemTime::now();
    at(now);
    let mut watch = scratch.watch();
    assert!(watch.look(false).is_some());
    // As many files as before, as some systems give a folder a size by their number.
    fs::remove_file(folder.join("a")).unwrap();
    scratch.write("rust/b", "two");
    at(now);
    let there = watch.look(false).unwrap();
    assert_eq!(words(&there, Mode::Rust), [("b", "two")]);
}

#[test]
fn a_mistake_is_said_once_and_keeps_what_was_there() {
    let scratch = Scratch::new("mistake");
    scratch.write("rust/a", "one");
    scratch.write("rust/b", "two");
    let mut watch = scratch.watch();
    watch.look(false).unwrap();
    scratch.write("rust/a", "modes = 3\n---\nx");
    let report = watch.look(true).unwrap();
    let note = "snippets/rust/a:1: `modes` takes a list, as [\"rust\"]; what it gave before stays";
    assert_eq!(report.notes, [note]);
    assert_eq!(words(&report, Mode::Rust), [("a", "one"), ("b", "two")]);
    assert!(watch.look(true).is_none(), "once");
    scratch.write("rust/a", "mended");
    let report = watch.look(true).unwrap();
    assert_eq!(report.notes, Vec::<String>::new());
    assert_eq!(words(&report, Mode::Rust)[0], ("a", "mended"));
}

#[test]
fn what_is_no_snippet_is_left_out_and_said_unless_it_is_surely_none() {
    let scratch = Scratch::new("names");
    for name in [".DS_Store", "#a#", "a~", ".a.swp"] {
        scratch.write(&format!("rust/{name}"), "x");
        scratch.write(name, "x");
    }
    let mut watch = scratch.watch();
    assert!(watch.look(false).is_none(), "nothing is said of these");
    scratch.write("rust/a.rs", "x");
    scratch.write("rsut/a", "x");
    let report = watch.look(true).unwrap();
    let left_out = "left out, as a snippet's file name takes letters, digits, _ and - only";
    assert_eq!(
        report.notes,
        [
            "snippets/rsut: left out, as it names no language".to_owned(),
            format!("snippets/rust/a.rs: {left_out}"),
        ]
    );
    assert!(watch.look(true).is_none(), "once");
}

#[test]
fn too_large_a_file_and_too_many_are_left_out() {
    let scratch = Scratch::new("bounds");
    scratch.write("rust/a", &"x".repeat(16 << 10));
    scratch.write("rust/b", &"x".repeat((16 << 10) + 1));
    let mut watch = scratch.watch();
    let report = watch.look(false).unwrap();
    assert_eq!(words(&report, Mode::Rust).len(), 1);
    assert_eq!(
        report.notes,
        ["snippets/rust/b not read: it is larger than 16 KiB"]
    );
    for n in 0..FILES_MAX {
        scratch.write(&format!("go/w{n}"), "x");
    }
    let report = watch.look(true).unwrap();
    assert_eq!(report.snippets.0.len(), FILES_MAX);
    assert!(
        report.notes[0].contains("only the first 2000"),
        "{:?}",
        report.notes
    );
}

/// A synced folder behind a link works; one that others may change does not, wherever the link is.
#[cfg(unix)]
#[test]
fn links_are_followed_and_what_others_may_change_is_not_read() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let scratch = Scratch::new("links");
    let synced = scratch.folder("synced/mine");
    fs::create_dir_all(synced.join("rust")).unwrap();
    fs::write(synced.join("rust/a"), "one").unwrap();
    symlink(&synced, scratch.0.join("snippets")).unwrap();
    let mut watch = scratch.watch();
    let report = watch.look(false).unwrap();
    assert_eq!(words(&report, Mode::Rust), [("a", "one")]);
    let open = |path: &str, mode| {
        let path = scratch.0.join(path);
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    open("synced/mine/rust/a", 0o666);
    let report = watch.look(true).unwrap();
    assert_eq!(
        report.notes,
        ["snippets/rust/a not read: other users can change it"]
    );
    assert_eq!(words(&report, Mode::Rust), [], "nothing of it stays");
    open("synced/mine/rust/a", 0o600);
    open("synced", 0o777);
    let report = watch.look(true).unwrap();
    assert_eq!(
        report.notes,
        ["snippets not read: other users can change it, or the way to it"]
    );
    open("synced", 0o700);
}
