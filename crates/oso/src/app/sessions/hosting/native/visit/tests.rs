//! Where a path written in a reply is found: as written, against the repository's root, as
//! the end of a file the session's calls named, and never on another computer.
//!
//! Must not depend on: the app or the UI; only the disk of a scratch directory.

use std::fs;
use std::path::{Path, PathBuf};

use super::find::{clean, device_name, elsewhere, far_start};
use super::{
    Act, Entry, How, Look, Looked, Place, Plain, act, called, find, plain, shown_address,
    unclear_host,
};

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-visit-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // As the session's directory is, absolute and with no link in it.
    dir.canonicalize().unwrap()
}

fn look(written: &str, directory: &Path, called: Vec<String>) -> Look {
    Look {
        written: written.to_owned(),
        line: Some(3),
        column: None,
        directory: directory.to_path_buf(),
        home: None,
        called,
        visited: Vec::new(),
        picked: None,
        live: (std::sync::Arc::default(), 0),
    }
}

fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// One place, as [`place`] makes it.
fn one(path: PathBuf, how: How, outside: bool, session: &Path) -> Looked {
    Looked::One(place(path, how, outside, session))
}

fn place(path: PathBuf, how: How, outside: bool, session: &Path) -> Place {
    let shown = match path.strip_prefix(session) {
        Ok(relative) if !outside => relative.to_string_lossy().into_owned(),
        _ => path.to_string_lossy().into_owned(),
    };
    Place {
        shown,
        path,
        line: Some(3),
        column: None,
        entry: Entry::File,
        how,
        outside,
    }
}

