//! `browser/pages`: what an address keeps, a page's line, the caps, and the thread's reads and
//! writes.
//!
//! Must not depend on: the app, CEF or the person's state directory; the files are a test's
//! own.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use super::*;

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-browser-pages-{}-{test}", std::process::id());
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

fn saved(address: &str, used: u64) -> Saved {
    Saved {
        address: address.into(),
        title: "A title".into(),
        owners: vec!["plain".into()],
        used,
    }
}

#[test]
fn an_address_is_kept_as_the_history_keeps_it() {
    assert_eq!(
        saved_address("https://example.com/a?q=1#access_token=abc").as_deref(),
        Some("https://example.com/a?q=1"),
        "no fragment"
    );
    for left in [
        "data:text/html,<p>hi</p>",
        "about:blank",
        "file:///etc/passwd",
        "chrome-extension://abcdef/page.html",
        "https://user:pw@example.com/",
        "https://exa mple.com/",
    ] {
        assert_eq!(saved_address(left), None, "{left}");
    }
}

#[test]
fn a_query_with_a_credential_s_name_is_left_out_whole() {
    for (address, kept) in [
        (
            "http://127.0.0.1:8765/cb?code=abc&x=1",
            "http://127.0.0.1:8765/cb",
        ),
        ("https://a.example/p?x=1&State=s", "https://a.example/p"),
        ("https://a.example/p?TOKEN", "https://a.example/p"),
        (
            "https://s3.example/f?X-Amz-Signature=00&X-Amz-Date=1",
            "https://s3.example/f",
        ),
        (
            "https://g.example/f?x-goog-credential=c",
            "https://g.example/f",
        ),
        (
            "https://o.example/f?oauth_verifier=v",
            "https://o.example/f",
        ),
        ("https://a.example/p?x=1;sig=2", "https://a.example/p"),
        ("https://a.example/p?%63ode=1", "https://a.example/p"),
        ("https://a.example/p?%53ESSION=1", "https://a.example/p"),
    ] {
        assert_eq!(saved_address(address).as_deref(), Some(kept), "{address}");
    }
    // Names matched whole: `codex`, `keys` or a value named so keep the query.
    for address in [
        "https://a.example/p?codex=1&keys=2",
        "https://a.example/p?q=code",
        "https://a.example/p?%6=1",
        "https://a.example/p",
    ] {
        assert_eq!(
            saved_address(address).as_deref(),
            Some(address),
            "{address}"
        );
    }
}

#[test]
fn a_page_s_line_reads_back_and_bad_lines_are_left_out() {
    let mut one = saved("https://a.example/", 20);
    one.owners = vec!["plain".into(), "none".into()];
    let two = saved("https://b.example/x?y=1", 30);
    let (text, left_out) = capped(&[two.clone(), one.clone()]);
    assert_eq!(left_out, 0);
    let bytes = format!(
        "{text}not json\n{{\"address\":\"https://c.example/\",\"title\":\"no owners\",\"used\":1}}\n\
         {{\"address\":\"about:blank\",\"title\":\"\",\"owners\":[],\"used\":1}}\n\n"
    );
    assert_eq!(parse(bytes.as_bytes()), [two, one], "the newest first");
}

#[test]
fn a_line_read_is_cleaned_as_a_page_is() {
    let line = "{\"address\":\"https://a.example/cb?code=1#f\",\"title\":\"A\\u202etitle\\n\",\
                \"owners\":[\"plain\",7],\"used\":5}\n";
    let read = parse(line.as_bytes());
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].address, "https://a.example/cb");
    assert_eq!(read[0].title, "Atitle");
    assert_eq!(read[0].owners, ["plain"]);
}

#[test]
fn past_the_cap_the_pages_used_least_recently_are_left_out() {
    let pages: Vec<Saved> = (0..MAX_PAGES as u64 + 3)
        .rev()
        .map(|n| saved(&format!("https://example.com/{n}"), n))
        .collect();
    let (text, left_out) = capped(&pages);
    assert_eq!(left_out, 3);
    assert_eq!(text.lines().count(), MAX_PAGES);
    assert!(text.contains("example.com/502\""));
    assert!(!text.contains("example.com/2\""), "the oldest go");
    // Long addresses reach the bytes' cap before the count's.
    let long = "a".repeat(2000);
    let pages: Vec<Saved> = (0..MAX_PAGES as u64)
        .map(|n| Saved {
            title: "t".repeat(250),
            ..saved(&format!("https://example.com/{n}/{long}"), n)
        })
        .collect();
    let (text, left_out) = capped(&pages);
    assert!(left_out > 0, "{left_out}");
    assert!(text.len() as u64 <= MAX_BYTES);
    assert_eq!(text.lines().count() + left_out, MAX_PAGES);
}

