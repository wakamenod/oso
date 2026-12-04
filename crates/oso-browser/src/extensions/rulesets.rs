//! Leaving out the declarative rulesets an extension does not enable (ADR 0206, B5c), in the
//! copy one start unpacked. Chromium indexes every ruleset an unpacked extension declares, at
//! each load, inside `CefInitialize`, and uBlock Origin Lite's 50 lists that are off cost about
//! 130 ms there; they stay on disk, unread, and the extension can no longer turn them on.
//! uBlock Origin Lite checks a ruleset's ID against its own [`DETAILS`], not the manifest, and
//! sends its whole stored choice to Chromium at each start, as Chromium installs an unpacked
//! extension again each time: an ID Chromium does not know there makes it refuse the whole
//! call, and a default list the person turned off would be on again. So that file loses the
//! same entries, and the extension drops such an ID from its stored choice by itself. Both are
//! changed only together, and only when both are as expected; else neither is, and the
//! extension loads all its rulesets, as it would on its own: never fewer filters than it asks
//! for.
//!
//! Must not depend on: `crx`, `store`, `check` or `answer`; it rewrites two files of one copy.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;

use super::manifest::Manifest;

/// uBlock Origin Lite's list of its rulesets, with their names and groups, by ID.
const DETAILS: &str = "rulesets/ruleset-details.json";
/// The most bytes of it read; uBlock Origin Lite's is about 26 KiB.
const MOST_DETAILS: u64 = 1 << 20;

/// Leaves out of `manifest`, read from `dir`, the rulesets it does not enable, and their
/// entries out of `dir`'s [`DETAILS`], which it writes: how many it left out. It leaves out
/// none, and changes nothing, unless the manifest's rulesets are in the form Chromium reads and
/// [`DETAILS`] is a list of objects naming the same IDs, each once.
pub(super) fn leave_out_disabled(dir: &Path, manifest: &mut Manifest) -> usize {
    let Some(rulesets) = manifest.rulesets() else {
        return 0;
    };
    let keep: BTreeSet<&str> = (rulesets.iter())
        .filter(|(_, enabled)| *enabled)
        .map(|(id, _)| id.as_str())
        .collect();
    if keep.len() == rulesets.len() {
        return 0;
    }
    let declared: BTreeSet<&str> = rulesets.iter().map(|(id, _)| id.as_str()).collect();
    let Some(details) = kept_details(dir, &declared, &keep) else {
        return 0;
    };
    let path = dir.join(DETAILS);
    let written = path.with_extension("json.oso");
    if fs::write(&written, details)
        .and_then(|()| fs::rename(&written, &path))
        .is_err()
    {
        let _ = fs::remove_file(&written);
        return 0;
    }
    manifest.keep_rulesets(&keep);
    rulesets.len() - keep.len()
}