#[test]
fn a_path_is_found_where_it_is_nearest() {
    let root = scratch("nearest");
    let session = root.join("crates/oso");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(session.join("src")).unwrap();
    fs::create_dir_all(root.join("docs/dev")).unwrap();
    fs::write(session.join("src/a.rs"), "").unwrap();
    fs::write(root.join("docs/dev/b.md"), "").unwrap();
    fs::write(root.join("far.rs"), "").unwrap();
    assert_eq!(
        find(&look("src/a.rs", &session, vec![])),
        Ok(one(session.join("src/a.rs"), How::Written, false, &session))
    );
    assert_eq!(
        find(&look("./src/../src/a.rs", &session, vec![])),
        Ok(one(session.join("src/a.rs"), How::Written, false, &session))
    );
    // Written from the repository's root, as Claude often does.
    assert_eq!(
        find(&look("docs/dev/b.md", &session, vec![])),
        Ok(one(root.join("docs/dev/b.md"), How::Root, true, &session))
    );
    // The end of a file the calls named.
    let named = root.join("far.rs");
    assert_eq!(
        find(&look(
            "far.rs",
            &session,
            vec![lossy(&session.join("src/a.rs")), lossy(&named)]
        )),
        Ok(one(root.join("far.rs"), How::Root, true, &session))
    );
    fs::create_dir_all(root.join("x/deep")).unwrap();
    fs::write(root.join("x/deep/c.rs"), "").unwrap();
    assert_eq!(
        find(&look(
            "deep/c.rs",
            &session,
            vec![lossy(&root.join("x/deep/c.rs"))]
        )),
        Ok(one(root.join("x/deep/c.rs"), How::Called, true, &session))
    );
    // On a directory boundary only: `p/c.rs` is not the end of `deep/c.rs`.
    let missed = find(&look(
        "p/c.rs",
        &session,
        vec![lossy(&root.join("x/deep/c.rs"))],
    ));
    assert_eq!(
        missed,
        Err("No such file: p/c.rs (looked in the session's directory, its repository's root, the paths this session's calls named and the files open in the project, the project's files, the files open outside the project)".to_owned())
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_absolute_path_is_taken_as_written() {
    let root = scratch("absolute");
    fs::create_dir_all(root.join("d")).unwrap();
    let session = root.join("d");
    let file = root.join("f.txt");
    fs::write(&file, "").unwrap();
    let written = file.to_string_lossy().into_owned();
    assert_eq!(
        find(&look(&written, &session, vec![])),
        Ok(one(file.clone(), How::Written, true, &session))
    );
    // A directory opens as one.
    let found = find(&look(&root.to_string_lossy(), &session, vec![]));
    assert!(matches!(found, Ok(Looked::One(place)) if place.entry == Entry::Directory));
    let gone = root.join("gone.txt");
    assert_eq!(
        find(&look(&gone.to_string_lossy(), &session, vec![])),
        Err(format!(
            "No such file: {} (looked as written)",
            gone.display()
        ))
    );
    // `~/` is the home directory, when there is one.
    let mut home = look("~/f.txt", &session, vec![]);
    assert_eq!(find(&home), Err("No home directory for ~/f.txt".to_owned()));
    home.home = Some(root.clone());
    assert_eq!(find(&home), Ok(one(file, How::Written, true, &session)));
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn only_a_file_or_a_directory_opens() {
    let root = scratch("device");
    // A device is there, and neither.
    assert_eq!(
        find(&look("/dev/null", &root, vec![])),
        Err("No such file: /dev/null (looked as written)".to_owned())
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_path_on_another_computer_is_never_looked_at() {
    assert!(elsewhere(Path::new("//host/share/a.rs")));
    assert!(elsewhere(Path::new("\\\\host\\share\\a.rs")));
    // An automounter looks up the host the next part names.
    assert!(elsewhere(Path::new("/net/data.example/share/a.md")));
    assert!(!elsewhere(Path::new("/srv/net/a.rs")));
    assert!(!elsewhere(Path::new("net/a.rs")));
    assert!(!elsewhere(Path::new("/srv/a.rs")));
    let session = scratch("elsewhere");
    let mut far = look("~/../../net/host.example/x/a.md", &session, vec![]);
    far.home = Some(session.join("home"));
    assert!(find(&far).is_err());
    assert!(find(&look("/net/host.example/a.md", &session, vec![])).is_err());
    let _ = fs::remove_dir_all(&session);
    assert_eq!(clean(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
}

#[test]
fn a_drive_s_verbatim_prefix_is_this_computer_s() {
    use std::ffi::OsStr;
    use std::path::Prefix;
    // As Windows parses them, on any computer.
    assert!(!far_start(
        r"\\?\C:\Users\a.rs",
        Some(Prefix::VerbatimDisk(b'C'))
    ));
    assert!(!far_start(r"C:\Users\a.rs", Some(Prefix::Disk(b'C'))));
    let (host, share) = (OsStr::new("host"), OsStr::new("share"));
    assert!(far_start(r"\\host\share", Some(Prefix::UNC(host, share))));
    assert!(far_start(
        r"\\?\UNC\host\share",
        Some(Prefix::VerbatimUNC(host, share))
    ));
    assert!(far_start(
        r"\\.\COM1",
        Some(Prefix::DeviceNS(OsStr::new("COM1")))
    ));
    assert!(far_start(
        r"\\?\Volume{0}\",
        Some(Prefix::Verbatim(OsStr::new("Volume{0}")))
    ));
    assert!(far_start("//host/share", None));
    assert!(far_start(r"\\host\share", None));
    assert!(!far_start("/srv/a.rs", None));
}

#[cfg(windows)]
#[test]
fn a_windows_path_is_judged_by_its_prefix() {
    assert!(!elsewhere(Path::new(r"\\?\C:\Users\a.rs")));
    assert!(!elsewhere(Path::new(r"C:\Users\a.rs")));
    assert!(!elsewhere(Path::new(r"C:/Users/a.rs")));
    for far in [
        r"\\host\share\a.rs",
        "//host/share/a.rs",
        r"\\?\UNC\host\share\a.rs",
        r"\\.\COM1",
        r"\\.\C:\a.rs",
        r"\\?\Volume{0}\a.rs",
        r"\\?\C:\Users\NUL",
        r"C:\Users\con.txt",
    ] {
        assert!(elsewhere(Path::new(far)), "{far}");
    }
}

#[test]
fn a_windows_device_s_name_is_known() {
    for name in ["CON", "nul", "aux.txt", "COM1.md", "lpt9", "Prn.x.y"] {
        assert!(device_name(name), "{name}");
    }
    for name in ["console", "COM", "COM10", "nulls.rs", "lpt.txt", "a.rs"] {
        assert!(!device_name(name), "{name}");
    }
}

#[test]
fn only_a_plain_address_opens_http_as_its_https_twin_would() {
    assert_eq!(plain("https://example.com/a?b=c#d"), Some(Plain::Https));
    assert_eq!(plain("http://127.0.0.1:8080/x"), Some(Plain::Http));
    assert_eq!(plain("http://localhost:3000/"), Some(Plain::Http));
    // A user's name hides the host after it; other characters, another scheme or none.
    for not in [
        "https://user@example.com/",
        "http://user:pass@127.0.0.1/",
        "https://exa\u{0430}mple.com/",
        "https://[::1]/",
        "ftp://example.com/",
        "https://",
        "http://-x/",
        "mailto:a@example.com",
    ] {
        assert_eq!(plain(not), None, "{not}");
    }
    assert_eq!(plain(&format!("https://e.com/{}", "a".repeat(2048))), None);
}

#[test]
fn a_hidden_http_target_and_an_unclear_host_are_copied() {
    // Written, both schemes open; a hidden target only as `https`.
    assert_eq!(act("http://127.0.0.1:8080/", false), Act::Open(Plain::Http));
    assert_eq!(act("https://example.com/", true), Act::Open(Plain::Https));
    assert!(matches!(
        act("http://192.168.1.1/apply", true),
        Act::Copy(_)
    ));
    assert_eq!(act("https://user@example.com/", false), Act::Say);
    // A host a browser reads as another, written or hidden, of either scheme.
    for unclear in [
        "http://2130706433/",
        "http://0x7f000001/",
        "http://0x7f.1/",
        "http://0177.0.0.1/",
        "http://127.1/",
        "https://127.0.0.256/",
        "https://m%61il.example/",
        "http://1.2.3.4.5/",
        "http://example.08/",
    ] {
        assert!(unclear_host(unclear), "{unclear}");
        assert!(matches!(act(unclear, false), Act::Copy(_)), "{unclear}");
    }
    for clear in [
        "http://127.0.0.1:8765/problem",
        "http://10.0.0.255/",
        "https://example.com/a%20b",
        "https://a1.example/",
        "https://0x.example/",
        "http://127.0.0.1./",
        "https://example.com?q=1",
    ] {
        assert!(!unclear_host(clear), "{clear}");
    }
}

#[test]
fn the_echo_area_shows_an_address_s_host_whole() {
    let host = format!("github.com.{}.evil.example", "a".repeat(240));
    let address = format!("https://{host}/{}", "p".repeat(400));
    let shown = shown_address(&address);
    assert!(shown.starts_with(&format!("https://{host}/")), "{shown}");
    assert!(shown.len() < address.len());
    assert_eq!(shown_address("https://a.example/x"), "https://a.example/x");
}

#[test]
fn the_calls_paths_come_newest_first_each_once() {
    use crate::sessions::native::rows::{Kind, Row, Tool, ToolState};
    use crate::sessions::native::wire::ToolInput;
    let tool = |path: &str| Tool {
        id: path.to_owned(),
        name: "Read".to_owned(),
        input: ToolInput {
            path: Some(path.to_owned()),
            ..ToolInput::default()
        },
        streamed: 0,
        state: ToolState::Done,
        result: None,
        progress: None,
        folded: true,
        apart: false,
        approved: None,
        allowed: None,
        waiting: false,
        answered: None,
        all_images: false,
    };
    let row = |tools| Row {
        kind: Kind::Tools(tools),
        depth: 0,
        folded: false,
        gap: false,
        hidden: false,
        worked: None,
    };
    let rows = [
        row(vec![tool("/a"), tool("/b")]),
        row(vec![tool("/c"), tool("/a")]),
    ];
    assert_eq!(called(&rows), ["/a", "/c", "/b"]);
}

#[test]
fn a_short_path_is_looked_for_as_ecc_does_and_several_are_offered_nearest_first() {
    let root = scratch("short");
    let session = root.join("crates/oso");
    fs::create_dir_all(root.join(".git")).unwrap();
    for dir in ["crates/oso/src", "docs", "zz/deep"] {
        fs::create_dir_all(root.join(dir)).unwrap();
        fs::write(root.join(dir).join("c.rs"), "").unwrap();
    }
    let paths = |found: Result<Looked, String>| match found {
        Ok(Looked::Several(places)) => places
            .into_iter()
            .map(|place| (place.shown, place.how))
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let (docs, deep) = (root.join("docs/c.rs"), root.join("zz/deep/c.rs"));
    // The project's files, the nearest to the session's directory first.
    assert_eq!(
        paths(find(&look("c.rs", &session, vec![]))),
        [
            (lossy(&Path::new("src").join("c.rs")), How::Project),
            (lossy(&docs), How::Project),
            (lossy(&deep), How::Project),
        ]
    );
    // What the session's calls named comes before them, and one of them is the file.
    assert_eq!(
        find(&look("c.rs", &session, vec![lossy(&deep)])),
        Ok(one(deep.clone(), How::Called, true, &session))
    );
    assert_eq!(
        paths(find(&look(
            "c.rs",
            &session,
            vec![lossy(&deep), lossy(&docs)]
        ))),
        [(lossy(&docs), How::Called), (lossy(&deep), How::Called)]
    );
    // The one picked before, while it is there.
    let mut picked = look("c.rs", &session, vec![lossy(&docs)]);
    picked.picked = Some(deep.clone());
    assert_eq!(
        find(&picked),
        Ok(one(deep.clone(), How::Picked, true, &session))
    );
    fs::remove_file(&deep).unwrap();
    assert_eq!(
        find(&picked),
        Ok(one(docs.clone(), How::Called, true, &session))
    );
    // A file oso visits in the project, and else one outside it.
    let outside = scratch("short-outside");
    fs::write(outside.join("e.md"), "").unwrap();
    fs::write(root.join("docs/v.md"), "").unwrap();
    let mut visited = look("v.md", &session, vec![]);
    visited.visited = vec![root.join("docs/v.md"), outside.join("v.md")];
    assert_eq!(
        find(&visited),
        Ok(one(root.join("docs/v.md"), How::Visited, true, &session))
    );
    let mut visited = look("e.md", &session, vec![]);
    visited.visited = vec![outside.join("e.md")];
    assert_eq!(
        find(&visited),
        Ok(one(outside.join("e.md"), How::Outside, true, &session))
    );
    // A path with `..` is only taken against the two directories.
    assert!(find(&look("../c.rs", &session, vec![lossy(&docs)])).is_err());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn no_link_leads_a_look_to_another_computer_and_home_is_never_walked() {
    use std::os::unix::fs::symlink;
    let root = scratch("links");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("vendor/x")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/real.rs"), "").unwrap();
    // A link to an automounter's host is neither followed nor offered, wherever it is met.
    symlink(
        "/net/host.example/s/setup.md",
        root.join("vendor/x/setup.md"),
    )
    .unwrap();
    let up = "../".repeat(root.components().count() - 1);
    symlink(format!("{up}net/host.example/s"), root.join("far")).unwrap();
    assert_eq!(super::find::there(&root.join("vendor/x/setup.md")), None);
    assert_eq!(super::find::there(&root.join("far/a.md")), None);
    assert!(find(&look("setup.md", &root, vec![])).is_err());
    let called = vec![lossy(&root.join("vendor/x/setup.md"))];
    assert!(find(&look("x/setup.md", &root, called)).is_err());
    // One that stays on this computer is followed, by its words.
    symlink("src/real.rs", root.join("near.rs")).unwrap();
    assert_eq!(super::find::there(&root.join("near.rs")), Some(Entry::File));
    // A session in the home directory, however spelled, walks none of it.
    let home = scratch("links-home");
    fs::create_dir_all(home.join("deep")).unwrap();
    fs::write(home.join("deep/notes.md"), "").unwrap();
    let spelled = scratch("links-spelled").join("home");
    symlink(&home, &spelled).unwrap();
    for named in [home.clone(), spelled] {
        let mut asked = look("notes.md", &home, vec![]);
        asked.home = Some(named);
        assert!(find(&asked).is_err());
    }
    // A newer look stops the walk of an older one.
    fs::write(root.join("src/older.rs"), "").unwrap();
    let mut older = look("older.rs", &root, vec![]);
    older.live = (std::sync::Arc::new(1.into()), 0);
    assert!(find(&older).is_err());
    older.live = (std::sync::Arc::new(1.into()), 1);
    assert_eq!(
        find(&older),
        Ok(one(root.join("src/older.rs"), How::Project, false, &root))
    );
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&home);
}
