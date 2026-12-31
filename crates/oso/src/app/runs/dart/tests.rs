//! Tests of the command that runs Dart's tests (ADR 0361, step 6), with a made-up SDK.
//!
//! Must not depend on: a Dart installed, or a process.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{Not, Which, command, is_flutter, path};
use crate::config::Flutter;

/// A project with a package in `a`, and an SDK beside it.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-dart-command-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        project.write("p/a/pubspec.yaml", "name: a\n");
        for sdk in ["one", "two"] {
            for program in ["bin/cache/dart-sdk/bin/dart", "bin/flutter"] {
                let program = project.write(&format!("{sdk}/{program}"), "");
                fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        project
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn sdk(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }

    fn flutter(&self, sdk: &str) -> Flutter {
        Flutter {
            sdk: Some(self.sdk(sdk)),
            ..Flutter::default()
        }
    }

    /// The words of the command for `which` of `file`.
    fn words(&self, file: &str, which: Which<'_>) -> Result<String, Not> {
        let root = self.0.join("p");
        let (sdk, flutter) = (self.sdk("one"), self.flutter("one"));
        let (found, tool) = command(&root, &root, &root.join(file), which, (&flutter, &[]))?;
        let at = root.join("a").display().to_string();
        assert_eq!(
            found.program.to_string(),
            if found.words[0] == "test" {
                format!("{sdk}/bin/cache/dart-sdk/bin/dart")
            } else {
                format!("{sdk}/bin/flutter")
            }
        );
        assert_eq!(
            (found.directory, tool),
            (root.join("a"), TestTool::Dart { at })
        );
        Ok(found.words.join(" "))
    }

    fn says(&self, file: &str) -> String {
        match self.words(file, Which::File(&[test(&[], "a")])) {
            Err(Not::Said(why)) => why,
            other => format!("{other:?}"),
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test(modules: &[&str], name: &str) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        range: 0..1,
        call: true,
        arguments: None,
    }
}

#[test]
fn one_a_file_and_all_run_in_the_package() {
    let project = Project::new("runs");
    let one = test(&["outer"], "adds (1)");
    let tests = [one.clone()];
    let ran = |more: &str| Ok(format!("test --reporter=json{more}"));
    let file = "a/test/a_test.dart";
    let words = r" --name=^outer adds \(1\)$ test/a_test.dart";
    assert_eq!(project.words(file, Which::One(&one)), ran(words));
    assert_eq!(
        project.words(file, Which::File(&tests)),
        ran(" test/a_test.dart")
    );
    assert_eq!(project.words(file, Which::All), ran(""));
    assert_eq!(project.words("a/README.md", Which::All), ran(""));
    assert_eq!(project.words(file, Which::File(&[])), Err(Not::Tests));
    assert_eq!(
        project.words("b_test.dart", Which::File(&tests)),
        Err(Not::Package)
    );
    let blank = test(&[], " ");
    assert_eq!(project.words(file, Which::One(&blank)), Err(Not::Unnamed));
    let lines = test(&[], "a\nb");
    assert!(matches!(
        project.words(file, Which::One(&lines)),
        Err(Not::Said(_))
    ));
}

/// They would build an app and start it on a device.
#[test]
fn a_file_of_integration_tests_runs_nothing() {
    let project = Project::new("device");
    let of_device = "a/integration_test/a_test.dart";
    assert!(project.says(of_device).contains("run on a device; C-c c c"));
    assert!(
        project
            .says("a/test/integration_test/a_test.dart")
            .starts_with("Ok")
    );
    project.write(
        "p/a/pubspec.yaml",
        "dev_dependencies:\n  flutter_test:\n    sdk: flutter\n",
    );
    assert!(project.says(of_device).contains("run on a device; C-c c c"));
    fs::remove_file(project.0.join("p/a/pubspec.yaml")).unwrap();
    std::os::unix::fs::symlink(project.0.join("one"), project.0.join("p/a/pubspec.yaml")).unwrap();
    assert!(
        project
            .says("a/test/a_test.dart")
            .contains("pubspec.yaml cannot be read")
    );
}

#[test]
fn a_flutter_package_s_tests_run_by_its_own_tool() {
    let project = Project::new("flutter");
    project.write(
        "p/a/pubspec.yaml",
        "dependencies:\n  flutter:\n    sdk: flutter\n",
    );
    let one = test(&["outer"], "costs $5");
    let ran = |more: &str| {
        let first = "--suppress-analytics --no-version-check test --machine";
        Ok(format!("{first}{more}"))
    };
    let file = "a/test/a_test.dart";
    let words = r" --name=^outer costs \$5(?: \(variant: .*\))?$ test/a_test.dart";
    assert_eq!(project.words(file, Which::One(&one)), ran(words));
    assert_eq!(project.words(file, Which::All), ran(""));
    let words = project.words(file, Which::One(&one)).unwrap();
    let name = words.split_once("--name=").unwrap().1;
    let name = regex::Regex::new(name.strip_suffix(" test/a_test.dart").unwrap()).unwrap();
    for (of, is) in [
        ("outer costs $5", true),
        ("outer costs $5 (variant: TargetPlatform.iOS)", true),
        ("outer costs $5 more", false),
        ("an outer costs $5", false),
    ] {
        assert_eq!(name.is_match(of), is, "{of}");
    }
}

#[test]
fn a_package_is_flutter_s_if_it_takes_something_from_its_sdk() {
    for yes in [
        "    sdk: flutter",
        "\tsdk :  'flutter' # why",
        "  flutter: {sdk: flutter}",
        "  flutter: { version: any, \"sdk\": \"flutter\" }",
    ] {
        assert!(is_flutter(yes), "{yes}");
    }
    for no in [
        "  sdk: ^3.5.0",
        "  # sdk: flutter",
        "  my_sdk: flutter",
        "  sdk: flutter_x",
        "  flutter: '>=3.0.0'",
        "description: sdk: flutter",
        "",
    ] {
        assert!(!is_flutter(no), "{no}");
    }
}

#[test]
fn a_path_that_dart_would_read_as_more_runs_nothing() {
    assert_eq!(path(&["-a", "b (1).dart"]), Ok("./-a/b (1).dart".into()));
    assert_eq!(
        path(&["test", "é_test.dart"]),
        Ok("test/é_test.dart".into())
    );
    for sign in [
        "?", "#", "%", "'", "$", "\"", "\\", ":", "*", "[", "{", "\n",
    ] {
        let name = format!("a{sign}b.dart");
        assert!(
            matches!(path(&["test", &name]), Err(Not::Said(_))),
            "{name}"
        );
    }
    assert!(path(&[]).is_err());
}

/// The program is looked for again as it starts, and one that is another by then does not start.
#[test]
fn only_the_dart_that_was_shown_starts() {
    let project = Project::new("again");
    let root = project.0.join("p");
    let versions = project.0.join("one");
    let sdk = project.0.join("now");
    std::os::unix::fs::symlink(&versions, &sdk).unwrap();
    let flutter = Flutter {
        sdk: Some(sdk.display().to_string()),
        ..Flutter::default()
    };
    let file = root.join("a/test/a_test.dart");
    let (found, _) = command(&root, &root, &file, Which::All, (&flutter, &[])).unwrap();
    let Program::Dart(dart) = found.program else {
        panic!("not Dart's");
    };
    assert!(dart.executable(&root, &[]).is_ok());
    fs::remove_file(project.0.join("one/bin/cache/dart-sdk/bin/dart")).unwrap();
    assert!(
        dart.executable(&root, &[])
            .unwrap_err()
            .contains("no Dart SDK")
    );
    let nowhere = Flutter {
        sdk: Some("/nowhere/x".into()),
        ..Flutter::default()
    };
    let missing = command(&root, &root, &file, Which::All, (&nowhere, &[]));
    assert!(matches!(missing, Err(Not::Said(why)) if why.contains("[flutter] sdk")));
    assert!(sdk.exists());
}
