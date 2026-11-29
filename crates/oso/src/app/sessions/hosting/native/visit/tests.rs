//! Where a path written in a reply is found: as written, against the repository's root, as
//! the end of a file the session's calls named, and never on another computer.
//!
//! Must not depend on: the app or the UI; only the disk of a scratch directory.

use std::fs;
use std::path::{Path, PathBuf};

use super::{
    Entry, How, Look, Place, called, clean, device_name, elsewhere, far_start, find, shown_address,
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
    }
}

fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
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
        Ok(place(
            session.join("src/a.rs"),
            How::Written,
            false,
            &session
        ))
    );
    assert_eq!(
        find(&look("./src/../src/a.rs", &session, vec![])),
        Ok(place(
            session.join("src/a.rs"),
            How::Written,
            false,
            &session
        ))
    );
    // Written from the repository's root, as Claude often does.
    assert_eq!(
        find(&look("docs/dev/b.md", &session, vec![])),
        Ok(place(root.join("docs/dev/b.md"), How::Root, true, &session))
    );
    // The end of a file the calls named.
    let named = root.join("far.rs");
    assert_eq!(
        find(&look(
            "far.rs",
            &session,
            vec![lossy(&session.join("src/a.rs")), lossy(&named)]
        )),
        Ok(place(root.join("far.rs"), How::Root, true, &session))
    );
    fs::create_dir_all(root.join("x/deep")).unwrap();
    fs::write(root.join("x/deep/c.rs"), "").unwrap();
    assert_eq!(
        find(&look(
            "deep/c.rs",
            &session,
            vec![lossy(&root.join("x/deep/c.rs"))]
        )),
        Ok(place(root.join("x/deep/c.rs"), How::Called, true, &session))
    );
    // On a directory boundary only: `p/c.rs` is not the end of `deep/c.rs`.
    let missed = find(&look(
        "p/c.rs",
        &session,
        vec![lossy(&root.join("x/deep/c.rs"))],
    ));
    assert_eq!(
        missed,
        Err("No such file: p/c.rs (looked in the session's directory, its repository's root, the paths this session's calls named)".to_owned())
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
        Ok(place(file.clone(), How::Written, true, &session))
    );
    // A directory opens as one.
    let found = find(&look(&root.to_string_lossy(), &session, vec![])).unwrap();
    assert_eq!(found.entry, Entry::Directory);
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
    assert_eq!(find(&home), Ok(place(file, How::Written, true, &session)));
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
