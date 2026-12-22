//! An unpacked extension's `manifest.json` (ADR 0206, step B5): its version, the pages oso can
//! open of it (its popup and its settings), the permissions it asks for, the `key` oso adds
//! so that the unpacked copy keeps the package's ID, and its declarative rulesets, some of which
//! `rulesets` leaves out (B5c). The file comes from a verified package, but is still read with
//! bounds: at most [`MOST_MANIFEST`] bytes, and only paths of plain characters become pages.
//!
//! Must not depend on: `crx`, `store` or `answer`; it reads and writes one file.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::Path;

use serde_json::Value;

use super::Version;

/// The most bytes of a manifest read.
const MOST_MANIFEST: u64 = 1 << 20;
/// What `<all_urls>` becomes: every web page, and no file.
const WEB: &str = "*://*/*";
/// The most bytes of a page's path.
const MOST_PATH: usize = 256;
/// The most permissions read, and the most characters of each told.
const MOST_PERMISSIONS: usize = 4096;
const MOST_PERMISSION: usize = 128;

/// Beside a service worker ([`Manifest::run_first`]): oso's script, the extension's own worker,
/// and the entry that loads both until it takes the worker's name, with its text.
const FIRST: &str = "oso-first.js";
const THEIRS: &str = "oso-theirs.js";
const ENTRY: &str = "oso-entry.js";
const ENTRY_TEXT: &str = "import \"./oso-first.js\";\nimport \"./oso-theirs.js\";\n";

/// A manifest, read.
#[derive(Debug)]
pub(super) struct Manifest(Value);

/// A page of an extension that oso can open: what the person picks it by, and its path in the
/// extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// `popup` or `settings`.
    pub label: &'static str,
    /// Its path inside the extension, without a leading `/`.
    pub path: String,
}

impl Manifest {
    /// Reads `manifest.json` in `dir`.
    ///
    /// # Errors
    ///
    /// Why it cannot be read, in words for the person.
    pub(super) fn read(dir: &Path) -> Result<Self, String> {
        let file = fs::File::open(dir.join("manifest.json"))
            .map_err(|e| format!("its manifest cannot be read: {e}"))?;
        let mut bytes = Vec::new();
        file.take(MOST_MANIFEST + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("its manifest cannot be read: {e}"))?;
        if bytes.len() as u64 > MOST_MANIFEST {
            return Err("its manifest is too large".to_owned());
        }
        // A byte order mark, which Chromium allows.
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        match serde_json::from_slice(text) {
            Ok(value @ Value::Object(_)) => Ok(Self(value)),
            _ => Err("its manifest is not a JSON object".to_owned()),
        }
    }

    /// Its version, if it has one in the form oso reads.
    pub(super) fn version(&self) -> Option<Version> {
        self.0.get("version")?.as_str().and_then(Version::parse)
    }

    /// The pages oso can open: the popup of its toolbar button, and its settings, each if its
    /// path is plain.
    pub(super) fn pages(&self) -> Vec<Page> {
        let popup = ["action", "browser_action"]
            .iter()
            .find_map(|button| self.0.get(button)?.get("default_popup")?.as_str());
        let settings = (self.0.get("options_ui"))
            .and_then(|ui| ui.get("page")?.as_str())
            .or_else(|| self.0.get("options_page")?.as_str());
        [("popup", popup), ("settings", settings)]
            .into_iter()
            .filter_map(|(label, path)| {
                let path = plain_path(path?)?;
                Some(Page { label, path })
            })
            .collect()
    }

