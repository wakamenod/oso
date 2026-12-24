//! Tests of which recipe may run and what is asked before it (ADR 0349, step 7).
//!
//! Must not depend on: the window system, processes or the servers' threads.

use std::path::PathBuf;

use super::*;

fn file(name: &str) -> PathBuf {
    let root = if cfg!(windows) { r"C:\p" } else { "/p" };
    Path::new(root).join(name)
}

fn recipe(needs_arguments: bool) -> Recipe {
    Recipe {
        name: "build".to_owned(),
        file: file("justfile"),
        needs_arguments,
    }
}

#[test]
fn a_recipe_runs_only_from_the_buffer_of_its_own_file() {
    let here = file("justfile");
    assert_eq!(refused(&recipe(false), false, Some(&here)), None);
    for other in [Some(file("sub/justfile")), Some(file("just")), None] {
        assert_eq!(
            refused(&recipe(false), false, other.as_deref()),
            Some("its recipe is in another file than this buffer's"),
            "{other:?}"
        );
    }
}

#[test]
fn a_recipe_that_needs_arguments_or_comes_with_an_edit_does_not_run() {
    let here = file("justfile");
    assert_eq!(
        refused(&recipe(true), false, Some(&here)),
        Some("this recipe takes arguments: run it in a terminal")
    );
    assert_eq!(
        refused(&recipe(false), true, Some(&here)),
        Some("oso runs no recipe of an action that edits too")
    );
}

#[test]
fn the_question_names_the_recipe_and_its_file_and_says_what_is_not_saved() {
    let root = file("");
    assert_eq!(
        question_of(&recipe(false), &root, false),
        "Run recipe build in justfile? It runs this project's code"
    );
    let odd = Recipe {
        file: file("a\u{202e}b.just"),
        ..recipe(false)
    };
    let asked = question_of(&odd, &root, true);
    assert!(!asked.contains('\u{202e}'), "written out: {asked:?}");
    assert!(
        asked.ends_with(" as last saved? It runs this project's code"),
        "{asked}"
    );
}
