//! Tests of what is found near a file, on directories of their own, and of the names refused.
//!
//! Must not depend on: Xcode.

use super::*;

/// Files, each made with its directories, under a root of its own.
fn scratch(name: &str, files: &[&str]) -> PathBuf {
    let root = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-bind-look-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    root
}

fn project(name: &str, workspace: bool, schemes: &[&str]) -> Project {
    Project {
        name: name.into(),
        workspace,
        schemes: schemes.iter().map(|&scheme| scheme.into()).collect(),
    }
}

#[test]
fn a_workspace_comes_first_with_the_schemes_of_the_projects_beside_it() {
    let root = scratch(
        "workspace",
        &[
            "ios/Runner/AppDelegate.swift",
            "ios/Runner.xcworkspace/contents.xcworkspacedata",
            "ios/Runner.xcodeproj/project.xcworkspace/contents.xcworkspacedata",
            "ios/Runner.xcodeproj/xcshareddata/xcschemes/Runner.xcscheme",
            "ios/Runner.xcodeproj/xcuserdata/me.xcuserdatad/xcschemes/Mine.xcscheme",
            "ios/Runner.xcodeproj/xcuserdata/me.xcuserdatad/xcschemes/management.plist",
            "ios/Pods/Pods.xcodeproj/xcshareddata/xcschemes/Pod.xcscheme",
            "Other.xcodeproj/project.pbxproj",
        ],
    );
    let ios = Found {
        dir: root.join("ios"),
        projects: vec![project("Runner.xcworkspace", true, &["Mine", "Runner"])],
    };
    assert_eq!(look(&root.join("ios/Runner"), &root), Ok(ios.clone()));
    // From inside the project, not the workspace it holds.
    assert_eq!(look(&root.join("ios/Runner.xcodeproj"), &root), Ok(ios));
    // A file outside the root is judged by the root.
    let above = look(root.parent().unwrap(), &root).unwrap();
    assert_eq!(above.projects, [project("Other.xcodeproj", false, &[])]);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn several_projects_are_listed_by_name_and_none_is_said() {
    let root = scratch(
        "several",
        &["b.xcodeproj/x", "a.xcodeproj/x", "file.xcworkspace"],
    );
    let found = look(&root, &root).unwrap();
    let names: Vec<&str> = found.projects.iter().map(|it| &*it.name).collect();
    assert_eq!(names, ["a.xcodeproj", "b.xcodeproj"]);
    fs::remove_dir_all(&root).unwrap();

    let root = scratch("empty", &["App/main.swift"]);
    assert!(look(&root.join("App"), &root).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_is_no_project() {
    let root = scratch("link", &["real/App.xcodeproj/x"]);
    let made = std::os::unix::fs::symlink(
        root.join("real/App.xcodeproj"),
        root.join("Linked.xcodeproj"),
    );
    made.unwrap();
    assert!(look(&root, &root).is_err());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_name_that_a_shell_or_an_option_would_read_is_refused() {
    for name in ["App", "My App (Dev)", "日本語", "a-b", "$(id)", "a\"b"] {
        assert_eq!(check(name), Ok(()), "{name}");
    }
    for name in ["", "a'; id; '", "-h", "a\nb", "a\u{0}b", "a\u{85}b"] {
        assert!(check(name).is_err(), "{name:?}");
    }
}