/// `dir`'s [`DETAILS`] with only the entries `keep` names, if it names exactly the IDs
/// `declared` holds, each once.
fn kept_details(dir: &Path, declared: &BTreeSet<&str>, keep: &BTreeSet<&str>) -> Option<Vec<u8>> {
    let file = fs::File::open(dir.join(DETAILS)).ok()?;
    let mut bytes = Vec::new();
    file.take(MOST_DETAILS + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MOST_DETAILS {
        return None;
    }
    let Value::Array(entries) = serde_json::from_slice(&bytes).ok()? else {
        return None;
    };
    let id = |entry: &Value| entry.get("id").and_then(Value::as_str).map(str::to_owned);
    let ids: Vec<String> = entries.iter().map(id).collect::<Option<_>>()?;
    let listed: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    if listed.len() != ids.len() || listed != *declared {
        return None;
    }
    let kept: Vec<&Value> = (entries.iter().zip(&ids))
        .filter(|(_, id)| keep.contains(id.as_str()))
        .map(|(entry, _)| entry)
        .collect();
    serde_json::to_vec(&kept).ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::{DETAILS, MOST_DETAILS, leave_out_disabled};
    use crate::extensions::manifest::Manifest;
    use crate::extensions::testing::Scratch;

    /// A manifest declaring `a` and `c` enabled, `b` not.
    const MANIFEST: &str = r#"{"version":"1","declarative_net_request":{"rule_resources":[
        {"id":"a","enabled":true,"path":"/rulesets/main/a.json"},
        {"id":"b","enabled":false,"path":"/rulesets/main/b.json"},
        {"id":"c","enabled":true,"path":"/rulesets/main/c.json"}]}}"#;

    /// A scratch copy holding `manifest` and, if given, `details`.
    fn copy(manifest: &str, details: Option<&str>) -> Scratch {
        let scratch = Scratch::new("extrulesets");
        fs::write(scratch.path().join("manifest.json"), manifest).unwrap();
        if let Some(details) = details {
            fs::create_dir(scratch.path().join("rulesets")).unwrap();
            fs::write(scratch.path().join(DETAILS), details).unwrap();
        }
        scratch
    }

    fn ids(manifest: &Manifest) -> Vec<String> {
        let rulesets = manifest.rulesets().unwrap();
        rulesets.into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn the_rulesets_off_leave_both_files() {
        let details = json!([
            {"id": "a", "name": "A", "group": "default", "enabled": true, "rules": {"total": 2}},
            {"id": "b", "name": "B", "group": "regions", "lang": "ja", "enabled": false},
            {"id": "c", "name": "C", "enabled": true, "filters": {"total": 3.5}},
        ]);
        let scratch = copy(MANIFEST, Some(&details.to_string()));
        let mut manifest = Manifest::read(scratch.path()).unwrap();
        assert_eq!(leave_out_disabled(scratch.path(), &mut manifest), 1);
        assert_eq!(ids(&manifest), ["a", "c"]);
        let written: Value =
            serde_json::from_slice(&fs::read(scratch.path().join(DETAILS)).unwrap()).unwrap();
        // Each entry kept as it was.
        assert_eq!(written, json!([details[0], details[2]]));
        assert!(
            !scratch
                .path()
                .join("rulesets/ruleset-details.json.oso")
                .exists()
        );
    }

    #[test]
    fn nothing_changes_unless_both_are_as_expected() {
        let entry = |id: &str| json!({"id": id, "name": id});
        let odd = [
            None,
            Some("not json".to_owned()),
            Some("{}".to_owned()),
            Some(json!([entry("a"), entry("b")]).to_string()),
            Some(json!([entry("a"), entry("b"), entry("c"), entry("d")]).to_string()),
            Some(json!([entry("a"), entry("b"), entry("c"), entry("c")]).to_string()),
            Some(json!([entry("a"), entry("b"), entry("c"), {"name": "x"}]).to_string()),
            Some(json!([entry("a"), entry("b"), {"id": 3}]).to_string()),
            Some(json!([entry("a"), entry("b"), entry("c"), 4]).to_string()),
            Some(format!(
                "[{}]",
                " ".repeat(usize::try_from(MOST_DETAILS).unwrap())
            )),
        ];
        for details in odd {
            let scratch = copy(MANIFEST, details.as_deref());
            let mut manifest = Manifest::read(scratch.path()).unwrap();
            assert_eq!(leave_out_disabled(scratch.path(), &mut manifest), 0);
            assert_eq!(ids(&manifest), ["a", "b", "c"]);
            if let Some(details) = details {
                assert_eq!(
                    fs::read_to_string(scratch.path().join(DETAILS)).unwrap(),
                    details
                );
            }
        }
        // A manifest whose rulesets Chromium would not read, with the details as expected.
        let details = json!([entry("a"), entry("b")]).to_string();
        let scratch = copy(
            r#"{"declarative_net_request":{"rule_resources":[{"id":"a","enabled":true},{"id":"b"}]}}"#,
            Some(&details),
        );
        let mut manifest = Manifest::read(scratch.path()).unwrap();
        assert_eq!(leave_out_disabled(scratch.path(), &mut manifest), 0);
        assert_eq!(
            fs::read_to_string(scratch.path().join(DETAILS)).unwrap(),
            details
        );
    }

    #[test]
    fn with_every_ruleset_on_or_none_nothing_is_written() {
        for manifest in [
            r#"{"declarative_net_request":{"rule_resources":[{"id":"a","enabled":true}]}}"#,
            r#"{"version":"1"}"#,
        ] {
            // Details that would be refused, so that a write would show.
            let scratch = copy(manifest, Some("[]"));
            let mut read = Manifest::read(scratch.path()).unwrap();
            assert_eq!(leave_out_disabled(scratch.path(), &mut read), 0);
            assert_eq!(
                fs::read_to_string(scratch.path().join(DETAILS)).unwrap(),
                "[]"
            );
        }
    }
}
