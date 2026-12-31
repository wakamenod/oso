//! Tests of the plugin's text and of the file it is written to. What its hook asks is checked by
//! `just opencode-plugin`, which runs the text with node.
//!
//! Must not depend on: opencode; no test here runs the text.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::super::config::{DEVICES_OF_OSO, FREE, READS_OF_OSO, REPORT_OF_OSO};
use super::{FILE, NAME, SHA256, TEXT, ready, ready_with};

/// A state directory of a test's own.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let mut random = [0; 8];
        oso_platform::random::fill(&mut random).unwrap();
        let name = format!("oso-plugin-{name}-{:016x}", u64::from_ne_bytes(random));
        // Resolved, as the system's own temporary directory may be reached through a link.
        let base = std::env::temp_dir().canonicalize().unwrap();
        let dir = base.join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    /// Where the plugin's file goes.
    fn file(&self) -> PathBuf {
        self.0
            .join("opencode-plugin")
            .join(&SHA256[..NAME])
            .join(FILE)
    }

    /// The file's directory, made as oso makes it, with nothing in it.
    #[cfg(unix)]
    fn emptied(&self) -> PathBuf {
        ready(&self.0).unwrap();
        fs::remove_file(self.file()).unwrap();
        self.file().parent().unwrap().to_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The names in `directory`.
fn names(directory: &Path) -> Vec<String> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// Gives the file at `path` a time long past, and returns it.
fn age(path: &Path) -> SystemTime {
    let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(past).unwrap();
    past
}

#[cfg(target_os = "macos")]
#[test]
fn the_text_is_the_one_the_author_approved() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/sessions/driver/opencode/plugin/index.js");
    let digest = oso_platform::signature::file_sha256(&source).unwrap();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        hex, SHA256,
        "a change of the text needs the author's approval"
    );
    assert_eq!(fs::read_to_string(&source).unwrap(), TEXT);
}

#[test]
fn the_text_lets_run_unasked_what_the_configuration_does() {
    let list = TEXT
        .split_once("const FREE = new Set(")
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(list, _)| list)
        .unwrap();
    let list: Vec<String> = serde_json::from_str(list).unwrap();
    assert_eq!(
        list,
        [
            &FREE[..],
            &READS_OF_OSO[..],
            &[REPORT_OF_OSO],
            &DEVICES_OF_OSO[..]
        ]
        .concat()
    );
}

/// The reader finds what the text says of a call by this name (`reader/asks.rs`).
#[test]
fn the_text_names_its_note_as_the_reader_does() {
    assert!(TEXT.contains(r#"const NOTE = "oso\0asks""#));
}

#[test]
fn the_file_is_written_where_opencode_is_told() {
    let scratch = Scratch::new("absent");
    let directory = ready(&scratch.0).unwrap();
    assert_eq!(directory.join(FILE), scratch.file());
    assert_eq!(fs::read_to_string(scratch.file()).unwrap(), TEXT);
    assert_eq!(names(&directory), [FILE], "nothing else is left there");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&scratch.file()), 0o600);
        assert_eq!(mode(&directory), 0o700);
        assert_eq!(mode(directory.parent().unwrap()), 0o700);
    }
}

#[test]
fn a_file_that_is_right_is_not_written_again() {
    let scratch = Scratch::new("right");
    ready(&scratch.0).unwrap();
    let past = age(&scratch.file());
    ready_with(&scratch.0, |_| panic!("it is right already")).unwrap();
    let now = fs::metadata(scratch.file()).unwrap().modified().unwrap();
    assert_eq!(now, past, "opencode would load it again");
}

#[test]
fn a_changed_file_is_replaced() {
    let scratch = Scratch::new("changed");
    ready(&scratch.0).unwrap();
    // As long as oso's, so that only the bytes tell.
    let same_length = TEXT.replacen("allow", "ALLOW", 1);
    assert_eq!(same_length.len(), TEXT.len());
    for other in ["", "export default {}", &same_length] {
        fs::write(scratch.file(), other).unwrap();
        ready(&scratch.0).unwrap();
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), TEXT);
    }
    assert_eq!(names(scratch.file().parent().unwrap()), [FILE]);
}

