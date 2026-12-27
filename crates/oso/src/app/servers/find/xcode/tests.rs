//! Tests of what sourcekit-lsp needs of Xcode, on directories of their own.
//!
//! Must not depend on: the toolchains of this computer.

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-xcode-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_xcode_project_that_nothing_serves_is_named() {
    let root = scratch("none");
    let sources = root.join("ios/App/Views");
    fs::create_dir_all(&sources).unwrap();
    assert_eq!(unserved(&sources, &root), None, "no Xcode project");
    fs::create_dir_all(root.join("ios/App.xcodeproj")).unwrap();
    fs::create_dir_all(root.join("ios/App.xcworkspace")).unwrap();
    fs::create_dir_all(root.join("Other.xcodeproj")).unwrap();
    // The nearest one, from the file's directory up.
    let said = |name: &str| {
        format!(
            "{name}: sourcekit-lsp reads no Xcode project without a buildServer.json: M-x swift-bind-xcode makes one"
        )
    };
    assert_eq!(unserved(&sources, &root), Some(said("App.xcodeproj")));
    assert_eq!(unserved(&root, &root), Some(said("Other.xcodeproj")));
    // A file outside the root is judged by the root, never by what is above it.
    let above = root.parent().unwrap();
    assert_eq!(unserved(above, &root), Some(said("Other.xcodeproj")));
    // An empty `.bsp` serves nothing.
    fs::create_dir_all(root.join(".bsp")).unwrap();
    assert!(unserved(&sources, &root).is_some());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn what_serves_a_project_is_found_up_to_the_root() {
    for file in [
        "buildServer.json",
        "ios/buildServer.json",
        "ios/App/Package.swift",
        "compile_commands.json",
        ".bsp/any.json",
    ] {
        let root = scratch("served");
        fs::create_dir_all(root.join("ios/App")).unwrap();
        fs::create_dir_all(root.join("ios/App.xcodeproj")).unwrap();
        fs::create_dir_all(root.join(".bsp")).unwrap();
        fs::write(root.join(file), "{}").unwrap();
        assert_eq!(unserved(&root.join("ios/App"), &root), None, "{file}");
        fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn a_projects_name_is_said_in_characters_that_show() {
    let root = scratch("name");
    if fs::create_dir_all(root.join("a\u{202e}b.xcodeproj")).is_ok() {
        let said = unserved(&root, &root).unwrap();
        assert!(!said.contains('\u{202e}'), "{said:?}");
    }
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn the_toolchain_is_the_one_the_shim_would_take() {
    let root = scratch("toolchain");
    let (there, gone, link) = (root.join("there"), root.join("gone"), root.join("link"));
    fs::create_dir_all(&there).unwrap();
    // None chosen: any default.
    assert!(toolchain(None, &link, &[&gone, &there]));
    assert!(!toolchain(None, &link, &[&gone]));
    // `DEVELOPER_DIR` decides alone, unless it is empty.
    assert!(toolchain(Some(there.as_os_str()), &link, &[]));
    assert!(!toolchain(Some(gone.as_os_str()), &link, &[&there]));
    assert!(toolchain(Some(OsStr::new("")), &link, &[&there]));
    // Then the one chosen, though it is gone.
    std::os::unix::fs::symlink(&gone, &link).unwrap();
    assert!(!toolchain(None, &link, &[&there]));
    fs::create_dir_all(&gone).unwrap();
    assert!(toolchain(None, &link, &[]));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_server_elsewhere_needs_no_toolchain_of_the_system_s() {
    assert_eq!(
        no_toolchain(Path::new("/opt/swift/usr/bin/sourcekit-lsp")),
        None
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_developer_directory_is_the_named_one_then_the_chosen_then_the_usual() {
    let root = scratch("developer");
    let dir = |name: &str| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    };
    let (app, chosen, usual) = (dir("Named.app"), dir("chosen"), dir("usual"));
    let inside = dir("Named.app/Contents/Developer");
    let link = root.join("link");
    let named = |named: &Path| chosen_dir(Some(named.as_os_str()), &link, &usual);
    assert_eq!(chosen_dir(None, &link, &usual), Some(usual.clone()));
    std::os::unix::fs::symlink(&chosen, &link).unwrap();
    assert_eq!(chosen_dir(None, &link, &usual), Some(chosen.clone()));
    assert_eq!(
        chosen_dir(Some(OsStr::new("")), &link, &usual),
        Some(chosen)
    );
    assert_eq!(named(&app), Some(inside.clone()));
    assert_eq!(named(&inside), Some(inside));
    // One that is not there is not passed over: `simctl` fails with it too.
    assert_eq!(named(&root.join("none")), None);
    fs::remove_dir_all(&root).unwrap();
}
