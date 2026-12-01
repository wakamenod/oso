//! The one native messaging host oso lets CEF start (ADR 0206, "Extensions", B5b): 1Password's
//! browser helper, which joins the 1Password extension to the desktop app. Chromium starts a
//! host itself, outside `oso-platform::process`, from a manifest in the profile's
//! `NativeMessagingHosts/`; oso writes that manifest before each start of CEF only while
//! `[browser] extensions` lists 1Password and the helper in `/Applications/1Password.app` is
//! signed by 1Password's team as that helper, names only the 1Password extension as the
//! origin that may start it, and keeps nothing else in that directory.
//!
//! Must not depend on: `crx`, `store` or `check`; this writes one file of the profile's.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;

use oso_platform::privacy::PrivateDir;
use serde_json::json;

use super::{EXTENSIONS, ONE_PASSWORD};

/// The host's name, which the extension asks for, and its manifest's file name.
const NAME: &str = "com.1password.1password";
/// The host, inside the desktop app.
const HOST: &str = "/Applications/1Password.app/Contents/Library/LoginItems/1Password Browser Helper.app/Contents/MacOS/1Password-BrowserSupport";
/// 1Password's team, which must have signed it.
const TEAM: &str = "2BUA8C4S2C";
/// The program it must be signed as.
const IDENTIFIER: &str = "com.1password.browser-support";
/// The directory of the profile's hosts' manifests.
const DIRECTORY: &str = "NativeMessagingHosts";

/// Writes, before a start of CEF, the profile's native messaging manifests: 1Password's alone,
/// while `names` lists 1Password and its helper is signed as it must be, and none otherwise;
/// anything else in the directory is removed. Gives what to tell the person.
#[must_use]
pub fn native_hosts(profile: &Path, names: &[String]) -> Vec<String> {
    native_hosts_with(profile, names, &|path| {
        oso_platform::signature::check_signed_by_team(path, TEAM, IDENTIFIER)
            .map_err(|e| e.to_string())
    })
}

/// [`native_hosts`], with `signed` judging the helper.
fn native_hosts_with(
    profile: &Path,
    names: &[String],
    signed: &dyn Fn(&Path) -> Result<(), String>,
) -> Vec<String> {
    let mut said = Vec::new();
    let directory = profile.join(DIRECTORY);
    let wanted = names.iter().any(|name| name == ONE_PASSWORD);
    let file = format!("{NAME}.json");
    // What is there, oso's or not, goes unless it is the manifest oso keeps.
    if let Ok(list) = fs::read_dir(&directory) {
        for item in list.flatten() {
            let name = item.file_name();
            if wanted && name.to_str() == Some(&file) {
                continue;
            }
            let removed = if item.file_type().is_ok_and(|t| t.is_dir()) {
                fs::remove_dir_all(item.path())
            } else {
                fs::remove_file(item.path())
            };
            let shown = name.to_string_lossy().escape_debug().to_string();
            match removed {
                Ok(()) if name.to_str() == Some(&file) => {}
                Ok(()) => said.push(format!(
                    "removed {shown} from the profile's native messaging hosts, which oso did not write"
                )),
                Err(e) => said.push(format!("{shown} could not be removed from the profile's native messaging hosts: {e}")),
            }
        }
    }
    if !wanted {
        return said;
    }
    if let Err(why) = signed(Path::new(HOST)) {
        let _ = fs::remove_file(directory.join(&file));
        said.push(format!(
            "1Password works without its desktop app: its browser helper is not one oso lets start ({why})"
        ));
        return said;
    }
    if let Err(e) = write(&directory, &file) {
        said.push(format!("1Password's host could not be named: {e}"));
    }
    said
}

/// Writes 1Password's manifest as `file` in `directory`, private, whole through a `.part`.
fn write(directory: &Path, file: &str) -> std::io::Result<()> {
    let directory = PrivateDir::open(directory)?;
    let id = EXTENSIONS
        .iter()
        .find(|extension| extension.name == ONE_PASSWORD)
        .map_or("", |extension| extension.id);
    let manifest = json!({
        "name": NAME,
        "description": "1Password BrowserSupport",
        "path": HOST,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{id}/")],
    });
    let part = directory.path().join(format!("{file}.part"));
    let _ = fs::remove_file(&part);
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)?;
    out.write_all(manifest.to_string().as_bytes())?;
    out.sync_all()?;
    fs::rename(&part, directory.path().join(file))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::Value;

    use super::native_hosts_with;
    use crate::extensions::testing::Scratch;

    const FILE: &str = "NativeMessagingHosts/com.1password.1password.json";

    fn names(listed: &[&str]) -> Vec<String> {
        listed.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn the_manifest_names_the_helper_for_the_extension_alone_while_listed() {
        let profile = Scratch::new("exthost");
        let signed = |_: &std::path::Path| Ok(());
        let said = native_hosts_with(profile.path(), &names(&["1password"]), &signed);
        assert!(said.is_empty(), "{said:?}");
        let text = fs::read_to_string(profile.path().join(FILE)).unwrap();
        let manifest: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest["name"], "com.1password.1password");
        assert_eq!(manifest["type"], "stdio");
        assert!(
            manifest["path"]
                .as_str()
                .unwrap()
                .starts_with("/Applications/1Password.app/")
        );
        assert_eq!(
            manifest["allowed_origins"],
            serde_json::json!(["chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/"])
        );
        // Once it is no longer listed, it goes.
        let said = native_hosts_with(profile.path(), &names(&["ublock-origin-lite"]), &signed);
        assert!(said.is_empty(), "{said:?}");
        assert!(!profile.path().join(FILE).exists());
    }

    #[test]
    fn a_helper_signed_otherwise_is_not_named_and_strangers_go() {
        let profile = Scratch::new("exthost");
        let hosts = profile.path().join("NativeMessagingHosts");
        fs::create_dir_all(&hosts).unwrap();
        fs::write(hosts.join("com.other.host.json"), "{}").unwrap();
        fs::write(profile.path().join(FILE), "{}").unwrap();
        let unsigned = |_: &std::path::Path| Err("it is not signed".to_owned());
        let said = native_hosts_with(profile.path(), &names(&["1password"]), &unsigned);
        assert_eq!(
            said,
            [
                "removed com.other.host.json from the profile's native messaging hosts, which oso did not write",
                "1Password works without its desktop app: its browser helper is not one oso lets start (it is not signed)",
            ]
        );
        assert_eq!(fs::read_dir(&hosts).unwrap().count(), 0);
    }
}
