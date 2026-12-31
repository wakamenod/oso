//! Tests of the search for a project's builds (ADR 0361, step 9), on caches as CMake writes them, by hand.
//!
//! Must not depend on: a CMake installed, or a process.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{Builds, CACHE, MAX_BYTES, MAX_READ, builds, names};

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let project = Self(base.join(format!("oso-cmake-builds-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&project.0);
        fs::create_dir_all(project.0.join("p/src")).unwrap();
        project
    }

    fn root(&self) -> PathBuf {
        self.0.join("p")
    }

    /// What CMake leaves in `build`, below the root, for the project in the root: `kind`, and written `ago` seconds ago.
    fn set_up(&self, build: &str, kind: &str, ago: u64) {
        self.of(build, &self.root(), &self.root().join(build), kind);
        let cache = fs::File::options()
            .append(true)
            .open(self.root().join(build).join(CACHE));
        let written = SystemTime::now() - Duration::from_secs(ago);
        cache.unwrap().set_modified(written).unwrap();
    }

    /// The same for the project in `source`, set up at `place`.
    fn of(&self, build: &str, source: &Path, place: &Path, kind: &str) {
        let at = self.root().join(build);
        fs::create_dir_all(&at).unwrap();
        let cache = format!(
            "CMAKE_BUILD_TYPE:STRING={kind}\nCMAKE_CACHEFILE_DIR:INTERNAL={}\nCMAKE_GENERATOR:INTERNAL=Ninja\n\
             CMAKE_HOME_DIRECTORY:INTERNAL={}\n",
            place.display(),
            source.display()
        );
        fs::write(at.join(CACHE), cache).unwrap();
    }

    fn builds(&self, file: &str) -> Option<Builds> {
        builds(&self.root(), &self.root(), &self.root().join(file), |_| {
            None
        })
    }

    /// The names of those that oso would run, and why the first other would not.
    fn found(&self) -> (Vec<String>, String) {
        let found = self.builds("src/x.c").unwrap();
        assert_eq!(found.directory, self.root());
        let good = found.good.into_iter().map(|build| build.name).collect();
        (good, found.bad.unwrap_or_default())
    }

    fn why(&self) -> String {
        let (good, why) = self.found();
        assert!(good.is_empty(), "{good:?}");
        why
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn builds_of_any_name_are_found_in_three_places_and_no_deeper() {
    let project = Project::new("places");
    assert_eq!(project.builds("src/x.c"), None);
    for (build, ago) in [
        ("cmake-build-debug", 30),
        ("build/release", 20),
        ("out/build/debug", 10),
    ] {
        project.set_up(build, "Debug", ago);
    }
    project.set_up("build/_deps/zlib-build", "Debug", 0);
    project.set_up("out/deep/er/build", "Debug", 0);
    let last_first = ["out/build/debug", "build/release", "cmake-build-debug"];
    assert_eq!(project.found().0, last_first);
    // `build/` goes first whenever it was written.
    project.set_up("build", "Debug", 1000);
    assert_eq!(project.found().0[0], "build");
    assert_eq!(project.found().0[1..], last_first);
    // And the one asked for before it.
    let root = project.root();
    let found = builds(&root, &root, &root.join("src/x.c"), |_| {
        Some("build/release")
    })
    .unwrap();
    let names: Vec<_> = found.good.into_iter().map(|build| build.name).collect();
    let picked = [
        "build/release",
        "build",
        "out/build/debug",
        "cmake-build-debug",
    ];
    assert_eq!(names, picked);
}

#[test]
fn a_kind_is_letters_and_digits_alone() {
    let project = Project::new("kinds");
    let kind = |kind: &str| {
        project.set_up("out", kind, 0);
        let mut found = project.builds("src/x.c").unwrap();
        found.good.remove(0).kind
    };
    assert_eq!(kind("RelWithDebInfo").as_deref(), Some("RelWithDebInfo"));
    for not in ["", "a b", "\u{1b}[31m", "Débug", &"x".repeat(21)] {
        assert_eq!(kind(not), None, "{not:?}");
    }
}

/// `cmake --build` in a copy says `CMake Error`, builds, and ends with 0. In a renamed one it fails.
#[test]
fn a_copy_or_a_renamed_build_does_not_run() {
    let project = Project::new("moved");
    let root = project.root();
    project.of("build", &root, &root.join("old"), "");
    assert!(project.why().contains("build/ was set up in another place"));
    fs::create_dir(root.join("old")).unwrap();
    assert!(project.why().contains("build/ was set up in another place"));
    let cache = format!(
        "CMAKE_GENERATOR:INTERNAL=Ninja\nCMAKE_HOME_DIRECTORY:INTERNAL={}\n",
        root.display()
    );
    fs::write(root.join("build").join(CACHE), cache).unwrap();
    assert!(project.why().contains("does not say where it was set up"));
    // One beside it runs.
    project.set_up("out", "", 0);
    assert_eq!(project.found().0, ["out"]);
}

/// CMake writes the paths that it was given, as `/tmp/shop` where that is a link to `/private/tmp/shop`.
#[test]
fn a_build_that_was_set_up_by_way_of_a_link_runs() {
    let project = Project::new("by-link");
    let link = project.0.join("link");
    std::os::unix::fs::symlink(project.root(), &link).unwrap();
    project.of("out", &link, &link.join("out"), "Debug");
    assert_eq!(project.found(), (vec!["out".to_owned()], String::new()));
}

/// Else the tests of the project around it would run in place of its own, unseen.
#[test]
fn the_nearest_directory_with_a_build_decides_also_with_a_bad_one() {
    let project = Project::new("nearest");
    let root = project.root();
    project.set_up("build", "", 0);
    project.of(
        "src/out",
        &project.0.join("gone"),
        &root.join("src/out"),
        "",
    );
    let found = project.builds("src/x.c").unwrap();
    assert_eq!((found.directory, found.good), (root.join("src"), vec![]));
    assert!(
        (found.bad.unwrap())
            .contains("out/ was not set up for this directory; remove it, and cmake -B out")
    );
    assert_eq!(project.builds("x.c").unwrap().directory, root);
}

#[test]
fn a_project_that_is_built_in_its_own_directory_is_no_build_of_the_one_around_it() {
    let project = Project::new("own");
    let example = project.root().join("example");
    project.of("example", &example, &example, "");
    assert_eq!(project.builds("src/x.c"), None);
}

#[test]
fn a_name_that_a_program_could_take_for_something_else_is_left_out() {
    let project = Project::new("names");
    for name in ["-DX=1", "a b", "$HOME", "bäu"] {
        project.set_up(name, "", 0);
        assert!(project.why().contains("has signs that"), "{name}");
        fs::remove_dir_all(project.root().join(name)).unwrap();
    }
    // What is shown of one holds no sign that a terminal or a reader takes for more.
    project.set_up("a\nb", "", 0);
    assert!(project.why().contains(r"a\u{a}b"));
}

#[test]
fn a_link_counts_once_and_not_out_of_the_root() {
    let project = Project::new("links");
    let root = project.root();
    project.set_up("cmake-out", "", 0);
    std::os::unix::fs::symlink(root.join("cmake-out"), root.join("latest")).unwrap();
    assert_eq!(project.found().0, ["cmake-out"]);
    let outside = project.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::copy(root.join("cmake-out").join(CACHE), outside.join(CACHE)).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("build")).unwrap();
    assert_eq!(
        project.found(),
        (vec!["cmake-out".to_owned()], String::new())
    );
}

#[test]
fn a_cache_that_is_too_large_is_not_taken_by_its_first_part() {
    let project = Project::new("large");
    project.set_up("build", "", 0);
    let cache = project.root().join("build").join(CACHE);
    let mut text = fs::read_to_string(&cache).unwrap();
    text.push_str(&"#".repeat(MAX_BYTES));
    fs::write(&cache, text).unwrap();
    assert!(project.why().contains("too large to read"));
}

#[test]
fn past_the_most_caches_it_says_that_there_are_more() {
    let project = Project::new("many");
    for n in 0..MAX_READ {
        project.set_up(&format!("a{n}"), "", 0);
    }
    assert!(!project.builds("src/x.c").unwrap().more);
    project.set_up("build", "", 1000);
    let found = project.builds("src/x.c").unwrap();
    assert!(found.more);
    assert_eq!(found.good.len(), MAX_READ);
    assert_eq!(found.good[0].name, "build");
}

#[test]
fn of_a_directory_with_too_many_names_only_build_is_looked_at() {
    let project = Project::new("entries");
    project.set_up("a-build", "", 0);
    project.set_up("build", "", 0);
    project.set_up("out/build/debug", "", 0);
    for n in 0..super::MAX_ENTRIES {
        fs::File::create(project.root().join(format!("{n}.c"))).unwrap();
    }
    let root = project.root();
    let (found, more) = names(&root, None);
    assert_eq!(found, [Path::new("build"), Path::new("out/build/debug")]);
    assert!(more);
    // The one that was taken is looked at in any case, if it is there.
    assert_eq!(names(&root, Some("a-build")).0[0], Path::new("a-build"));
    assert_eq!(names(&root, Some("gone")).0, found);
}
