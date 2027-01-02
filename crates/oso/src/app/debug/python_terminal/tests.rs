//! What a start gets, and the file on a disk of the test's own. `test_oso_in_terminal.py` beside this runs the file.
//!
//! Must not depend on: Python, a debugger or a terminal.

use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use oso_dap::ask::PythonTarget;
use oso_platform::privacy::PrivateDir;

use super::*;

struct State(PathBuf);

impl State {
    fn new(name: &str) -> Self {
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let state = base.join(format!("oso-in-terminal-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        PrivateDir::open(&state).unwrap();
        Self(state)
    }

    fn give(&self, opens: Opens) -> Result<Given, String> {
        let python = Path::new("/w/.venv/bin/python");
        let target = PythonTarget::File(Path::new("/w/main.py"));
        let launch = Launch::debugpy((python, &[]), target, &[], Path::new("/w")).unwrap();
        let buffer = oso_core::editor::Editor::default().tiled().0.buffer();
        let terminal = InTerminal {
            buffer,
            number: 7,
            opens,
        };
        terminal.give(launch, python, &self.0)
    }
}

impl Drop for State {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn opened() -> Opens {
    Box::new(|| Ok("/dev/ttys042".into()))
}

#[test]
fn the_file_is_the_person_s_alone_and_goes_with_its_place() {
    let state = State::new("file");
    let given = state.give(opened()).unwrap();
    let found = fs::symlink_metadata(&given.file).unwrap();
    assert!(found.is_file());
    assert_eq!(found.mode() & 0o7777, 0o700);
    let above = given.file.parent().unwrap();
    assert_eq!(fs::metadata(above).unwrap().mode() & 0o777, 0o700);
    assert_eq!(fs::read_to_string(&given.file).unwrap(), TEXT);
    assert_eq!(unchanged(&given.file), Ok(()));
    let set = given
        .set
        .map(|(name, value)| (name, value.into_string().unwrap()));
    assert_eq!(set[0], (PYTHON, "/w/.venv/bin/python".to_owned()));
    assert_eq!(set[1], (TERMINAL, "/dev/ttys042".to_owned()));
    read_by_now(&given.file);
    assert!(!given.file.exists());
    let above = above.to_owned();
    given.place.remove();
    assert!(!above.exists());
}

#[test]
fn a_file_that_is_another_by_now_is_not_started() {
    let state = State::new("changed");
    for change in [
        (|file| fs::write(file, "#!/bin/sh\n").unwrap()) as fn(&Path),
        |file| fs::set_permissions(file, fs::Permissions::from_mode(0o777)).unwrap(),
        |file| {
            let same = file.with_file_name("same");
            fs::rename(file, &same).unwrap();
            symlink(&same, file).unwrap();
        },
        |file| fs::hard_link(file, file.with_file_name("second")).unwrap(),
        |file| fs::remove_file(file).unwrap(),
    ] {
        let given = state.give(opened()).unwrap();
        change(&given.file);
        let why = unchanged(&given.file).unwrap_err();
        assert!(why.ends_with("was changed since oso wrote it"), "{why}");
        given.place.remove();
    }
}

#[test]
fn a_place_that_is_a_link_or_open_to_others_is_refused() {
    let state = State::new("link");
    let elsewhere = state.0.join("elsewhere");
    PrivateDir::open(&elsewhere).unwrap();
    PrivateDir::open(state.0.join("debug")).unwrap();
    let all = state.0.join("debug/python");
    symlink(&elsewhere, &all).unwrap();
    assert!(state.give(opened()).is_err());
    fs::remove_file(&all).unwrap();
    fs::create_dir(&all).unwrap();
    fs::set_permissions(&all, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(state.give(opened()).is_err());
    fs::remove_dir(&all).unwrap();
    // The one of this start itself.
    PrivateDir::open(&all).unwrap();
    symlink(&elsewhere, Place::of_script(&state.0, 7).path()).unwrap();
    assert!(state.give(opened()).is_err());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn without_a_terminal_nothing_is_left() {
    let state = State::new("none");
    let why = state.give(Box::new(|| Err("none".to_owned()))).err();
    assert_eq!(why.as_deref(), Some("none"));
    let started = std::time::Instant::now();
    // It goes by a thread of its own.
    while fs::read_dir(state.0.join("debug/python")).unwrap().count() > 0 {
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
