//! What oso makes sure of in the browser's profile before CEF reads it (ADR 0206, B4d), on the
//! loading thread: Chromium's experiments are not on, CEF's password manager and autofill are
//! off, as 1Password is the person's only store (Q3), and so is Safe Browsing, whose list
//! updates reach Google on their own (ADR 0206, "What CEF reaches on its own"). A file of the
//! profile's that cannot be read keeps the browser off, and says why; it is never replaced.
//! Chromium saves no history, and its own records of the pages shown are deleted before CEF
//! starts and after it ends (ADR 0206, "Chromium's own records").
//!
//! Must not depend on: the UI thread, CEF or how a frame is drawn; this reads and writes files.
//!
//! - `Local State` that lists any `browser.enabled_labs_experiments`, as `about:flags` writes
//!   them, keeps the browser off: CEF may make them switches of its own command line, which
//!   oso's list of switches would not see.
//! - `Default/Preferences`, the profile's own, which Chromium keeps in the `Default` directory
//!   under CEF's cache path, gets [`OFF`] as false and [`ON`] as true at each start, written
//!   whole through a `.part` only when one is not so already; a new profile gets a file of them
//!   alone.
//! - [`RECORDS`] in `Default`, each with its `-journal`, are deleted where they are regular
//!   files, by their own names in the directory, never through a link; a name that is anything
//!   else is left, and keeps the browser off.
//! - [`RECORD_TREES`] in `Default` are deleted whole where they are directories, a name at a time
//!   from each directory's own descriptor, following no link and never into another file system;
//!   a link or a file at that name is left, and a tree that cannot be deleted whole keeps the
//!   browser off, as does one of [`RECORDS`].

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use oso_platform::file_meta::{Directory, EntryKind};
use oso_platform::privacy::PrivateDir;
use serde_json::{Map, Value};

/// The most bytes of the profile's `Local State` or `Preferences` read.
const MOST_READ: u64 = 16 << 20;

/// The preferences turned off: Safe Browsing, whose list updates reach Google with no page
/// asking (ADR 0206, "What CEF reaches on its own"), CEF's password manager, its automatic
/// sign-in, its password leak check and its form autofill, as dotted paths in `Preferences`.
pub(super) const OFF: [&str; 6] = [
    "safebrowsing.enabled",
    "credentials_enable_service",
    "credentials_enable_autosignin",
    "profile.password_manager_leak_detection",
    "autofill.profile_enabled",
    "autofill.credit_card_enabled",
];

/// The preferences turned on: Chromium saves no history of the pages shown, nor their top
/// sites or visited links (ADR 0206, "Chromium's own records").
pub(super) const ON: [&str; 1] = ["history.saving_disabled"];

/// Chromium's own records of the pages shown, in the profile's `Default` directory: their
/// addresses, titles and icons, a page withheld from agents among them (ADR 0198). oso uses none
/// of them; its history is its own.
const RECORDS: [&str; 6] = [
    "Favicons",
    "History",
    "Top Sites",
    "Network Action Predictor",
    "Shortcuts",
    "Visited Links",
];

/// Chromium's own directories of records in the profile's `Default` directory: its shared
/// database (leveldb_proto's), whose download records keep each download's addresses, the page's
/// among them, after it ended (ADR 0206, "Chromium's own records"). oso reads nothing of it.
const RECORD_TREES: [&str; 1] = ["shared_proto_db"];

/// Refuses a profile whose `Local State` turns on Chromium's experiments, or cannot be read.
pub(super) fn no_experiments(profile: &Path) -> Result<(), String> {
    let unread = || "the browser's profile has a Local State that cannot be read".to_owned();
    let bytes = crate::sessions::record::read_file(profile, "Local State", MOST_READ)
        .map_err(|_| unread())?;
    match bytes.as_deref().map(experiments_on) {
        Some(Some(true)) => Err(
            "the browser's profile turns on Chromium's experiments (about:flags), which oso does not allow"
                .to_owned(),
        ),
        Some(None) => Err(unread()),
        _ => Ok(()),
    }
}

/// Whether a `Local State`'s `browser.enabled_labs_experiments` lists any; `None` if it is no
/// JSON object.
fn experiments_on(bytes: &[u8]) -> Option<bool> {
    let state: Value = serde_json::from_slice(bytes).ok()?;
    state.as_object()?;
    let labs = (state.get("browser")).and_then(|browser| browser.get("enabled_labs_experiments"));
    Some(match labs {
        Some(Value::Array(labs)) => !labs.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    })
}

