//! When a dev instance that shows no window (`OSO_DEV_NO_WINDOW`, ADR 0381) refuses to start for its
//! state directory: it never works on the person's own state.
//!
//! Must not depend on: the window or the editor. It asks the disk only where the state is.

use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

/// Why it must not start: `state` is what `OSO_STATE_DIR` names, and `persons` where the state is
/// without that variable.
pub fn refusal(state: Option<&Path>, persons: Option<&Path>) -> Option<&'static str> {
    let Some(state) = state.filter(|state| state.is_absolute()) else {
        return Some("OSO_DEV_NO_WINDOW needs an absolute OSO_STATE_DIR");
    };
    let Some(persons) = persons else {
        return Some("OSO_DEV_NO_WINDOW cannot tell where the person's own state is");
    };
    lies_in(state, persons)
        .then_some("OSO_DEV_NO_WINDOW does not work on the person's own state (OSO_STATE_DIR)")
}

/// Whether `path` is `directory` or lies in it, links followed, whether or not either is there yet.
/// One that cannot be told counts as in it.
fn lies_in(path: &Path, directory: &Path) -> bool {
    // A `..` after a part that is not there leads nowhere known.
    if path.components().any(|part| part == Component::ParentDir) {
        return true;
    }
    let (Some(path), Some(directory)) = (resolved(path), resolved(directory)) else {
        return true;
    };
    // By its identity where it is there, as its name may differ in case.
    let is = |place: &Path| {
        place
            .metadata()
            .ok()
            .map(|found| (found.dev(), found.ino()))
    };
    let wanted = is(&directory);
    path.ancestors()
        .any(|place| place == directory || (wanted.is_some() && is(place) == wanted))
}

/// `path` with every link followed in the part of it that is there. `None` for a link that leads
/// nowhere, or a part that cannot be looked at.
fn resolved(path: &Path) -> Option<std::path::PathBuf> {
    let mut missing = Vec::new();
    for place in path.ancestors() {
        match place.symlink_metadata() {
            Ok(_) => {
                let mut found = place.canonicalize().ok()?;
                found.extend(missing.iter().rev());
                return Some(found);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing.push(place.file_name()?),
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::refusal;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    /// A directory of this test's own, removed as it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let name = format!("oso-no-window-{}-{name}", std::process::id());
            let path = std::env::temp_dir().canonicalize().unwrap().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_starts_only_with_a_state_directory_of_its_own() {
        let scratch = Scratch::new("own");
        let (own, persons) = (scratch.0.join("own"), scratch.0.join("persons"));
        assert_eq!(refusal(Some(&own), Some(&persons)), None);
        assert!(refusal(None, Some(&persons)).is_some());
        assert!(refusal(Some(Path::new("own")), Some(&persons)).is_some());
        assert!(refusal(Some(&own), None).is_some());
    }

    #[test]
    fn it_never_starts_on_the_persons_state_however_that_is_named() {
        let scratch = Scratch::new("persons");
        let persons = scratch.0.join("persons");
        let refused = |state: &Path| refusal(Some(state), Some(&persons)).is_some();
        // Before it is there, and after.
        assert!(refused(&persons) && refused(&persons.join("in/it")));
        fs::create_dir_all(persons.join("in")).unwrap();
        assert!(refused(&persons) && refused(&persons.join("in")));
        assert!(refused(&persons.join("in/new")));
        // Through a link to it, into it, or on the way to it.
        symlink(&persons, scratch.0.join("link")).unwrap();
        symlink(persons.join("in"), scratch.0.join("inner")).unwrap();
        symlink(&scratch.0, scratch.0.join("above")).unwrap();
        for link in [
            "link",
            "link/new",
            "inner",
            "inner/new",
            "above/persons/new",
        ] {
            assert!(refused(&scratch.0.join(link)), "{link}");
        }
        // Its own default place may be a link too.
        let named = scratch.0.join("link");
        assert!(refusal(Some(&persons), Some(&named)).is_some());
        // What cannot be followed is not trusted.
        symlink(scratch.0.join("nowhere"), scratch.0.join("broken")).unwrap();
        assert!(refused(&scratch.0.join("broken")));
        assert!(refused(&scratch.0.join("own/../persons")));
        // A neighbour whose name only begins the same is another place.
        assert!(!refused(&scratch.0.join("persons-of-a-flow")));
    }
}