#[test]
fn with_no_room_the_start_is_refused_and_what_was_there_stays() {
    let scratch = Scratch::new("room");
    let full = |file: &mut fs::File| {
        file.write_all(&TEXT.as_bytes()[..100])?;
        Err(io::ErrorKind::StorageFull.into())
    };
    let error = ready_with(&scratch.0, full).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    let path = scratch.file().display().to_string();
    assert!(error.to_string().contains(&path), "{error}");
    let directory = scratch.file().parent().unwrap().to_owned();
    assert!(names(&directory).is_empty(), "no half of a file is left");

    fs::write(scratch.file(), "another text").unwrap();
    ready_with(&scratch.0, full).unwrap_err();
    assert_eq!(names(&directory), [FILE]);
    let there = fs::read_to_string(scratch.file()).unwrap();
    assert_eq!(there, "another text");
}

#[test]
fn a_directory_in_the_file_s_place_refuses_the_start() {
    let scratch = Scratch::new("directory");
    ready(&scratch.0).unwrap();
    fs::remove_file(scratch.file()).unwrap();
    fs::create_dir(scratch.file()).unwrap();
    fs::write(scratch.file().join("kept"), "").unwrap();
    ready(&scratch.0).unwrap_err();
    assert!(scratch.file().join("kept").exists());
    assert_eq!(names(scratch.file().parent().unwrap()), [FILE]);
}

#[cfg(unix)]
#[test]
fn a_link_in_the_file_s_place_is_replaced_and_not_followed() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("link");
    let directory = scratch.emptied();
    // To a file that holds oso's very text, to one that does not, and to nothing.
    for (name, text) in [
        ("same", Some(TEXT)),
        ("other", Some("kept")),
        ("none", None),
    ] {
        let target = scratch.0.join(name);
        if let Some(text) = text {
            fs::write(&target, text).unwrap();
        }
        let _ = fs::remove_file(scratch.file());
        symlink(&target, scratch.file()).unwrap();
        ready(&scratch.0).unwrap();
        let there = fs::symlink_metadata(scratch.file()).unwrap();
        assert!(there.is_file(), "{name}: a file of its own, not a link");
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), TEXT);
        assert_eq!(fs::read_to_string(&target).ok().as_deref(), text, "{name}");
    }
    assert_eq!(names(&directory), [FILE]);
}

#[cfg(unix)]
#[test]
fn a_right_text_that_others_could_change_is_replaced() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let scratch = Scratch::new("shared");
    ready(&scratch.0).unwrap();
    fs::set_permissions(scratch.file(), fs::Permissions::from_mode(0o666)).unwrap();
    ready(&scratch.0).unwrap();
    let mode = fs::metadata(scratch.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // A second name, outside the private directory.
    let second = scratch.0.join("second");
    fs::hard_link(scratch.file(), &second).unwrap();
    ready(&scratch.0).unwrap();
    assert_eq!(fs::metadata(scratch.file()).unwrap().nlink(), 1);
    assert!(second.exists());
}

#[cfg(unix)]
#[test]
fn a_place_others_can_change_refuses_the_start() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let scratch = Scratch::new("open");
    let directory = scratch.emptied();
    let parent = directory.parent().unwrap().to_owned();
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    // The directory itself, read by others or changed by them; then the one above it.
    for (path, mode) in [(&directory, 0o755), (&directory, 0o777), (&parent, 0o777)] {
        set(path, mode);
        let error = ready(&scratch.0).unwrap_err();
        assert!(names(&directory).is_empty(), "{mode:o}: {error}");
        set(path, 0o700);
    }
    // A link in the directory's place, to one that is private.
    let elsewhere = scratch.0.join("elsewhere");
    fs::rename(&directory, &elsewhere).unwrap();
    symlink(&elsewhere, &directory).unwrap();
    ready(&scratch.0).unwrap_err();
    assert!(
        names(&elsewhere).is_empty(),
        "nothing is written through it"
    );
}

/// The server that the configuration names is `oso`, and the names made of any longer one are kept for it.
#[test]
fn the_text_keeps_the_names_of_osos_tools_before_its_first_line() {
    assert!(TEXT.contains("const KEPT = /^oso[^A-Za-z0-9-]/\n"));
    let removes = TEXT.find("if (KEPT.test(name)) servers.remove(name)");
    let connects = TEXT.find("\n    connect()\n");
    assert!(removes.is_some() && removes < connects);
}