/// Starts the thread on `directory`: what it read, its jobs and what it says.
fn started(directory: &std::path::Path) -> (Read, Sender<Job>, mpsc::Receiver<Said>) {
    let (found, read) = mpsc::channel();
    let (jobs, waiting) = mpsc::channel();
    let (tell, said) = mpsc::channel();
    let (icons_found, _) = mpsc::channel();
    let directory = directory.to_owned();
    thread::spawn(move || run(&directory, (&found, &icons_found), &waiting, &tell));
    (read.recv().unwrap(), jobs, said)
}

/// Asks the thread to flush and waits for it.
fn flush(jobs: &Sender<Job>) {
    let (done, answer) = mpsc::sync_channel(1);
    jobs.send(Job::Flush(done)).unwrap();
    answer.recv().unwrap();
}

#[test]
fn the_file_is_written_whole_private_and_read_back() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("browser");
    let (read, jobs, said) = started(&directory);
    assert_eq!(read, (Vec::new(), true), "no file yet");
    let pages = vec![
        saved("https://b.example/", 2),
        saved("https://a.example/", 1),
    ];
    jobs.send(Job::Pages(pages.clone())).unwrap();
    flush(&jobs);
    let path = directory.join(FILE);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!directory.join(PART).exists());
    assert!(said.try_recv().is_err(), "nothing to say");
    drop(jobs);
    let (read, _jobs, _said) = started(&directory);
    assert_eq!(read, (pages, true));
}

#[test]
fn the_last_writer_wins() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("browser");
    let (_, first, _) = started(&directory);
    let (_, second, _) = started(&directory);
    first
        .send(Job::Now(vec![saved("https://a.example/", 1)]))
        .unwrap();
    flush(&first);
    second
        .send(Job::Now(vec![saved("https://b.example/", 2)]))
        .unwrap();
    flush(&second);
    let (read, _, _) = started(&directory);
    assert_eq!(read.0, [saved("https://b.example/", 2)], "nothing merged");
}

#[test]
fn a_file_it_cannot_read_is_kept_until_a_change_which_says_so() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("browser");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    let path = directory.join(FILE);
    let big = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
    fs::write(&path, &big).unwrap();
    let (read, jobs, said) = started(&directory);
    assert_eq!(read, (Vec::new(), false));
    flush(&jobs);
    assert_eq!(fs::read_to_string(&path).unwrap(), big, "not replaced yet");
    jobs.send(Job::Pages(vec![saved("https://a.example/", 1)]))
        .unwrap();
    flush(&jobs);
    assert_eq!(said.try_recv(), Ok(Said::Replaced));
    assert_eq!(started(&directory).0.0.len(), 1);
}

#[test]
fn the_count_left_out_is_said_when_it_changes() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("browser");
    let (_, jobs, said) = started(&directory);
    let pages: Vec<Saved> = (0..MAX_PAGES as u64 + 2)
        .rev()
        .map(|n| saved(&format!("https://example.com/{n}"), n))
        .collect();
    jobs.send(Job::Pages(pages.clone())).unwrap();
    flush(&jobs);
    assert_eq!(said.try_recv(), Ok(Said::LeftOut(2)));
    jobs.send(Job::Pages(pages)).unwrap();
    flush(&jobs);
    assert!(said.try_recv().is_err(), "the same count is said once");
}

#[test]
fn the_icons_are_read_at_the_start_and_written_with_the_pages() {
    use super::super::super::favicons::hosts::{Handed, Icon};

    let scratch = Scratch::new();
    let dir = scratch.0.clone();
    let line = r#"{"host":"old.example","width":1,"height":1,"rgba":"AQID/w=="}"#;
    fs::write(dir.join("icons"), format!("{line}\n")).unwrap();
    let (found, read) = mpsc::channel();
    let (icons_found, icons_read) = mpsc::channel();
    let (jobs, waiting) = mpsc::channel();
    let (tell, _said) = mpsc::channel();
    let at = dir.clone();
    thread::spawn(move || run(&at, (&found, &icons_found), &waiting, &tell));
    let _: Read = read.recv().unwrap();
    let given: Vec<String> = (icons_read.recv().unwrap().into_iter())
        .map(|icon| icon.host)
        .collect();
    assert_eq!(given, ["old.example"]);
    let pixels: std::sync::Arc<[u8]> = vec![5u8, 5, 5, 255].into();
    let icon = Icon {
        width: 1,
        height: 1,
        pixels,
    };
    jobs.send(Job::Icons(Handed {
        needed: vec!["new.example".to_owned(), "old.example".to_owned()],
        icons: vec![("new.example".to_owned(), icon)],
    }))
    .unwrap();
    flush(&jobs);
    let written = fs::read_to_string(dir.join("icons")).unwrap();
    let hosts: Vec<String> = (written.lines())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|line| line["host"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(hosts, ["new.example", "old.example"]);
    let mode = fs::metadata(dir.join("icons"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}
