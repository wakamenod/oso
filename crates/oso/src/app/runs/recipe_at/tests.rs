//! Tests of the row that a recipe or a target at the cursor is (ADR 0361), in directories of their own.
//!
//! Must not depend on: a tool; nothing is run.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;

use super::super::named::{Reads, Unlisted};
use super::super::program::Program;
use super::{reads_of, row};

/// A project in a directory of its own, removed at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[&str]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-recipe-at-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        Self(root)
    }

    /// What `name` at the cursor of `file` runs.
    fn runs(&self, file: &str, reads: Reads, name: &str) -> Result<String, &'static str> {
        let path = self.0.join(file);
        row(&self.0, Some(&path), reads, Some(Ok(name.into()))).map(|row| row.text)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const JUST: &str = "Not run: just takes another file here";
const MAKE: &str = "Not run: make takes another file here";

#[test]
fn the_row_is_the_one_that_the_list_has() {
    let files = ["Justfile", "web/.justfile", "Makefile", "a b/justfile"];
    let project = Project::new("rows", &files);
    let runs = |file, reads, name| project.runs(file, reads, name);
    let (just, make) = (Reads::Justfile, Reads::Makefile);
    assert_eq!(runs("Justfile", just, "ci").unwrap(), "just ci");
    assert_eq!(
        runs("web/.justfile", just, "page").unwrap(),
        "cd web && just page"
    );
    assert_eq!(runs("Makefile", make, "all").unwrap(), "make all");
    // A row does not say such a directory.
    assert_eq!(runs("a b/justfile", just, "ci"), Err(JUST));

    let path = project.0.join("Justfile");
    let row = row(&project.0, Some(&path), just, Some(Ok("ci".into()))).unwrap();
    assert_eq!(row.program, Program::Named("just"));
    assert_eq!(row.words, ["ci"]);
    assert!(!row.is_tests());
}

#[test]
fn a_file_that_the_tool_does_not_take_runs_nothing() {
    let files = ["justfile", "more.just", "GNUmakefile", "Makefile", "a.mk"];
    let project = Project::new("others", &files);
    let runs = |file, reads| project.runs(file, reads, "ci");
    assert_eq!(runs("more.just", Reads::Justfile), Err(JUST));
    assert_eq!(runs("a.mk", Reads::Makefile), Err(MAKE));
    assert_eq!(runs("Makefile", Reads::Makefile), Err(MAKE));
    assert_eq!(runs("GNUmakefile", Reads::Makefile).unwrap(), "make ci");
    assert_eq!(runs("gone/justfile", Reads::Justfile), Err(JUST));
    let none = row(&project.0, None, Reads::Justfile, Some(Ok("ci".into())));
    assert_eq!(none.err(), Some(JUST));
    // `just` refuses two in one directory.
    std::fs::write(project.0.join(".justfile"), "").unwrap();
    assert_eq!(runs("justfile", Reads::Justfile), Err(JUST));
}

#[test]
fn a_link_out_of_the_root_runs_nothing() {
    let outside = Project::new("outside", &["justfile"]);
    let project = Project::new("link", &["a.txt"]);
    std::os::unix::fs::symlink(outside.0.join("justfile"), project.0.join("justfile")).unwrap();
    assert_eq!(project.runs("justfile", Reads::Justfile, "ci"), Err(JUST));
}

#[test]
fn what_is_no_recipe_to_run_says_why() {
    let why = |reads, at| row(Path::new("/w"), None, reads, at).err().unwrap();
    assert_eq!(why(Reads::Justfile, None), "No recipe is at the cursor");
    assert_eq!(why(Reads::Makefile, None), "No target is at the cursor");
    for (unlisted, word) in [
        (Unlisted::Argument, "argument"),
        (Unlisted::Private, "private"),
        (Unlisted::System, "system"),
        (Unlisted::Name, "name"),
    ] {
        let said = why(Reads::Justfile, Some(Err(unlisted)));
        assert!(
            said.starts_with("Not run: ") && said.contains(word),
            "{said}"
        );
    }
}

#[test]
fn only_a_justfile_and_a_makefile_are_read_so() {
    assert_eq!(reads_of(Mode::Just), Some(Reads::Justfile));
    assert_eq!(reads_of(Mode::Makefile), Some(Reads::Makefile));
    assert_eq!(reads_of(Mode::Json), None);
    assert_eq!(reads_of(Mode::Rust), None);
}
