//! Tests of the recipe that just-lsp's command names (ADR 0349, step 7).
//!
//! Must not depend on: `server`, threads or processes.

use serde_json::{Value, json};

use super::*;

/// A justfile's path here, and its URI.
fn justfile() -> (PathBuf, String) {
    let path = PathBuf::from(if cfg!(windows) {
        r"C:\p\my file"
    } else {
        "/p/my file"
    });
    let uri = uri::from_path(&path).unwrap();
    (path, uri)
}

fn given(arguments: &Value) -> Option<Result<Recipe, &'static str>> {
    recipe(&json!({"title": "build", "command": RUN_RECIPE, "arguments": arguments}))
}

#[test]
fn the_recipe_and_its_file_are_the_arguments_not_the_title() {
    let (file, uri) = justfile();
    for needs_arguments in [false, true] {
        assert_eq!(
            given(&json!(["_deploy-2", uri, needs_arguments])),
            Some(Ok(Recipe {
                name: "_deploy-2".to_owned(),
                file: file.clone(),
                needs_arguments,
            }))
        );
    }
    let other =
        json!({"title": "build", "command": "just-lsp.other", "arguments": ["a", uri, false]});
    assert_eq!(recipe(&other), None, "another command is no recipe");
    assert_eq!(recipe(&json!({"title": "no command"})), None);
}

#[test]
fn arguments_that_do_not_read_so_are_refused() {
    let (_, uri) = justfile();
    for arguments in [
        json!(null),
        json!([]),
        json!({"recipe": "a"}),
        json!(["a", uri]),
        json!(["a", uri, "false"]),
        json!([uri, 1, false]),
        json!(["a", uri, false, "more"]),
    ] {
        assert_eq!(
            given(&arguments),
            Some(Err("oso cannot read which recipe it runs")),
            "{arguments}"
        );
    }
    let bare = json!({"title": "a", "command": RUN_RECIPE});
    assert!(matches!(recipe(&bare), Some(Err(_))), "none given");
}

#[test]
fn a_name_just_does_not_allow_is_refused() {
    let (_, uri) = justfile();
    let long = "a".repeat(ACTION_TITLE_BYTES_MAX + 1);
    for name in [
        "",
        "-f",
        "--yes",
        "1a",
        "a b",
        "a=b",
        "a::b",
        "a\n",
        "a/b",
        "é",
        "a\u{202e}",
        &long,
    ] {
        assert_eq!(
            given(&json!([name, uri, false])),
            Some(Err("its recipe has a name that just does not allow")),
            "{name:?}"
        );
    }
}

#[test]
fn a_justfile_that_is_no_local_file_is_refused() {
    for file in [
        "just-recipe:/p/justfile",
        "file://elsewhere/p/justfile",
        "/p/justfile",
        "file:///p/../justfile",
        "",
    ] {
        assert_eq!(
            given(&json!(["a", file, false])),
            Some(Err("its justfile is no file here")),
            "{file:?}"
        );
    }
}
