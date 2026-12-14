//! The zoom kept per site: which hosts and percents are kept, the file's shape and version, the
//! merge with another instance's, the caps, and the file and its thread.
//!
//! Must not depend on: the app, CEF or the person's state directory; the files are a test's
//! own.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

use super::*;

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-browser-zoom-{}-{test}", std::process::id());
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

fn zoom(percent: u16, changed: u64) -> Zoom {
    Zoom { percent, changed }
}

fn hosts(entries: &[(&str, u16, u64)]) -> BTreeMap<String, Zoom> {
    (entries.iter())
        .map(|&(host, percent, changed)| (host.to_owned(), zoom(percent, changed)))
        .collect()
}

#[test]
fn only_a_plain_host_or_an_ipv6_literal_is_a_key() {
    for host in [
        "example.com",
        "127.0.0.1",
        "a-b_c.example",
        "[::1]",
        "[fe80::1]",
    ] {
        assert!(keeps_host(host), "{host}");
    }
    let long = "a".repeat(MAX_HOST + 1);
    for host in [
        "",
        "Example.com",
        "exa mple",
        "ex/ample",
        "例え.jp",
        "[::g]",
        &long,
    ] {
        assert!(!keeps_host(host), "{host}");
    }
}

#[test]
fn the_file_is_read_only_as_version_1_and_only_its_whole_entries_kept() {
    let read = parse(
        br#"{"version":1,"hosts":{
            "example.com":{"percent":125,"changed":5},
            "odd.example":{"percent":123,"changed":5},
            "reset.example":{"percent":100,"changed":5},
            "Upper.example":{"percent":125,"changed":5},
            "half.example":{"percent":125}
        }}"#,
    )
    .unwrap();
    assert_eq!(read, hosts(&[("example.com", 125, 5)]));
    assert!(parse(br#"{"version":2,"hosts":{}}"#).is_none());
    assert!(parse(b"not json").is_none());
}

#[test]
fn mine_wins_unless_theirs_is_newer_and_a_reset_takes_the_host_out() {
    let theirs = hosts(&[
        ("a.example", 125, 10),
        ("b.example", 150, 10),
        ("c.example", 90, 3),
    ]);
    let mine = hosts(&[
        ("a.example", 200, 5),
        ("b.example", 100, 20),
        ("c.example", 175, 4),
    ]);
    assert_eq!(
        merged(&mine, theirs),
        hosts(&[("a.example", 125, 10), ("c.example", 175, 4)])
    );
}

#[test]
fn at_most_the_newest_hosts_are_kept() {
    let mut many: BTreeMap<String, Zoom> = (0..MAX_HOSTS as u64 + 5)
        .map(|at| (format!("h{at}.example"), zoom(125, at)))
        .collect();
    keep_newest(&mut many);
    assert_eq!(many.len(), MAX_HOSTS);
    assert!(!many.contains_key("h0.example"));
    assert!(many.contains_key(&format!("h{}.example", MAX_HOSTS as u64 + 4)));
}

#[test]
fn the_thread_writes_on_a_flush_a_private_file_that_a_new_start_reads() {
    let scratch = Scratch::new();
    let (_, jobs) = start(scratch.0.clone());
    let jobs = jobs.unwrap();
    jobs.send(Job::Change("example.com".into(), zoom(125, 7)))
        .unwrap();
    // Not kept: a host that is not one, and a percent that is not a step.
    jobs.send(Job::Change("Bad Host".into(), zoom(125, 7)))
        .unwrap();
    jobs.send(Job::Change("odd.example".into(), zoom(123, 7)))
        .unwrap();
    let (done, answer) = mpsc::sync_channel(1);
    jobs.send(Job::Flush(done)).unwrap();
    answer.recv().unwrap();
    let file = scratch.0.join(FILE);
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
    assert!(!scratch.0.join(PART).exists());
    let (read, _) = start(scratch.0.clone());
    assert_eq!(
        read.unwrap().recv().unwrap(),
        hosts(&[("example.com", 125, 7)])
    );
}

#[test]
fn a_file_of_another_version_is_neither_read_nor_replaced() {
    let scratch = Scratch::new();
    let other = r#"{"version":2,"hosts":{"example.com":{"percent":125,"changed":1}}}"#;
    fs::write(scratch.0.join(FILE), other).unwrap();
    fs::set_permissions(scratch.0.join(FILE), fs::Permissions::from_mode(0o600)).unwrap();
    assert!(write(&scratch.0, &hosts(&[("a.example", 150, 2)])).is_err());
    assert_eq!(fs::read_to_string(scratch.0.join(FILE)).unwrap(), other);
    assert!(read(&scratch.0).is_empty());
}
