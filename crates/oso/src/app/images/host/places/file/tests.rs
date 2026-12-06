//! Tests of the PDFs' saved places' file (ADR 0231, step 5c-2): what is written reads back in a
//! private file, a write keeps another instance's places, the newest of each, a path the editor
//! would not keep is never copied back, lines with no whole entry are left out, a file that is
//! not plain is neither read nor replaced, and the writer waits for quiet but a flush writes at
//! once.
//!
//! Must not depend on: the views or the UI thread; each test writes in a scratch directory of
//! its own.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::super::super::super::pages::{Fit, Place};
use super::{
    Entry, FILE, Job, MAX_BYTES, MAX_PLACES, PART, keep_newest, keeps, parse, read, run, write,
};

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-pdf-places-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(path: &str, page: u32, at: u64) -> Entry {
    Entry {
        path: PathBuf::from(path),
        place: Place {
            page,
            fit: Fit::Page,
            turns: 0,
        },
        at,
    }
}

fn paths(entries: &[Entry]) -> Vec<&str> {
    entries
        .iter()
        .map(|entry| entry.path.to_str().unwrap())
        .collect()
}

#[test]
fn what_is_written_reads_back_newest_first_in_a_private_file() {
    let scratch = Scratch::new();
    let mut zoomed = entry("/w/a.pdf", 11, 3);
    zoomed.place = Place {
        page: 11,
        fit: Fit::Scale(1.5),
        turns: 3,
    };
    write(&scratch.0, &[entry("/w/b.pdf", 0, 2), zoomed.clone()]).unwrap();
    let read = read(&scratch.0);
    assert_eq!(paths(&read), ["/w/a.pdf", "/w/b.pdf"]);
    assert_eq!(read[0], zoomed, "page, scale and turn read back");
    let text = fs::read_to_string(scratch.0.join(FILE)).unwrap();
    assert!(
        text.contains("\"page\":12") && text.contains("\"rotation\":270"),
        "{text}"
    );
    let meta = fs::metadata(scratch.0.join(FILE)).unwrap();
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert!(!scratch.0.join(PART).exists());
}

#[test]
fn a_write_keeps_another_instances_places_the_newest_of_each() {
    let scratch = Scratch::new();
    write(
        &scratch.0,
        &[entry("/w/theirs.pdf", 4, 5), entry("/w/both.pdf", 1, 9)],
    )
    .unwrap();
    write(
        &scratch.0,
        &[entry("/w/ours.pdf", 2, 7), entry("/w/both.pdf", 3, 6)],
    )
    .unwrap();
    let read = read(&scratch.0);
    assert_eq!(
        paths(&read),
        ["/w/both.pdf", "/w/ours.pdf", "/w/theirs.pdf"]
    );
    assert_eq!(read[0].place.page, 1, "the newer place of a path stays");
}

#[test]
fn a_path_the_editor_would_not_keep_is_never_kept() {
    assert!(keeps(&PathBuf::from("/w/a.pdf")));
    assert!(!keeps(&PathBuf::from("w/a.pdf")), "relative");
    assert!(!keeps(&PathBuf::from("/w/.ssh/a.pdf")), "may hold secrets");
    assert!(!keeps(&PathBuf::from("/w/a\u{7}.pdf")));
    let scratch = Scratch::new();
    let theirs = concat!(
        "{\"path\":\"/w/.ssh/a.pdf\",\"page\":2,\"fit\":\"page\",\"rotation\":0,\"at\":9}\n",
        "{\"path\":\"/w/kept.pdf\",\"page\":2,\"fit\":\"page\",\"rotation\":0,\"at\":8}\n",
    );
    fs::write(scratch.0.join(FILE), theirs).unwrap();
    fs::set_permissions(scratch.0.join(FILE), fs::Permissions::from_mode(0o600)).unwrap();
    write(&scratch.0, &[entry("/w/a.pdf", 0, 1)]).unwrap();
    assert_eq!(paths(&read(&scratch.0)), ["/w/kept.pdf", "/w/a.pdf"]);
}

#[test]
fn lines_with_no_whole_entry_are_left_out() {
    let text = concat!(
        "{\"path\":\"/w/a.pdf\",\"page\":3,\"fit\":\"width\",\"rotation\":90,\"at\":1}\n",
        "not json\n",
        "{\"path\":\"/w/b.pdf\",\"page\":0,\"fit\":\"page\",\"rotation\":0,\"at\":2}\n",
        "{\"path\":\"/w/c.pdf\",\"page\":1,\"fit\":\"page\",\"rotation\":45,\"at\":2}\n",
        "{\"path\":\"/w/d.pdf\",\"page\":1,\"fit\":\"scale\",\"rotation\":0,\"at\":2}\n",
        "{\"path\":\"/w/e.pdf\",\"page\":1,\"fit\":\"scale\",\"scale\":-1,\"rotation\":0,\"at\":2}\n",
        "{\"path\":\"/w/f.pdf\",\"page\":1,\"fit\":\"most\",\"rotation\":0,\"at\":2}\n",
        "\n",
    );
    let parsed = parse(text.as_bytes());
    assert_eq!(
        paths(&parsed),
        ["/w/a.pdf"],
        "page 0, a bad turn, fit or scale"
    );
    assert_eq!(
        parsed[0].place,
        Place {
            page: 2,
            fit: Fit::Width,
            turns: 1
        }
    );
}

#[test]
fn a_file_that_is_not_plain_is_neither_read_nor_replaced() {
    let scratch = Scratch::new();
    let line = "{\"path\":\"/w/a.pdf\",\"page\":1,\"fit\":\"page\",\"rotation\":0,\"at\":1}\n";
    let elsewhere = scratch.0.join("elsewhere");
    fs::write(&elsewhere, line).unwrap();
    std::os::unix::fs::symlink(&elsewhere, scratch.0.join(FILE)).unwrap();
    assert!(read(&scratch.0).is_empty());
    assert!(write(&scratch.0, &[entry("/w/b.pdf", 0, 2)]).is_err());
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), line);
    fs::remove_file(scratch.0.join(FILE)).unwrap();
    fs::write(scratch.0.join(FILE), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
    assert!(read(&scratch.0).is_empty(), "too large");
}

#[test]
fn it_keeps_the_newest_four_hundred() {
    let mut places: HashMap<PathBuf, Entry> = (0..450)
        .map(|n| {
            let entry = entry(&format!("/w/{n}.pdf"), 0, n);
            (entry.path.clone(), entry)
        })
        .collect();
    keep_newest(&mut places);
    assert_eq!(places.len(), MAX_PLACES);
    assert!(places.contains_key(&PathBuf::from("/w/449.pdf")));
    assert!(!places.contains_key(&PathBuf::from("/w/49.pdf")));
}

#[test]
fn the_writer_waits_for_quiet_and_a_flush_writes_at_once() {
    let scratch = Scratch::new();
    let (jobs, waiting) = mpsc::channel();
    let directory = scratch.0.clone();
    let writer = thread::spawn(move || run(&directory, &waiting));
    for n in 0..20 {
        jobs.send(Job::Write(vec![entry(&format!("/w/{n}.pdf"), 0, n)]))
            .unwrap();
    }
    let (done, answer) = mpsc::sync_channel(1);
    jobs.send(Job::Flush(done)).unwrap();
    answer.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(paths(&read(&scratch.0)), ["/w/19.pdf"], "the newest only");
    drop(jobs);
    writer.join().unwrap();
}