    /// What it asks to reach, each shown escaped and cut, at most [`MOST_PERMISSIONS`]: its
    /// permissions and hosts, those it may ask for later, the pages its scripts run in, and who
    /// may message it.
    pub(super) fn permissions(&self) -> BTreeSet<String> {
        let lists = [
            "permissions",
            "host_permissions",
            "optional_permissions",
            "optional_host_permissions",
        ]
        .iter()
        .filter_map(|name| self.0.get(name));
        let scripts = (self.0.get("content_scripts").and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(|script| script.get("matches"));
        let connectable = (self.0.get("externally_connectable").into_iter())
            .flat_map(|outside| ["matches", "ids"].map(|name| outside.get(name)))
            .flatten();
        lists
            .chain(scripts)
            .chain(connectable)
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(Value::as_str)
            .take(MOST_PERMISSIONS)
            .map(|permission| {
                let cut: String = permission.chars().take(MOST_PERMISSION).collect();
                cut.escape_debug().to_string()
            })
            .collect()
    }

    /// Takes files out of what it may reach (B5b): `<all_urls>` becomes `*://*/*`, which is
    /// `http:` and `https:`, and a pattern of `file:` goes, in its permissions and hosts, those
    /// it may ask for later and the pages its scripts run in. Chromium gives an extension
    /// loaded unpacked access to files, kept in a preference oso cannot set, so an extension
    /// with `<all_urls>` could read any file from its service worker.
    pub(super) fn confine_hosts(&mut self) {
        let confine = |patterns: &mut Value| {
            let Some(patterns) = patterns.as_array_mut() else {
                return;
            };
            let mut confined: Vec<Value> = Vec::with_capacity(patterns.len());
            for pattern in patterns.drain(..) {
                let pattern = match pattern.as_str() {
                    Some("<all_urls>") => Value::String(WEB.to_owned()),
                    Some(text)
                        if text
                            .get(..5)
                            .is_some_and(|s| s.eq_ignore_ascii_case("file:")) =>
                    {
                        continue;
                    }
                    _ => pattern,
                };
                if !confined.contains(&pattern) {
                    confined.push(pattern);
                }
            }
            *patterns = confined;
        };
        let Value::Object(fields) = &mut self.0 else {
            return;
        };
        for name in [
            "permissions",
            "host_permissions",
            "optional_permissions",
            "optional_host_permissions",
        ] {
            if let Some(patterns) = fields.get_mut(name) {
                confine(patterns);
            }
        }
        if let Some(Value::Array(scripts)) = fields.get_mut("content_scripts") {
            for script in scripts {
                if let Some(matches) = script.get_mut("matches") {
                    confine(matches);
                }
            }
        }
    }

    /// The IDs of its declarative rulesets (`declarative_net_request.rule_resources`), in
    /// order, with whether each is enabled: none if it declares none, and `None` if they are
    /// not in the form Chromium reads (a list of objects, each with an ID of its own and
    /// `enabled` true or false).
    pub(super) fn rulesets(&self) -> Option<Vec<(String, bool)>> {
        let Some(rules) = self.0.get("declarative_net_request") else {
            return Some(Vec::new());
        };
        let Some(rulesets) = rules.as_object()?.get("rule_resources") else {
            return Some(Vec::new());
        };
        let mut out: Vec<(String, bool)> = Vec::new();
        for ruleset in rulesets.as_array()? {
            let id = ruleset.get("id")?.as_str()?;
            let enabled = ruleset.get("enabled")?.as_bool()?;
            if out.iter().any(|(seen, _)| seen == id) {
                return None;
            }
            out.push((id.to_owned(), enabled));
        }
        Some(out)
    }

    /// Keeps only the declarative rulesets whose IDs `keep` holds (B5c).
    pub(super) fn keep_rulesets(&mut self, keep: &BTreeSet<&str>) {
        let rulesets = (self.0.get_mut("declarative_net_request"))
            .and_then(|rules| rules.get_mut("rule_resources"))
            .and_then(Value::as_array_mut);
        if let Some(rulesets) = rulesets {
            rulesets.retain(|ruleset| {
                (ruleset.get("id").and_then(Value::as_str)).is_some_and(|id| keep.contains(id))
            });
        }
    }

    /// Whether it names a `key` already: a package from the store never does.
    pub(super) fn has_key(&self) -> bool {
        self.0.get("key").is_some()
    }

    /// Whether the `key` it names is `key` (base64): `None` if it names none. The person's own
    /// extension may name its developer key, to keep its ID where it is loaded unpacked
    /// elsewhere (ADR 0311), but no other.
    pub(super) fn names_key(&self, key: &str) -> Option<bool> {
        let named = self.0.get("key")?;
        Some(named.as_str() == Some(key))
    }

    /// Takes native messaging out of what it may ask for (ADR 0311): `nativeMessaging` goes from
    /// its permissions and those it may ask for later. oso names no host for it anyway; only
    /// 1Password's has a manifest (B5b-2).
    pub(super) fn leave_out_native_messaging(&mut self) {
        let Value::Object(fields) = &mut self.0 else {
            return;
        };
        for name in ["permissions", "optional_permissions"] {
            if let Some(Value::Array(permissions)) = fields.get_mut(name) {
                permissions.retain(|permission| permission.as_str() != Some("nativeMessaging"));
            }
        }
    }

    /// Has its service worker run `script`, oso's own, before its own code: that file, as it is,
    /// is renamed beside itself, and its name taken by an entry that loads `script`, then it. The
    /// worker keeps its path, as Chromium keeps an extension's worker by the extension's version:
    /// one registered under another path would not start.
    ///
    /// # Errors
    ///
    /// Why it could not, in words for the person; the worker is then as it was.
    pub(super) fn run_first(&self, dir: &Path, script: &str) -> Result<(), String> {
        let worker = (self.0.get("background"))
            .filter(|background| background.get("type").and_then(Value::as_str) == Some("module"))
            .and_then(|background| plain_path(background.get("service_worker")?.as_str()?))
            .ok_or("its manifest names no service worker that is a module")?;
        let worker = dir.join(worker);
        let written = (|| {
            for (name, text) in [(FIRST, script), (ENTRY, ENTRY_TEXT)] {
                fs::File::create_new(worker.with_file_name(name))?.write_all(text.as_bytes())?;
            }
            // A hard link fails where the name is taken, as a rename would not; the entry's
            // rename then takes the worker's name in one step, so it is never missing.
            fs::hard_link(&worker, worker.with_file_name(THEIRS))?;
            fs::rename(worker.with_file_name(ENTRY), &worker)
        })();
        written.map_err(|e: io::Error| format!("oso's script could not be put before it: {e}"))
    }

    /// Writes it to `manifest.json` in `dir` with `key` (base64), in place of the file there.
    ///
    /// # Errors
    ///
    /// Why it could not, in words for the person.
    pub(super) fn write_with_key(mut self, dir: &Path, key: &str) -> Result<(), String> {
        if let Value::Object(fields) = &mut self.0 {
            fields.insert("key".to_owned(), Value::String(key.to_owned()));
        }
        let bytes = serde_json::to_vec(&self.0).map_err(|e| e.to_string())?;
        let written = dir.join("manifest.json.oso");
        fs::write(&written, bytes)
            .and_then(|()| fs::rename(&written, dir.join("manifest.json")))
            .map_err(|e| format!("its manifest could not be written: {e}"))
    }
}

/// `path` as a page's path, without a leading `/`, if it is plain: letters, digits, `-`, `_`,
/// `.` and `/`, no `..`, and short.
fn plain_path(path: &str) -> Option<String> {
    let path = path.strip_prefix('/').unwrap_or(path);
    let plain = !path.is_empty()
        && path.len() <= MOST_PATH
        && !path.contains("..")
        && !path.contains("//")
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
    plain.then(|| path.to_owned())
}

/// `bytes` in standard base64, with padding, as `manifest.json`'s `key` holds a key.
pub(super) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> shift) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Manifest, Page, base64};
    use crate::extensions::testing::Scratch;

    /// A scratch directory holding `manifest` as `manifest.json`.
    fn dir(manifest: &str) -> Scratch {
        let scratch = Scratch::new("extmanifest");
        fs::write(scratch.path().join("manifest.json"), manifest).unwrap();
        scratch
    }

    #[test]
    fn an_own_extension_keeps_its_developer_key_alone_and_no_native_messaging() {
        let scratch = dir(
            "{\"version\":\"1\",\"key\":\"QUJD\",\"permissions\":[\"storage\",\"nativeMessaging\"],\"optional_permissions\":[\"nativeMessaging\",\"tabs\"]}",
        );
        let mut manifest = Manifest::read(scratch.path()).unwrap();
        assert_eq!(manifest.names_key("QUJD"), Some(true));
        assert_eq!(manifest.names_key("QUJE"), Some(false));
        manifest.leave_out_native_messaging();
        manifest.write_with_key(scratch.path(), "QUJD").unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&fs::read(scratch.path().join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(written["permissions"], serde_json::json!(["storage"]));
        assert_eq!(written["optional_permissions"], serde_json::json!(["tabs"]));
        let none = dir("{\"version\":\"1\"}");
        assert_eq!(Manifest::read(none.path()).unwrap().names_key("QUJD"), None);
        let number = dir("{\"version\":\"1\",\"key\":7}");
        assert_eq!(
            Manifest::read(number.path()).unwrap().names_key("QUJD"),
            Some(false)
        );
    }

    #[test]
    fn base64_is_the_standard_one() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn a_manifest_gives_its_version_pages_and_permissions_and_takes_a_key() {
        let scratch = dir(
            "\u{feff}{\"version\":\"1.2.3\",\"action\":{\"default_popup\":\"popup/index.html\"},\"options_ui\":{\"page\":\"/dash.html\"},\"permissions\":[\"storage\",\"tabs\"],\"host_permissions\":[\"<all_urls>\"],\"optional_permissions\":[\"x\"],\"content_scripts\":[{\"matches\":[\"https://a/*\"]}],\"externally_connectable\":{\"ids\":[\"*\"]}}",
        );
        let dir = scratch.path();
        let manifest = Manifest::read(dir).unwrap();
        assert_eq!(manifest.version().unwrap().to_string(), "1.2.3");
        assert_eq!(
            manifest.pages(),
            [
                Page {
                    label: "popup",
                    path: "popup/index.html".into()
                },
                Page {
                    label: "settings",
                    path: "dash.html".into()
                },
            ]
        );
        assert_eq!(
            manifest.permissions().into_iter().collect::<Vec<_>>(),
            ["*", "<all_urls>", "https://a/*", "storage", "tabs", "x"]
        );
        assert!(!manifest.has_key());
        manifest.write_with_key(dir, "QUJD").unwrap();
        let again = Manifest::read(dir).unwrap();
        assert!(again.has_key());
        assert_eq!(again.version().unwrap().to_string(), "1.2.3");
    }

    #[test]
    fn files_leave_what_it_may_reach_and_the_web_stays() {
        let scratch = dir(
            "{\"permissions\":[\"tabs\",\"<all_urls>\"],\"host_permissions\":[\"<all_urls>\",\"file:///*\",\"*://*/*\"],\"content_scripts\":[{\"matches\":[\"FILE:///x/*\",\"https://a/*\"]}],\"web_accessible_resources\":[{\"matches\":[\"<all_urls>\"]}]}",
        );
        let mut manifest = Manifest::read(scratch.path()).unwrap();
        manifest.confine_hosts();
        let value = &manifest.0;
        assert_eq!(value["permissions"], serde_json::json!(["tabs", "*://*/*"]));
        assert_eq!(value["host_permissions"], serde_json::json!(["*://*/*"]));
        assert_eq!(
            value["content_scripts"][0]["matches"],
            serde_json::json!(["https://a/*"])
        );
        // Which pages may load its resources is not what it may reach.
        assert_eq!(
            value["web_accessible_resources"][0]["matches"],
            serde_json::json!(["<all_urls>"])
        );
    }

    #[test]
    fn rulesets_are_read_strictly_and_kept_by_id() {
        let scratch = dir(
            "{\"declarative_net_request\":{\"rule_resources\":[{\"id\":\"a\",\"enabled\":true,\"path\":\"/a.json\"},{\"id\":\"b\",\"enabled\":false,\"path\":\"/b.json\"},{\"id\":\"e\",\"enabled\":true,\"path\":\"/e.json\"}]},\"permissions\":[\"declarativeNetRequest\"]}",
        );
        let mut manifest = Manifest::read(scratch.path()).unwrap();
        assert_eq!(
            manifest.rulesets().unwrap(),
            [("a".into(), true), ("b".into(), false), ("e".into(), true)]
        );
        manifest.keep_rulesets(&["a", "e"].into());
        assert_eq!(
            manifest.0["declarative_net_request"]["rule_resources"],
            serde_json::json!([
                {"id": "a", "enabled": true, "path": "/a.json"},
                {"id": "e", "enabled": true, "path": "/e.json"},
            ])
        );
        assert_eq!(
            manifest.0["permissions"],
            serde_json::json!(["declarativeNetRequest"])
        );
        let read = |text: &str| {
            fs::write(scratch.path().join("manifest.json"), text).unwrap();
            Manifest::read(scratch.path()).unwrap().rulesets()
        };
        assert_eq!(read("{\"version\":\"1\"}"), Some(Vec::new()));
        assert_eq!(read("{\"declarative_net_request\":{}}"), Some(Vec::new()));
        for odd in [
            "{\"declarative_net_request\":[]}",
            "{\"declarative_net_request\":{\"rule_resources\":{}}}",
            "{\"declarative_net_request\":{\"rule_resources\":[{\"id\":\"a\",\"path\":\"/a.json\"}]}}",
            "{\"declarative_net_request\":{\"rule_resources\":[{\"id\":\"a\",\"enabled\":\"true\"}]}}",
            "{\"declarative_net_request\":{\"rule_resources\":[{\"id\":1,\"enabled\":true}]}}",
            "{\"declarative_net_request\":{\"rule_resources\":[{\"id\":\"a\",\"enabled\":true},{\"id\":\"a\",\"enabled\":false}]}}",
        ] {
            assert_eq!(read(odd), None, "{odd}");
        }
    }

    #[test]
    fn pages_with_odd_paths_are_left_out_and_a_non_object_is_refused() {
        let scratch =
            dir("{\"action\":{\"default_popup\":\"../x.html\"},\"options_page\":\"a b.html\"}");
        let dir = scratch.path();
        assert!(Manifest::read(dir).unwrap().pages().is_empty());
        fs::write(dir.join("manifest.json"), "[1]").unwrap();
        assert!(Manifest::read(dir).is_err());
        fs::write(dir.join("manifest.json"), "{").unwrap();
        assert!(Manifest::read(dir).is_err());
    }

    #[test]
    fn a_script_of_oso_s_runs_before_a_module_worker_which_keeps_its_path() {
        let manifest = r#"{"background": {"service_worker": "background/b.js", "type": "module"}}"#;
        let scratch = dir(manifest);
        let beside = |name: &str| scratch.path().join("background").join(name);
        fs::create_dir(scratch.path().join("background")).unwrap();
        fs::write(beside("b.js"), "theirs();").unwrap();
        let read = Manifest::read(scratch.path()).unwrap();
        read.run_first(scratch.path(), "first();").unwrap();
        let text = |name: &str| fs::read_to_string(beside(name)).unwrap();
        assert_eq!(
            text("b.js"),
            "import \"./oso-first.js\";\nimport \"./oso-theirs.js\";\n"
        );
        assert_eq!(text("oso-first.js"), "first();");
        assert_eq!(text("oso-theirs.js"), "theirs();");
        assert_eq!(
            fs::read_dir(scratch.path().join("background"))
                .unwrap()
                .count(),
            3
        );
    }

    #[test]
    fn a_worker_oso_cannot_put_a_script_before_is_left_as_it_is() {
        for background in [
            r#"{"service_worker": "b.js"}"#,
            r#"{"service_worker": "../b.js", "type": "module"}"#,
            r#"{"service_worker": "gone.js", "type": "module"}"#,
            r#"{"scripts": ["b.js"], "type": "module"}"#,
        ] {
            let scratch = dir(&format!(r#"{{"background": {background}}}"#));
            let read = Manifest::read(scratch.path()).unwrap();
            assert!(read.run_first(scratch.path(), "").is_err(), "{background}");
        }
        // Files of the extension's own with oso's names are not written over.
        for name in ["oso-first.js", "oso-theirs.js", "oso-entry.js"] {
            let scratch = dir(r#"{"background": {"service_worker": "b.js", "type": "module"}}"#);
            fs::write(scratch.path().join("b.js"), "worker").unwrap();
            fs::write(scratch.path().join(name), "taken").unwrap();
            let read = Manifest::read(scratch.path()).unwrap();
            assert!(read.run_first(scratch.path(), "").is_err());
            let text = |name: &str| fs::read_to_string(scratch.path().join(name)).unwrap();
            assert_eq!(text("b.js"), "worker");
            assert_eq!(text(name), "taken");
        }
    }
}
