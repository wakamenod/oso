//! Python's server in the running app (ADR 0347): a trusted project's own `.venv/bin/ty` starts,
//! with nothing of the environment oso itself was started in, and one for a worktree with no
//! `.venv` is given its main repository's.
//!
//! Must not depend on: a `ty` installed; the fake server stands in for it. What each check of an
//! environment refuses is `servers/find/venv.rs`'s own tests'.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

/// A program at `at` that says what it was given and becomes the fake server.
fn ty(scratch: &Scratch, at: &str) -> PathBuf {
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {}}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]})
        .to_string()
        .as_bytes(),
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    let program = scratch.write(
        at,
        format!(
            "#!/bin/sh\necho \"ty ran with $* in ${{VIRTUAL_ENV-none}}.\" >&2\nexec {:?} {:?}\n",
            super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
            script.to_str().unwrap()
        )
        .as_bytes(),
    );
    set_mode(&program, 0o755);
    program
}

/// The app visiting `file`, the projects at `roots` trusted, started in an environment of
/// another project's.
fn visiting(scratch: &Scratch, file: &Path, toml: &str, roots: &[&Path]) -> App {
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&config, 0o644);
    let records: String = roots.iter().map(|root| record_line(root)).collect();
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    let elsewhere = scratch.path().join("elsewhere/.venv");
    let active = [("VIRTUAL_ENV", elsewhere.as_os_str())];
    let mut app = App::start_with_file_config_and_env(file, scratch.path(), &config, &active);
    app.wait_until_ready();
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_file_starts_its_projects_own_ty() {
    let scratch = Scratch::new("python-own");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-py/a.py", b"x = 1\n");
    let own = ty(&scratch, "proj-py/.venv/bin/ty");
    let root = project(&scratch, "proj-py", &[]);
    let mut app = visiting(&scratch, &file, "", &[&root]);
    modeline_has(&mut app, "Python's server", "proj-py  lsp  ");
    let log = lsp_log_with(&mut app, "a.py", "ty ran with server in none.", 1);
    assert!(log.contains(own.to_str().unwrap()), "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worktree_with_no_environment_is_given_its_main_repositorys() {
    let scratch = Scratch::new("python-tree");
    set_mode(scratch.path(), 0o700);
    // A command of the person's, as no flow may set the `PATH` that `ty` is looked for on.
    let program = ty(&scratch, "tools/ty");
    let toml = format!("[lsp.servers.ty]\ncommand = [{program:?}, \"server\"]\n");
    scratch.write("proj-main/.venv/pyvenv.cfg", b"home = /made/up\n");
    let main = project(&scratch, "proj-main", &[]);
    let file = scratch.write("proj-tree/a.py", b"x = 1\n");
    let tree = scratch.path().join("proj-tree");
    let entry = main.join(".git/worktrees/proj-tree");
    let gitdir = format!("gitdir: {}\n", entry.display());
    std::fs::write(tree.join(".git"), gitdir).unwrap();
    scratch.write(
        "proj-main/.git/worktrees/proj-tree/gitdir",
        format!("{}\n", tree.join(".git").display()).as_bytes(),
    );
    let mut app = visiting(&scratch, &file, &toml, &[&main, &tree]);
    let given = format!(
        "ty ran with server in {}.",
        main.join(".venv").to_str().unwrap()
    );
    let log = lsp_log_with(&mut app, "a.py", &given, 1);
    assert!(
        log.contains("the packages are the main repository's"),
        "{log}"
    );
}
