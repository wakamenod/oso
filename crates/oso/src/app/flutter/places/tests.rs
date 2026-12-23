//! Which file a place in a log opens, against a made-up project, SDK and package cache.
//!
//! Must not depend on: a real SDK, a run or the window.

use std::fs;
use std::path::Path;

use serde_json::json;

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    /// A project with a package in `packages/app`, an SDK and a cache beside it.
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-place-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let scratch = Self(dir);
        for file in [
            "proj/packages/app/lib/main.dart",
            "proj/packages/app/lib/a b.dart",
            "sdk/packages/flutter/lib/src/text.dart",
            "cache/other/lib/other.dart",
            "cache/secret.dart",
        ] {
            scratch.write(file, "");
        }
        scratch
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Writes the configuration in `directory`, whose relative places are `up` from it.
    fn configure(&self, directory: &str, app: &str) {
        let uri = |path: &str| uri::from_path(&self.0.join(path)).unwrap();
        let config = json!({"configVersion": 2, "packages": [
            {"name": "app", "rootUri": app, "packageUri": "lib/"},
            {"name": "flutter", "rootUri": uri("sdk/packages/flutter"), "packageUri": "lib/"},
            {"name": "other", "rootUri": format!("{}/", uri("cache/other")), "packageUri": "lib/"},
            {"name": "web", "rootUri": "https://example.com/web", "packageUri": "lib/"},
        ]});
        self.write(&format!("{directory}/{CONFIG}"), &config.to_string());
    }

    fn base(&self) -> Base {
        Base {
            root: self.0.join("proj"),
            directory: self.0.join("proj/packages/app"),
            sdk: Some(self.0.join("sdk")),
        }
    }

    fn found(&self, place: &str) -> Result<PathBuf, String> {
        let found = find(place, &self.base())?;
        Ok(found.strip_prefix(&self.0).unwrap().to_owned())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(path: &str) -> Result<PathBuf, String> {
    Ok(Path::new(path).to_owned())
}

#[test]
fn a_package_s_file_is_where_the_configuration_says() {
    let scratch = Scratch::new("package");
    let main = "proj/packages/app/lib/main.dart";
    let none = scratch.found("package:app/main.dart").unwrap_err();
    assert_eq!(none, format!("No {CONFIG}: run pub get"));
    // A workspace's is at the root.
    scratch.configure("proj", "../packages/app");
    assert_eq!(scratch.found("package:app/main.dart"), ok(main));
    // The package's own goes before it.
    scratch.configure("proj/packages/app", "../");
    assert_eq!(scratch.found("package:app/main.dart"), ok(main));
    assert_eq!(
        scratch.found("package:app/a%20b.dart"),
        ok("proj/packages/app/lib/a b.dart")
    );
    assert_eq!(
        scratch.found("package:flutter/src/text.dart"),
        ok("sdk/packages/flutter/lib/src/text.dart")
    );
    for (place, why) in [
        ("package:app/gone.dart", "No file package:app/gone.dart"),
        ("package:web/web.dart", "No file package:web/web.dart"),
        ("package:app", "No file package:app"),
    ] {
        assert_eq!(scratch.found(place).unwrap_err(), why);
    }
    let unknown = scratch.found("package:gone/a.dart").unwrap_err();
    assert!(
        unknown.starts_with("The package gone is not in"),
        "{unknown}"
    );
}

#[test]
fn a_file_or_a_path_opens_only_in_the_project_or_the_sdk() {
    let scratch = Scratch::new("within");
    scratch.configure("proj/packages/app", "../");
    let main = "proj/packages/app/lib/main.dart";
    assert_eq!(scratch.found("lib/main.dart"), ok(main));
    assert_eq!(scratch.found("../app/lib/./main.dart"), ok(main));
    let uri = uri::from_path(&scratch.0.join(main)).unwrap();
    assert_eq!(scratch.found(&uri), ok(main));
    let absolute = scratch.0.join(main);
    assert_eq!(scratch.found(absolute.to_str().unwrap()), ok(main));
    let secret = scratch.0.join("cache/secret.dart");
    std::os::unix::fs::symlink(&secret, scratch.0.join("proj/packages/app/lib/link.dart")).unwrap();
    for place in [
        "package:other/other.dart",
        "package:app/../../../../cache/secret.dart",
        "../../../cache/secret.dart",
        "lib/link.dart",
        secret.to_str().unwrap(),
    ] {
        let why = scratch.found(place).unwrap_err();
        assert!(
            why.ends_with("is in neither the project nor the SDK"),
            "{why}"
        );
    }
    // A directory, and another computer's.
    fs::create_dir(scratch.0.join("proj/packages/app/dir.dart")).unwrap();
    assert!(scratch.found("dir.dart").is_err());
    assert!(scratch.found("file://host/w/a.dart").is_err());
}

#[test]
fn a_configuration_too_large_or_no_json_is_refused() {
    let scratch = Scratch::new("config");
    let config = format!("proj/packages/app/{CONFIG}");
    scratch.write(&config, "{");
    let why = scratch.found("package:app/main.dart").unwrap_err();
    assert_eq!(why, format!("{CONFIG} could not be read"));
    let file = fs::File::create(scratch.0.join(&config)).unwrap();
    file.set_len(MAX_CONFIG + 1).unwrap();
    let why = scratch.found("package:app/main.dart").unwrap_err();
    assert_eq!(why, format!("{CONFIG} is too large"));
}
