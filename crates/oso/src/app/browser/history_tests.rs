//! The browser's history: what is kept of a visit, its order and bounds, and the file.
//!
//! Must not depend on: the app, CEF or the person's state directory; the files are a
//! test's own.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;

use super::*;

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-browser-history-{}-{test}", std::process::id());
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

const DAY: u64 = 24 * 60 * 60 * 1000;

fn addresses(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.address.as_str()).collect()
}

#[test]
fn only_web_addresses_of_printable_ascii_are_kept_and_titles_are_cleaned() {
    for kept in ["https://example.com/", "HTTP://example.com/a?b=c#d"] {
        assert!(entry(kept, "", 1).is_some(), "{kept}");
    }
    let long = format!("https://example.com/{}", "a".repeat(MAX_ADDRESS));
    for left in [
        "data:text/html,<p>hi</p>",
        "about:blank",
        "file:///etc/passwd",
        "https://exa mple.com/",
        "https://例え.jp/",
        "http://",
        "https://user:token@example.com/",
        "https://a@example.com/",
        long.as_str(),
    ] {
        assert!(entry(left, "", 1).is_none(), "{left}");
    }
    let cut = entry("https://example.com/cb?x=1#access_token=abc", "", 1).unwrap();
    assert_eq!(cut.address, "https://example.com/cb?x=1");
    let cleaned = entry("https://x/", "a\u{202e}b\u{200b}c\nd", 1).unwrap();
    assert_eq!(cleaned.title, "abcd");
}

#[test]
fn a_visit_goes_first_once_and_keeps_its_title_until_it_has_one() {
    let mut history = History::default();
    history.visit("https://a/", "A");
    history.visit("https://b/", "B");
    history.visit("https://a/", "");
    assert_eq!(addresses(&history.entries), ["https://a/", "https://b/"]);
    assert_eq!(history.entries[0].title, "A");
    history.visit("https://a/", "A2");
    assert_eq!(history.entries[0].title, "A2");
    history.visit("about:blank", "");
    assert_eq!(history.entries.len(), 2);
    // A new title stays where the entry is, and makes none.
    history.retitle("https://b/", "B2");
    history.retitle("https://c/", "C");
    assert_eq!(addresses(&history.entries), ["https://a/", "https://b/"]);
    assert_eq!(history.entries[1].title, "B2");
    let candidates = history.candidates();
    assert_eq!(candidates.len(), 2);
    history.clear();
    assert!(history.candidates().is_empty());
}

#[test]
fn at_most_the_newest_ten_thousand_are_kept() {
    let mut entries = Vec::new();
    for at in 0..=MAX_ENTRIES {
        put_first(
            &mut entries,
            entry(&format!("https://h/{at}"), "", at as u64).unwrap(),
        );
    }
    assert_eq!(entries.len(), MAX_ENTRIES);
    assert_eq!(entries[0].address, format!("https://h/{MAX_ENTRIES}"));
    assert!(!entries.iter().any(|entry| entry.address == "https://h/0"));
}

#[test]
fn a_merge_keeps_each_address_at_its_latest_visit() {
    let older = vec![
        entry("https://a/", "old", 5).unwrap(),
        entry("https://b/", "theirs", 12).unwrap(),
        entry("https://c/", "", 3).unwrap(),
    ];
    let newer = vec![
        entry("https://a/", "new", 9).unwrap(),
        entry("https://b/", "mine", 10).unwrap(),
    ];
    let all = merged(newer, older);
    assert_eq!(addresses(&all), ["https://b/", "https://a/", "https://c/"]);
    assert_eq!(all[0].title, "theirs");
    assert_eq!(all[1].title, "new");
}

fn kept(entries: &[(&str, u64)], cleared: u64) -> Kept {
    Kept {
        entries: (entries.iter())
            .map(|(address, time)| entry(address, "", *time).unwrap())
            .collect(),
        cleared,
    }
}

