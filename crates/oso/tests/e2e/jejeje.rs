//! jejeje in the running app (ADR 0191, step 3): what `jejeje-template` opens shows as its
//! thread answers, with no key after it, against a stand-in `je` that only says where the
//! templates are. No real `je` runs.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Finding `je`,
//! reading its answer and choosing the file have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use serde_json::{Value, json};

use super::harness::{App, Scratch};

/// The shown buffer's rows, whole.
fn rows(app: &mut App) -> Vec<String> {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
    (text["rows"].as_array().expect("rows").iter())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_template_opens_as_je_answers_with_no_key_after() {
    let scratch = Scratch::new("jejeje-template");
    let templates = scratch.path().join("templates");
    let je = scratch.write(
        "bin/je",
        format!(
            "#!/bin/sh\n[ \"$1\" = config ] && echo 'template_dir = {}' && exit 0\nexit 2\n",
            templates.display()
        )
        .as_bytes(),
    );
    fs::set_permissions(&je, fs::Permissions::from_mode(0o755)).expect("cannot make je run");
    scratch.write("templates/main.cpp", b"// the template\n");
    let solution = scratch.write("contest/a/main.cpp", b"int main() {}\n");
    scratch.write("contest/a/b.py", b"print(1)\n");
    let config = scratch.write(
        "config.toml",
        format!("[jejeje]\nje = \"{}\"\n", je.display()).as_bytes(),
    );
    let mut app = App::start_with_file_config_and_env(&solution, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("je found", |state| {
        state["hidden_commands"]
            .as_array()
            .is_some_and(Vec::is_empty)
    });

    // The template of the file's name opens, and nothing else is pressed meanwhile.
    app.send_keys("C-c j T");
    app.wait_for("the template", |state| {
        state["buffer"]["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("main.cpp<"))
    });
    assert_eq!(rows(&mut app)[0], "// the template");

    // A file with no template of its name: the directory's listing.
    app.open_file(&scratch.path().join("contest/a/b.py"));
    app.wait_for("b.py", |state| state["buffer"]["name"] == "b.py");
    app.send_keys("C-c j T");
    app.wait_for("the listing", |state| {
        state["buffer"]["name"] == "templates/"
    });
    assert!(
        rows(&mut app).iter().any(|row| row.ends_with("  main.cpp")),
        "{:?}",
        rows(&mut app)
    );
}
