//! What oso makes sure of in the browser's profile before CEF reads it (ADR 0206, B4d), on the
//! loading thread: Chromium's experiments are not on, CEF's password manager and autofill are
//! off, as 1Password is the person's only store (Q3), and so is Safe Browsing, whose list
//! updates reach Google on their own (ADR 0206, "What CEF reaches on its own"). A file of the
//! profile's that cannot be read keeps the browser off, and says why; it is never replaced.
//!
//! Must not depend on: the UI thread, CEF or how a frame is drawn; this reads and writes files.
//!
//! - `Local State` that lists any `browser.enabled_labs_experiments`, as `about:flags` writes
//!   them, keeps the browser off: CEF may make them switches of its own command line, which
//!   oso's list of switches would not see.
//! - `Default/Preferences`, the profile's own, which Chromium keeps in the `Default` directory
//!   under CEF's cache path, gets [`OFF`] as false at each start, written whole through a `.part` only
//!   when one is not false already; a new profile gets a file of them alone.

use std::path::Path;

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

/// Turns [`OFF`] off in the profile's `Default/Preferences`, writing it only if one was not
/// off. Refuses a `Preferences` that cannot be read or is no JSON object, which it leaves as it
/// is.
pub(super) fn credentials_off(profile: &Path) -> Result<(), String> {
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
    let Some(after) = turned_off(before) else {
        return Ok(());
    };
    let directory = PrivateDir::open(profile).map_err(|e| e.to_string())?;
    let text = Value::Object(after).to_string();
    crate::sessions::record::replace_file(&directory, "Preferences", "Preferences.part", &text)
        .map_err(|e| format!("the browser's Preferences could not be written: {e}"))
}

/// `preferences` with each of [`OFF`] false, or `None` if they all were already. A path whose
/// way holds something other than an object gets an object in its place.
fn turned_off(mut preferences: Map<String, Value>) -> Option<Map<String, Value>> {
    let mut changed = false;
    for path in OFF {
        let mut at = &mut preferences;
        let mut names = path.split('.').peekable();
        while let Some(name) = names.next() {
            if names.peek().is_none() {
                if at.get(name) != Some(&Value::Bool(false)) {
                    at.insert(name.to_owned(), Value::Bool(false));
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

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{experiments_on, turned_off};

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
    fn safe_browsing_the_password_manager_and_autofill_go_off_and_the_rest_stays() {
        let Value::Object(before) = json!({
            "safebrowsing": {"enabled": true, "enhanced": false},
            "credentials_enable_service": true,
            "autofill": {"profile_enabled": true, "other": 1},
            "profile": "not an object",
            "kept": {"x": [1, 2]},
        }) else {
            unreachable!()
        };
        let after = Value::Object(turned_off(before).unwrap());
        assert_eq!(
            after,
            json!({
                "safebrowsing": {"enabled": false, "enhanced": false},
                "credentials_enable_service": false,
                "credentials_enable_autosignin": false,
                "autofill": {"profile_enabled": false, "credit_card_enabled": false, "other": 1},
                "profile": {"password_manager_leak_detection": false},
                "kept": {"x": [1, 2]},
            })
        );
        let Value::Object(done) = after else {
            unreachable!()
        };
        assert!(turned_off(done).is_none());
        assert!(turned_off(Map::new()).is_some());
    }
}
