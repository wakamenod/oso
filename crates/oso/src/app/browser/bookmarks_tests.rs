//! The bookmarks: what is kept of a page, their order, the merge with another instance's and
//! its deletions, the caps, the file and its thread, and the pages refused.
//!
//! Must not depend on: the app, CEF or the person's state directory; the files are a test's
//! own.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;

use oso_core::editor::Editor;

use super::super::history::MAX_ADDRESS;
use super::*;

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-browser-bookmarks-{}-{test}", std::process::id());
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

const DAY: u64 = 24 * 60 * 60;

fn added(address: &str, title: &str, time: u64) -> Line {
    Line {
        address: address.into(),
        title: title.into(),
        time,
        deleted: false,
    }
}

fn deleted(address: &str, time: u64) -> Line {
    Line {
        address: address.into(),
        title: String::new(),
        time,
        deleted: true,
    }
}

fn addresses(lines: &[Line]) -> Vec<(&str, bool)> {
    (lines.iter())
        .map(|line| (line.address.as_str(), line.deleted))
        .collect()
}

#[test]
fn only_web_addresses_of_printable_ascii_without_a_user_are_kept_without_a_fragment() {
    assert_eq!(
        saved_address("https://example.com/a?b=c#token=abc").as_deref(),
        Some("https://example.com/a?b=c")
    );
    assert!(saved_address("HTTP://127.0.0.1:8000/").is_some());
    let long = format!("https://example.com/{}", "a".repeat(MAX_ADDRESS));
    for left in [
        "data:text/html,<p>hi</p>",
        "about:blank",
        "file:///etc/passwd",
        "chrome-extension://abc/popup.html",
        "https://exa mple.com/",
        "https://例え.jp/",
        "http://",
        "https://user:token@example.com/",
        "https://a@example.com/",
        long.as_str(),
    ] {
        assert!(saved_address(left).is_none(), "{left}");
    }
}

#[test]
fn a_query_with_a_credential_s_name_is_left_out_as_browser_pages_leaves_it() {
    let mut bookmarks = Bookmarks::default();
    for (address, kept) in [
        (
            "https://example.com/callback?code=abc&state=xyz",
            "https://example.com/callback",
        ),
        (
            "https://bucket.example/file.zip?X-Amz-Signature=ff00&X-Amz-Expires=60",
            "https://bucket.example/file.zip",
        ),
        (
            "https://example.com/search?q=rust",
            "https://example.com/search?q=rust",
        ),
    ] {
        assert_eq!(bookmarks.add(address, "T"), Some(true));
        assert_eq!(bookmarks.bookmarks()[0].address, kept, "{address}");
    }
    // A line written before the rule loses its query when it is read.
    let line =
        serde_json::json!({"address": "https://example.com/?token=t", "title": "", "added": 1});
    assert_eq!(parse_line(&line).unwrap().address, "https://example.com/");
}

#[test]
fn a_bookmark_goes_first_once_and_keeps_its_title_until_the_page_has_one() {
    let mut bookmarks = Bookmarks::default();
    assert_eq!(bookmarks.add("https://a.example/", "A"), Some(true));
    assert_eq!(
        bookmarks.add("https://b.example/#x", "B\u{202e}"),
        Some(true)
    );
    assert_eq!(bookmarks.add("about:blank", "Blank"), None);
    let titles = |bookmarks: &Bookmarks| -> Vec<(String, String)> {
        (bookmarks.bookmarks().into_iter())
            .map(|bookmark| (bookmark.address, bookmark.title))
            .collect()
    };
    // Within the same second, the later goes first.
    assert_eq!(
        titles(&bookmarks),
        [
            ("https://b.example/".into(), "B".into()),
            ("https://a.example/".into(), "A".into()),
        ]
    );
    bookmarks.add("https://a.example/", "");
    assert_eq!(
        titles(&bookmarks)[0],
        ("https://a.example/".into(), "A".into()),
        "an address bookmarked again goes first, its title kept while the page has none"
    );
    bookmarks.add("https://a.example/", "A again");
    assert_eq!(titles(&bookmarks)[0].1, "A again");
    assert!(bookmarks.delete("https://a.example/"));
    assert_eq!(
        titles(&bookmarks),
        [("https://b.example/".into(), "B".into())]
    );
}

#[test]
fn a_merge_keeps_each_address_at_its_latest_change_and_mine_on_a_tie() {
    let now = 1_000 * DAY;
    let mine = vec![
        added("https://a/", "mine", now - 10),
        deleted("https://b/", now - 10),
        added("https://c/", "mine", now - 20),
    ];
    let theirs = vec![
        added("https://a/", "theirs", now - 10),
        added("https://b/", "theirs", now - 20),
        deleted("https://c/", now - 5),
        added("https://d/", "theirs", now - 1),
    ];
    let all = merged(mine, theirs, now);
    assert_eq!(
        addresses(&all),
        [
            ("https://d/", false),
            ("https://c/", true),
            ("https://a/", false),
            ("https://b/", true),
        ]
    );
    assert_eq!(all[2].title, "mine");
}

#[test]
fn a_deletion_is_kept_ninety_days_and_at_most_two_thousand_bookmarks() {
    let now = 1_000 * DAY;
    let old = merged(
        vec![
            deleted("https://old/", now - 91 * DAY),
            deleted("https://new/", now - 89 * DAY),
        ],
        Vec::new(),
        now,
    );
    assert_eq!(addresses(&old), [("https://new/", true)]);
    let many: Vec<Line> = (0..MAX_BOOKMARKS as u64 + 5)
        .map(|n| added(&format!("https://e/{n}"), "", now - n))
        .chain([deleted("https://gone/", now - 3_000)])
        .collect();
    let kept = merged(many, Vec::new(), now);
    let bookmarks = kept.iter().filter(|line| !line.deleted).count();
    assert_eq!(bookmarks, MAX_BOOKMARKS);
    assert_eq!(
        kept[MAX_BOOKMARKS - 1].address,
        format!("https://e/{}", MAX_BOOKMARKS - 1)
    );
    assert!(
        kept.iter().any(|line| line.deleted),
        "deletions are not counted"
    );
}

