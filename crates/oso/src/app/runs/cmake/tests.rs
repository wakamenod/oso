//! Tests of the commands that build a CMake project and run its tests (ADR 0361, step 9).
//!
//! Must not depend on: a CMake installed, or a process.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use oso_core::editor::NamedTest;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{Not, Which, is_project, rows};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-cmake-command-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        project.write("p/a/CMakeLists.txt", "");
        project.write("p/a/src/x.c", "");
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }

    /// Writes what CMake leaves in `build` for the project in `home`.
    fn set_up(&self, build: &str, home: &Path, generator: &str) {
        let cache = format!(
            "# A comment\nCMAKE_HOME_DIRECTORY_X:STRING=/x\nCMAKE_GENERATOR:INTERNAL={generator}\n\
             CMAKE_CACHEFILE_DIR:INTERNAL={}\nCMAKE_HOME_DIRECTORY:INTERNAL={}\n",
            self.0.join(build).display(),
            home.display()
        );
        self.write(&format!("{build}/CMakeCache.txt"), &cache);
    }

    fn all(&self) -> Result<(PathBuf, Vec<String>), Not> {
        let root = self.0.join("p");
        let file = root.join("a/src/x.c");
        let mut found = rows(&root, &root, &file, Which::All, &HashMap::new())?;
        assert_eq!(found.len(), 1);
        let row = found.remove(0);
        let tool = Some(TestTool::Ctest);
        assert_eq!(
            (&row.program, &row.tests),
            (&Program::Named("cmake"), &tool)
        );
        Ok((row.directory(&root), row.words))
    }

    fn why(&self) -> String {
        match self.all() {
            Err(Not::Said(why)) => why,
            other => panic!("{other:?}"),
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn it_builds_the_nearest_directory_that_cmake_set_up() {
    let project = Project::new("nearest");
    let root = project.0.join("p");
    assert!(project.why().contains("cmake -B build"));
    project.set_up("p/build", &root, "Unix Makefiles");
    let words = || vec!["--build".to_owned(), "build".to_owned()];
    assert_eq!(project.all(), Ok((root.clone(), words())));
    project.set_up("p/a/build", &root.join("a"), "Ninja");
    assert_eq!(project.all(), Ok((root.join("a"), words())));
}

/// A build above the root is another project's.
#[test]
fn a_build_above_the_root_is_none() {
    let project = Project::new("above");
    project.set_up("build", &project.0, "Ninja");
    assert!(project.why().contains("cmake -B build"));
}

/// It is a build of the other directory's code, and its tests would say nothing of this one's.
#[test]
fn a_build_copied_from_another_directory_runs_nothing() {
    let project = Project::new("copied");
    project.write("other/CMakeLists.txt", "");
    project.set_up("p/a/build", &project.0.join("other"), "Ninja");
    assert!(project.why().contains("not set up for this directory"));
    project.set_up("p/a/build", &project.0.join("gone"), "Ninja");
    assert!(project.why().contains("not set up for this directory"));
    project.write("p/a/build/CMakeCache.txt", "");
    assert!(project.why().contains("not set up for this directory"));
}

#[test]
fn a_build_whose_directory_is_outside_the_root_is_none() {
    let project = Project::new("linked");
    project.set_up("out", &project.0.join("p/a"), "Ninja");
    std::os::unix::fs::symlink(project.0.join("out"), project.0.join("p/a/build")).unwrap();
    assert!(project.why().contains("cmake -B build"));
}

#[test]
fn one_of_several_configurations_runs_nothing() {
    let project = Project::new("several");
    for generator in ["Ninja Multi-Config", "Xcode", "Visual Studio 17 2022"] {
        project.set_up("p/a/build", &project.0.join("p/a"), generator);
        assert!(project.why().contains("several configurations"));
    }
}

/// Without `--build` the same program sets a project up, and by `-D`, `-G` or `-S` as it is told. So whatever a build is
/// called, `cmake` gets these two words, and the second begins no option.
#[test]
fn cmake_is_never_told_to_set_a_project_up() {
    let project = Project::new("names");
    let root = project.0.join("p");
    let home = root.join("a");
    let odd = ["-Bx", "-DX=1", "--fresh", "-S", "-", "a b", "$x", "x;y"];
    let plain = ["build", "out", "B", "x-DX", "out/build/-S", "build/-Gx"];
    for name in odd.iter().chain(&plain) {
        project.set_up(&format!("p/a/{name}"), &home, "Ninja");
    }
    let picked = HashMap::from([("a".to_owned(), "-Bx".to_owned())]);
    for picked in [HashMap::new(), picked] {
        let rows = rows(&root, &root, &home.join("src/x.c"), Which::All, &picked).unwrap();
        let mut built = Vec::new();
        for row in rows {
            let [how, build] = &row.words[..] else {
                panic!("{:?}", row.words);
            };
            assert_eq!(
                (&row.program, &**how),
                (&Program::Named("cmake"), "--build")
            );
            assert!(!build.starts_with('-'), "{build}");
            assert_eq!(row.then, Some(super::tests_in(build)));
            built.push(build.clone());
        }
        built.sort();
        let mut plain = plain.map(str::to_owned);
        plain.sort();
        assert_eq!(built, plain);
    }
}

#[test]
fn a_file_s_tests_and_one_are_not_known() {
    let project = Project::new("which");
    let root = project.0.join("p");
    project.set_up("p/a/build", &root.join("a"), "Ninja");
    let test = NamedTest {
        name: "x".to_owned(),
        modules: Vec::new(),
        range: 0..1,
        call: false,
        arguments: None,
    };
    for which in [Which::File(&[]), Which::One(&test)] {
        let found = rows(
            &root,
            &root,
            &root.join("a/src/x.c"),
            which,
            &HashMap::new(),
        );
        assert!(matches!(found, Err(Not::Said(why)) if why.contains("C-c c a")));
    }
    assert!(is_project(&root, &root, &root.join("a/src/x.c")));
    assert!(!is_project(&root, &root, &root.join("b/x.c")));
}
