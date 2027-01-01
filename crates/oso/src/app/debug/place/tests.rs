//! What is made and removed on a disk of the test's own.
//!
//! Must not depend on: a debugger or Go.

use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use super::*;

struct State(PathBuf);

impl State {
    fn new(name: &str) -> Self {
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let state = base.join(format!("oso-place-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&state);
        PrivateDir::open(&state).unwrap();
        Self(state)
    }

    /// A directory beside those of the starts, with a file in it.
    fn left(&self, name: &str) -> PathBuf {
        let place = all(&self.0).join(name);
        fs::create_dir_all(&place).unwrap();
        fs::write(place.join("prog"), b"x").unwrap();
        place
    }
}

impl Drop for State {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// No process has this number.
const GONE: u32 = 1 << 30;

#[test]
fn a_place_is_private_and_empty_and_goes_with_what_is_in_it() {
    let state = State::new("made");
    PrivateDir::open(all(&state.0)).unwrap();
    let place = Place::of(&state.0, 7);
    // One of an earlier oso with this number.
    let same = state.left(&format!("{}-7", std::process::id()));
    assert_eq!(same, place.path());
    make(place.path()).unwrap();
    assert_eq!(fs::metadata(place.path()).unwrap().mode() & 0o777, 0o700);
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);
    fs::write(place.path().join("shop"), b"x").unwrap();
    place.remove();
    assert!(!same.exists());
    assert!(all(&state.0).exists());
}

#[test]
fn one_that_is_dropped_goes_too() {
    let state = State::new("dropped");
    let place = Place::of(&state.0, 1);
    make(place.path()).unwrap();
    let path = place.path().to_owned();
    drop(place);
    let started = std::time::Instant::now();
    while path.exists() {
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn only_what_an_oso_that_has_gone_left_is_removed_at_a_start() {
    let state = State::new("left");
    PrivateDir::open(all(&state.0)).unwrap();
    let gone = state.left(&format!("{GONE}-3"));
    let parent = std::os::unix::process::parent_id();
    let kept = [
        // An oso that runs, and another start of this one.
        state.left(&format!("{parent}-1")),
        state.left(&format!("{}-2", std::process::id())),
        // Names that are none of these.
        state.left(&format!("{GONE}")),
        state.left(&format!("{GONE}-")),
        state.left(&format!("{GONE}-0")),
        state.left(&format!("0{GONE}-1")),
        state.left(&format!("{GONE}-1x")),
        state.left(&format!("{GONE}-1-1")),
        state.left("notes"),
    ];
    // A link of the right name, and a directory in one of these, are not followed or emptied.
    let outside = state.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("mine"), b"x").unwrap();
    symlink(&outside, all(&state.0).join(format!("{GONE}-4"))).unwrap();
    let deep = state.left(&format!("{GONE}-5"));
    fs::create_dir(deep.join("sub")).unwrap();
    fs::write(deep.join("sub/mine"), b"x").unwrap();
    symlink(&outside, deep.join("link")).unwrap();

    let place = Place::of(&state.0, 9);
    make(place.path()).unwrap();
    assert!(!gone.exists());
    for kept in kept {
        assert!(kept.join("prog").exists(), "{}", kept.display());
    }
    assert!(outside.join("mine").exists() && deep.join("sub/mine").exists());
    assert!(!deep.join("link").exists());
}

#[test]
fn a_directory_that_others_can_read_or_that_is_a_link_is_refused() {
    let state = State::new("refused");
    let above = all(&state.0);
    PrivateDir::open(&above).unwrap();
    fs::set_permissions(&above, fs::Permissions::from_mode(0o755)).unwrap();
    let place = Place::of(&state.0, 1);
    let said = make(place.path()).unwrap_err();
    assert!(
        said.starts_with("There is no place for the program: "),
        "{said}"
    );
    fs::remove_dir(&above).unwrap();
    let elsewhere = state.0.join("elsewhere");
    PrivateDir::open(&elsewhere).unwrap();
    symlink(&elsewhere, &above).unwrap();
    assert!(make(place.path()).is_err());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}