#[test]
fn what_is_written_reads_back_in_a_private_file_without_the_old_and_the_bad() {
    let scratch = Scratch::new();
    let now = 200 * DAY;
    let mut mine = kept(
        &[
            ("https://ahead/", now + 2 * DAY),
            ("https://new/", now - DAY),
            ("https://edge/", now - 90 * DAY),
            ("https://old/", now - 91 * DAY),
        ],
        0,
    );
    write(&scratch.0, &mut mine, now).unwrap();
    let meta = fs::metadata(scratch.0.join(FILE)).unwrap();
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert!(!scratch.0.join(PART).exists());
    let text = fs::read_to_string(scratch.0.join(FILE)).unwrap();
    let text = format!("{text}not json\n{{\"address\":\"data:x\",\"title\":\"\",\"time\":1}}\n");
    let read = parse(text.as_bytes(), now);
    assert_eq!(addresses(&read.entries), ["https://new/", "https://edge/"]);
    assert_eq!(addresses(&mine.entries), ["https://new/", "https://edge/"]);
}

#[test]
fn a_write_keeps_another_instance_s_visits_but_none_before_a_clear() {
    let scratch = Scratch::new();
    let now = 200 * DAY;
    let mut theirs = kept(
        &[("https://theirs/", now - 3), ("https://shared/", now - 4)],
        0,
    );
    write(&scratch.0, &mut theirs, now).unwrap();
    // This instance cleared after their visits, then visited one address.
    let mut mine = kept(&[("https://mine/", now - 1)], now - 2);
    write(&scratch.0, &mut mine, now).unwrap();
    let found = read(&scratch.0, now).unwrap();
    assert_eq!(addresses(&found.entries), ["https://mine/"]);
    assert_eq!(found.cleared, now - 2);
    // The other instance writes its list again: the clear holds.
    let mut again = kept(&[("https://theirs/", now - 3), ("https://later/", now)], 0);
    write(&scratch.0, &mut again, now).unwrap();
    let found = read(&scratch.0, now).unwrap();
    assert_eq!(
        addresses(&found.entries),
        ["https://later/", "https://mine/"]
    );
    // A clear from the future counts as now.
    let text = format!("{{\"cleared\":{}}}\n", now + DAY);
    assert_eq!(parse(text.as_bytes(), now).cleared, now);
}

#[test]
fn a_file_that_may_not_be_read_is_never_replaced() {
    let scratch = Scratch::new();
    let file = scratch.0.join(FILE);
    fs::write(&file, "{}\n").unwrap();
    // A second name makes it one that is not read.
    fs::hard_link(&file, scratch.0.join("other")).unwrap();
    assert!(read(&scratch.0, now_ms()).is_err());
    let (found, read_back) = mpsc::channel();
    let (jobs, waiting) = mpsc::channel();
    let directory = scratch.0.clone();
    let thread = thread::spawn(move || run(&directory, &found, &waiting));
    assert_eq!(read_back.recv().unwrap(), (Vec::new(), false));
    let entry = entry("https://a/", "", now_ms()).unwrap();
    jobs.send(Job::Visit(entry)).unwrap();
    jobs.send(Job::Clear(now_ms())).unwrap();
    let (done, written) = mpsc::sync_channel(1);
    jobs.send(Job::Flush(done)).unwrap();
    written.recv().unwrap();
    drop(jobs);
    thread.join().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "{}\n");
}

#[test]
fn the_thread_writes_visits_and_forgets_them_when_cleared() {
    let scratch = Scratch::new();
    let mut history = History::start(Some(scratch.0.clone()));
    while history.read.is_some() {
        history.take_read();
    }
    history.visit("https://a/", "A");
    history.flush().unwrap().recv().unwrap();
    let text = fs::read_to_string(scratch.0.join(FILE)).unwrap();
    assert!(text.contains("\"address\":\"https://a/\""), "{text}");
    assert!(history.clear());
    history.flush().unwrap().recv().unwrap();
    let text = fs::read_to_string(scratch.0.join(FILE)).unwrap();
    assert!(
        text.starts_with("{\"cleared\":") && !text.contains("https://a/"),
        "{text}"
    );
}
