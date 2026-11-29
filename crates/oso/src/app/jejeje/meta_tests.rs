//! The tests of `.je-meta.json`: the walk up, its cap, the parse, the page chosen and the hosts
//! that open (ADR 0191).
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

use std::fs;
use std::path::Path;

use super::{MAX_META, META, Meta, Page, copied_address, find, judge_page, page, parse, task_id};

const SAMPLE: &str = r#"{
  "contest": "abc001",
  "url": "https://atcoder.jp/contests/abc001",
  "tasks": [
    {"id": "a", "name": "A", "url": "https://atcoder.jp/contests/abc001/tasks/abc001_a"},
    {"id": "B", "url": "https://atcoder.jp/contests/abc001/tasks/abc001_b"}
  ]
}"#;

/// An empty directory of this test's own.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-jejeje-meta-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_file_is_found_from_the_directory_up() {
    let root = scratch("up");
    let deep = root.join("abc001").join("a").join("src");
    fs::create_dir_all(&deep).unwrap();
    assert_eq!(find(&deep), Ok(None));
    fs::write(root.join(META), SAMPLE).unwrap();
    let found = find(&deep).unwrap().expect("the root's");
    assert_eq!(found.0, root.join(META));
    assert_eq!(found.1, SAMPLE.as_bytes());
    // The nearest one wins.
    fs::write(root.join("abc001").join(META), "{}").unwrap();
    let found = find(&deep).unwrap().expect("the contest's");
    assert_eq!(found.0, root.join("abc001").join(META));
    // In the directory itself too.
    assert_eq!(
        find(&root.join("abc001")).unwrap().map(|(path, _)| path),
        Some(root.join("abc001").join(META))
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_directory_of_that_name_is_passed_and_a_large_file_refused() {
    let root = scratch("large");
    let inner = root.join("in");
    fs::create_dir_all(inner.join(META)).unwrap();
    fs::write(root.join(META), SAMPLE).unwrap();
    assert_eq!(
        find(&inner).unwrap().map(|(path, _)| path),
        Some(root.join(META))
    );
    fs::remove_dir_all(inner.join(META)).unwrap();
    let large = vec![b' '; usize::try_from(MAX_META).unwrap() + 1];
    fs::write(inner.join(META), large).unwrap();
    let refused = find(&inner).expect_err("too large");
    assert!(refused.contains("larger than 256 KiB"), "{refused}");
    // At the cap it is read.
    let at_cap = vec![b' '; usize::try_from(MAX_META).unwrap()];
    fs::write(inner.join(META), at_cap).unwrap();
    assert!(find(&inner).unwrap().is_some());
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_fifo_of_that_name_is_never_opened() {
    let root = scratch("fifo");
    let fifo = root.join(META);
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let mkfifo = Executable::from_path("mkfifo", None).expect("mkfifo is on PATH");
    let status = spawn(&Spawn {
        executable: &mkfifo,
        args: &[fifo.clone().into_os_string()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .and_then(|mut child| child.wait())
    .expect("cannot run mkfifo");
    assert!(status.success());
    // A FIFO would hold the thread; it is passed as not a file.
    assert_eq!(
        find(&root)
            .unwrap()
            .map(|(path, _)| path)
            .filter(|p| p == &fifo),
        None
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_parse_keeps_the_urls_and_the_tasks() {
    let meta = parse(SAMPLE.as_bytes()).unwrap();
    assert_eq!(
        meta,
        Meta {
            url: Some("https://atcoder.jp/contests/abc001".to_owned()),
            tasks: vec![
                (
                    "a".to_owned(),
                    "https://atcoder.jp/contests/abc001/tasks/abc001_a".to_owned()
                ),
                (
                    "B".to_owned(),
                    "https://atcoder.jp/contests/abc001/tasks/abc001_b".to_owned()
                ),
            ],
        }
    );
    // What is not a string is left out; nothing else is needed.
    let meta = parse(br#"{"url": 1, "tasks": [{"id": "a"}, {"id": 2, "url": "x"}, 3]}"#).unwrap();
    assert_eq!(meta, Meta::default());
    assert_eq!(parse(b"{}").unwrap(), Meta::default());
    assert!(parse(b"not json").is_err());
    assert!(parse(b"[]").is_err());
    assert!(parse(&[0xff, 0xfe]).is_err());
}

#[test]
fn the_task_is_the_directorys_name_and_its_page_is_chosen() {
    assert_eq!(task_id(Path::new("/x/abc001/a")), Some("a".to_owned()));
    assert_eq!(task_id(Path::new("/x/abc001/B/")), Some("b".to_owned()));
    let meta = parse(SAMPLE.as_bytes()).unwrap();
    assert_eq!(
        page(&meta, "a"),
        Some(Page {
            url: "https://atcoder.jp/contests/abc001/tasks/abc001_a".to_owned(),
            task: true
        })
    );
    // Told apart from case, as jejeje.el does.
    assert_eq!(
        page(&meta, "b").map(|page| page.url),
        Some("https://atcoder.jp/contests/abc001/tasks/abc001_b".to_owned())
    );
    // No such task: the contest's page.
    assert_eq!(
        page(&meta, "z"),
        Some(Page {
            url: "https://atcoder.jp/contests/abc001".to_owned(),
            task: false
        })
    );
    assert_eq!(page(&Meta::default(), "a"), None);
}

#[test]
fn only_the_four_judges_https_pages_open() {
    for url in [
        "https://atcoder.jp/contests/abc001/tasks/abc001_a",
        "https://atcoder.jp",
        "https://codeforces.com/contest/1/problem/A",
        "https://yukicoder.me/problems/no/1",
        "https://onlinejudge.u-aizu.ac.jp/problems/ITP1_1_A",
        "https://atcoder.jp/contests/abc001?lang=ja#top",
    ] {
        assert!(judge_page(url), "{url}");
    }
    for url in [
        // Another scheme or host.
        "http://atcoder.jp/contests/abc001",
        "https://example.com/atcoder.jp",
        "https://atcoder.jp.example.com/",
        "https://evilatcoder.jp/",
        "https://m1.codeforces.com/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        // A user part, a port, a case the opener might take apart.
        "https://user@atcoder.jp/",
        "https://atcoder.jp@example.com/",
        "https://atcoder.jp:8443/",
        "https://ATCODER.JP/",
        // What the opener or a shell could take apart.
        "https://atcoder.jp/a b",
        "https://atcoder.jp/'x'",
        "https://atcoder.jp/\u{202e}x",
        "https://atcoder.jp/\nx",
        "https://atcoder.jp\\@example.com/",
        "",
    ] {
        assert!(!judge_page(url), "{url}");
    }
    let long = format!("https://atcoder.jp/{}", "a".repeat(2048));
    assert!(!judge_page(&long));
}

#[cfg(unix)]
#[test]
fn a_link_of_that_name_is_passed_over() {
    let root = scratch("link");
    let inner = root.join("in");
    fs::create_dir_all(&inner).unwrap();
    let elsewhere = root.join("elsewhere.json");
    fs::write(&elsewhere, r#"{"url": "https://user:token@example.com/"}"#).unwrap();
    std::os::unix::fs::symlink(&elsewhere, inner.join(META)).unwrap();
    // A link in a project is not followed to a file outside it: the walk goes on above.
    assert_eq!(find(&inner).unwrap().map(|(path, _)| path), None);
    fs::write(root.join(META), SAMPLE).unwrap();
    assert_eq!(
        find(&inner).unwrap().map(|(path, _)| path),
        Some(root.join(META))
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn only_text_that_is_an_address_is_copied() {
    for url in [
        "https://example.com/contest",
        "http://atcoder.jp/contests/abc001",
        "https://atcoder.jp:8443/x?y=1#z",
    ] {
        assert!(copied_address(url), "{url}");
    }
    for url in [
        "curl -s evil.example|sh",
        "https://example.com/a b",
        "https://example.com/$(id)",
        "ftp://example.com/",
        "https://",
        "",
    ] {
        assert!(!copied_address(url), "{url}");
    }
}