/// Turns [`OFF`] off and [`ON`] on in the profile's `Default/Preferences`, writing it only if
/// one was not so. Refuses a `Preferences` that cannot be read or is no JSON object, which it
/// leaves as it is.
pub(super) fn preferences_set(profile: &Path) -> Result<(), String> {
    let unread = || "the browser's profile has Preferences that cannot be read".to_owned();
    let profile = &profile.join("Default");
    PrivateDir::open(profile).map_err(|e| e.to_string())?;
    let bytes = crate::sessions::record::read_file(profile, "Preferences", MOST_READ)
        .map_err(|_| unread())?;
    let before = match bytes {
        Some(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(map)) => map,
            _ => return Err(unread()),
        },
        None => Map::new(),
    };
    let Some(after) = set(before) else {
        return Ok(());
    };
    let directory = PrivateDir::open(profile).map_err(|e| e.to_string())?;
    let text = Value::Object(after).to_string();
    crate::sessions::record::replace_file(&directory, "Preferences", "Preferences.part", &text)
        .map_err(|e| format!("the browser's Preferences could not be written: {e}"))
}

/// `preferences` with each of [`OFF`] false and of [`ON`] true, or `None` if they all were
/// already. A path whose way holds something other than an object gets an object in its place.
fn set(mut preferences: Map<String, Value>) -> Option<Map<String, Value>> {
    let mut changed = false;
    let wanted = (OFF.iter().map(|path| (*path, false))).chain(ON.iter().map(|path| (*path, true)));
    for (path, value) in wanted {
        let mut at = &mut preferences;
        let mut names = path.split('.').peekable();
        while let Some(name) = names.next() {
            if names.peek().is_none() {
                if at.get(name) != Some(&Value::Bool(value)) {
                    at.insert(name.to_owned(), Value::Bool(value));
                    changed = true;
                }
                break;
            }
            let next = at
                .entry(name.to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
            if !next.is_object() {
                *next = Value::Object(Map::new());
                changed = true;
            }
            let Value::Object(map) = next else {
                break;
            };
            at = map;
        }
    }
    changed.then_some(preferences)
}

/// Deletes [`RECORDS`] and their `-journal`s from the profile's `Default` directory, each only
/// if it is a regular file, and [`RECORD_TREES`] whole, each only if it is a directory; one that
/// is not is left, and refused once the rest are deleted. A profile with no `Default` yet has
/// none.
pub(super) fn forget_records(profile: &Path) -> Result<(), String> {
    let refused =
        |what: String| format!("the browser's profile keeps records oso does not delete: {what}");
    let Some(default) = PrivateDir::existing(profile.join("Default")).map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let directory = Directory::open(default.path()).map_err(|e| refused(e.to_string()))?;
    let names = RECORDS
        .iter()
        .flat_map(|name| [(*name).to_owned(), format!("{name}-journal")]);
    let mut left = Vec::new();
    for name in names {
        let gone = match directory.kind_of(OsStr::new(&name)) {
            Ok(EntryKind::File) => directory.remove(OsStr::new(&name)),
            Ok(_) => Err(io::Error::other("not a regular file")),
            Err(e) => Err(e),
        };
        match gone {
            Err(e) if e.kind() != io::ErrorKind::NotFound => left.push(format!("{name} ({e})")),
            _ => {}
        }
    }
    for name in RECORD_TREES {
        let name = OsStr::new(name);
        let gone = match directory.kind_of(name) {
            Ok(EntryKind::Directory) => directory.remove_tree(name, &|| false, &mut || {}),
            Ok(_) => Err(io::Error::other("not a directory")),
            Err(e) => Err(e),
        };
        match gone {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                left.push(format!("{} ({e})", name.display()));
            }
            _ => {}
        }
    }
    if left.is_empty() {
        Ok(())
    } else {
        Err(refused(left.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{experiments_on, set};

    #[test]
    fn a_profile_with_experiments_on_is_refused() {
        let on = |text: &str| experiments_on(text.as_bytes());
        assert_eq!(
            on(r#"{"browser": {"enabled_labs_experiments": []}}"#),
            Some(false)
        );
        assert_eq!(on(r#"{"browser": {}}"#), Some(false));
        assert_eq!(on("{}"), Some(false));
        assert_eq!(
            on(r#"{"browser": {"enabled_labs_experiments": ["a@1"]}}"#),
            Some(true)
        );
        assert_eq!(
            on(r#"{"browser": {"enabled_labs_experiments": "a"}}"#),
            Some(true)
        );
        assert_eq!(on("[]"), None);
        assert_eq!(on("not json"), None);
    }

    #[test]
    fn the_preferences_are_set_and_the_rest_stays() {
        let Value::Object(before) = json!({
            "safebrowsing": {"enabled": true, "enhanced": false},
            "credentials_enable_service": true,
            "autofill": {"profile_enabled": true, "other": 1},
            "profile": "not an object",
            "kept": {"x": [1, 2]},
        }) else {
            unreachable!()
        };
        let after = Value::Object(set(before).unwrap());
        assert_eq!(
            after,
            json!({
                "safebrowsing": {"enabled": false, "enhanced": false},
                "credentials_enable_service": false,
                "credentials_enable_autosignin": false,
                "autofill": {"profile_enabled": false, "credit_card_enabled": false, "other": 1},
                "profile": {"password_manager_leak_detection": false},
                "kept": {"x": [1, 2]},
                "history": {"saving_disabled": true},
            })
        );
        let Value::Object(done) = after else {
            unreachable!()
        };
        assert!(set(done).is_none());
        assert!(set(Map::new()).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_records_regular_files_go() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-profile-records-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let profile = dir.join("profile");
        assert_eq!(super::forget_records(&profile), Ok(()));
        let default = oso_platform::privacy::PrivateDir::open(profile.join("Default")).unwrap();
        let default = default.path();
        let outside = dir.join("outside");
        fs::write(&outside, "kept").unwrap();
        for name in [
            "History",
            "History-journal",
            "Visited Links",
            "Cookies",
            "History 2",
        ] {
            fs::write(default.join(name), "x").unwrap();
        }
        symlink(&outside, default.join("Favicons")).unwrap();
        fs::create_dir(default.join("Top Sites")).unwrap();
        let refused = super::forget_records(&profile).unwrap_err();
        assert!(refused.contains("Favicons (") && refused.contains("Top Sites ("));
        assert!(!refused.contains("History"));
        for gone in ["History", "History-journal", "Visited Links"] {
            assert!(!default.join(gone).exists(), "{gone}");
        }
        for kept in ["Cookies", "History 2", "Top Sites"] {
            assert!(default.join(kept).exists(), "{kept}");
        }
        assert!(fs::symlink_metadata(default.join("Favicons")).is_ok());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "kept");
        fs::remove_file(default.join("Favicons")).unwrap();
        fs::remove_dir(default.join("Top Sites")).unwrap();
        assert_eq!(super::forget_records(&profile), Ok(()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_shared_database_goes_whole_and_never_through_a_link() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-profile-trees-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let profile = dir.join("profile");
        assert_eq!(super::forget_records(&profile), Ok(()));
        let default = oso_platform::privacy::PrivateDir::open(profile.join("Default")).unwrap();
        let default = default.path().to_path_buf();
        let tree = default.join("shared_proto_db");
        let outside = dir.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("kept"), "kept").unwrap();
        fs::create_dir_all(tree.join("metadata")).unwrap();
        fs::write(tree.join("000003.log"), "download row").unwrap();
        fs::write(tree.join("metadata/CURRENT"), "x").unwrap();
        // A link inside goes as a link; what it leads to stays.
        symlink(&outside, tree.join("elsewhere")).unwrap();
        fs::create_dir(default.join("shared_proto_db 2")).unwrap();
        assert_eq!(super::forget_records(&profile), Ok(()));
        assert!(fs::symlink_metadata(&tree).is_err());
        assert!(default.join("shared_proto_db 2").exists());
        assert_eq!(fs::read_to_string(outside.join("kept")).unwrap(), "kept");
        // A link or a file at its name is left, and refused.
        symlink(&outside, &tree).unwrap();
        let refused = super::forget_records(&profile).unwrap_err();
        assert!(
            refused.contains("shared_proto_db (not a directory)"),
            "{refused}"
        );
        assert!(fs::symlink_metadata(&tree).is_ok());
        assert_eq!(fs::read_to_string(outside.join("kept")).unwrap(), "kept");
        fs::remove_file(&tree).unwrap();
        fs::write(&tree, "x").unwrap();
        assert!(super::forget_records(&profile).is_err());
        assert!(tree.exists());
        fs::remove_file(&tree).unwrap();
        assert_eq!(super::forget_records(&profile), Ok(()));
        let _ = fs::remove_dir_all(&dir);
    }
}