#[test]
fn what_is_written_reads_back_in_a_private_file_without_the_bad_lines() {
    let scratch = Scratch::new();
    let now = 1_000 * DAY;
    let mut mine = vec![
        added("https://a/", "A", now - 1),
        deleted("https://b/", now - 2),
    ];
    write(&scratch.0, &mut mine, now).unwrap();
    let meta = fs::metadata(scratch.0.join(FILE)).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert_eq!(meta.uid(), fs::metadata(&scratch.0).unwrap().uid());
    assert!(!scratch.0.join(PART).exists());
    let text = fs::read_to_string(scratch.0.join(FILE)).unwrap();
    assert_eq!(
        text,
        format!(
            "{{\"added\":{},\"address\":\"https://a/\",\"title\":\"A\"}}\n{{\"address\":\"https://b/\",\"deleted\":{}}}\n",
            now - 1,
            now - 2
        )
    );
    let bad = format!(
        "{text}not json\n{{\"address\":\"about:blank\",\"title\":\"\",\"added\":1}}\n{{\"address\":\"https://later/\",\"title\":\"L\",\"added\":{}}}\n",
        now + 5 * DAY
    );
    fs::write(scratch.0.join(FILE), bad).unwrap();
    let read = read(&scratch.0, now).unwrap();
    assert_eq!(
        addresses(&read),
        [
            ("https://later/", false),
            ("https://a/", false),
            ("https://b/", true)
        ]
    );
    assert_eq!(read[0].time, now, "a time past now is taken as now");
}

#[test]
fn a_write_keeps_another_instance_s_additions_and_not_what_either_deleted() {
    let scratch = Scratch::new();
    let now = 1_000 * DAY;
    let mut theirs = vec![
        added("https://theirs/", "T", now - 5),
        added("https://both/", "B", now - 30),
    ];
    write(&scratch.0, &mut theirs, now).unwrap();
    let mut mine = vec![deleted("https://both/", now - 10)];
    write(&scratch.0, &mut mine, now).unwrap();
    assert_eq!(
        addresses(&read(&scratch.0, now).unwrap()),
        [("https://theirs/", false), ("https://both/", true)]
    );
    // An instance that still holds the old bookmark does not bring it back.
    let mut stale = vec![added("https://both/", "B", now - 30)];
    write(&scratch.0, &mut stale, now).unwrap();
    assert_eq!(
        addresses(&stale),
        [("https://theirs/", false), ("https://both/", true)]
    );
}

#[test]
fn a_file_that_may_not_be_read_is_never_replaced() {
    let scratch = Scratch::new();
    let file = scratch.0.join(FILE);
    fs::write(&file, "{}\n").unwrap();
    fs::hard_link(&file, scratch.0.join("other")).unwrap();
    assert!(read(&scratch.0, now_s()).is_err());
    let mut mine = vec![added("https://a/", "A", now_s())];
    assert!(write(&scratch.0, &mut mine, now_s()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{}\n");
    // The thread then reads nothing and writes nothing, and a change says so.
    let mut bookmarks = Bookmarks::start(Some(scratch.0.clone()));
    let ready = std::time::Instant::now();
    while !bookmarks.ready() {
        assert!(ready.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(bookmarks.add("https://a/", "A"), Some(false));
    bookmarks.flush().unwrap().recv().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "{}\n");
}

#[test]
fn the_thread_writes_bookmarks_and_deletions_and_a_new_start_reads_them() {
    let scratch = Scratch::new();
    let mut bookmarks = Bookmarks::start(Some(scratch.0.clone()));
    // A bookmark made before the read is taken stays.
    bookmarks.add("https://a/", "A");
    bookmarks.add("https://b/", "B");
    bookmarks.flush().unwrap().recv().unwrap();
    bookmarks.delete("https://a/");
    bookmarks.flush().unwrap().recv().unwrap();
    let meta = fs::metadata(scratch.0.join(FILE)).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    drop(bookmarks);
    let mut again = Bookmarks::start(Some(scratch.0.clone()));
    let ready = std::time::Instant::now();
    while !again.ready() {
        assert!(ready.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    let shown: Vec<String> = again.bookmarks().into_iter().map(|b| b.address).collect();
    assert_eq!(shown, ["https://b/"]);
}

#[test]
fn an_agent_s_and_a_file_s_page_are_refused_and_a_withheld_one_is_not() {
    let mut editor = Editor::default();
    let mut page = |edit: fn(&mut super::super::pages::Page)| {
        let buffer = editor.add_page_buffer("*web*");
        let mut page =
            super::super::pages::Page::new(buffer, "https://example.com/".into(), "E".into());
        edit(&mut page);
        refusal(&page)
    };
    assert_eq!(page(|_| {}), None);
    assert!(
        page(|page| page.agent = Some(crate::channel::Connection { run: 1, number: 1 })).is_some()
    );
    assert!(page(|page| page.file = Some("file:///tmp/a.html".into())).is_some());
    assert_eq!(page(|page| page.withheld = true), None);
    // `W` opens a file's page withheld: it is refused as a file's all the same.
    assert!(
        page(|page| {
            page.withheld = true;
            page.file = Some("file:///tmp/a.html".into());
        })
        .is_some()
    );
}
