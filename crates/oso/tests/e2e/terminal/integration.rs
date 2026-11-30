//! The shell integration scripts (ADR 0203, step 2b): loaded from a shell's startup file in an
//! oso terminal, `oso shell-integration` marks each prompt with OSC 133, which copy mode moves
//! between, and says the directory with OSC 7, which `C-x C-f` starts from. bash runs it with
//! starship where starship is installed, whose prompt it marks, and zsh too; a flow for a shell
//! the machine lacks says so and passes.
//!
//! Must not depend on: the app's internals; the scripts' text and the read of prompts have
//! their own tests.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::harness::{App, Scratch, bin};
use super::{rows, terminal, type_line};

/// Says `what` on stderr, as a flow that has nothing to check says why.
fn say(what: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{what}");
}

/// The first of `names` that is a file, or one in a directory of `PATH`.
fn find(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    names.iter().find_map(|name| {
        let name = Path::new(name);
        if name.is_absolute() {
            return name.is_file().then(|| name.to_path_buf());
        }
        dirs.iter()
            .map(|dir| dir.join(name))
            .find(|at| at.is_file())
    })
}

/// An instance whose terminals run `shell` with `rc` as its startup file in a home of its own,
/// with `rc_name` the file's name there.
fn start(test: &str, shell: &Path, rc_name: &str, rc: &str) -> (Scratch, App) {
    let scratch = Scratch::new(test);
    let home = scratch.path().join("home");
    std::fs::create_dir_all(&home).expect("a home");
    std::fs::write(home.join(rc_name), rc).expect("a startup file");
    let config = format!(
        "[terminal]\nshell = \"{}\"\nlogin = false\nscrollback = 200\n",
        shell.display()
    );
    let config = scratch.write("config.toml", config.as_bytes());
    let set = [("HOME", home.as_os_str())];
    let mut app = App::start_with_config_and_env(scratch.path(), &config, &set);
    app.wait_until_ready();
    app.run_command("terminal", None).expect("terminal runs");
    app.wait_for("the shell's prompt", |state| {
        terminal(state)["running"] == true && rows(state).iter().any(|row| !row.is_empty())
    });
    (scratch, app)
}

/// The line that loads the integration, from the binary under test.
fn load(shell: &str) -> String {
    let oso = bin(env!("CARGO_BIN_EXE_oso"));
    format!(
        "[[ $TERM_PROGRAM == oso ]] && eval \"$('{}' shell-integration {shell})\"\n",
        oso.display()
    )
}

fn name(state: &Value) -> &str {
    state["buffer"]["name"].as_str().unwrap_or_default()
}

/// Runs two commands, then moves to the prompt before the cursor's in copy mode and copies its
/// input: the second command, marked by the integration.
fn copies_the_last_command(app: &mut App) {
    type_line(app, "echo first-one");
    app.wait_for("the first", |state| {
        rows(state).iter().any(|row| row == "first-one")
    });
    type_line(app, "echo second-one");
    app.wait_for("the second", |state| {
        rows(state).iter().any(|row| row == "second-one")
    });
    app.send_keys("C-c M-p");
    app.wait_for("the copy", |state| name(state) == "*terminal* (copy)");
    app.send_keys("C-SPC C-e M-w");
    let state = app.wait_for("the terminal again", |state| name(state) == "*terminal*");
    assert_eq!(
        state["kill_ring"]["newest"]["pieces"],
        json!(["echo second-one"]),
        "the prompt's input, as the integration marked it"
    );
}

/// `cd` there: `C-x C-f` starts from the directory OSC 7 said.
fn follows_the_directory(app: &mut App, scratch: &Scratch) {
    let dir = scratch.path().join("elsewhere");
    std::fs::create_dir_all(&dir).expect("a directory");
    type_line(app, &format!("cd '{}'", dir.display()));
    let wanted = format!("{}/", dir.display());
    let started = std::time::Instant::now();
    loop {
        app.send_keys("C-x C-f");
        let state = app.wait_for("the prompt", |state| {
            state["prompts"][0]["text"].is_string()
        });
        // The prompt's text is the directory it starts from.
        let directory = state["prompts"][0]["text"].as_str().unwrap_or_default();
        app.send_keys("C-g");
        if directory == wanted {
            return;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "C-x C-f starts at {directory}, not {wanted}"
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn bash_marks_its_prompts_with_starship_too_and_says_its_directory() {
    let Some(bash) = find(&["/opt/homebrew/bin/bash", "/usr/local/bin/bash", "bash"]) else {
        say("no bash here: nothing to check");
        return;
    };
    let starship = find(&["/opt/homebrew/bin/starship", "starship"]);
    let mut rc = String::new();
    if let Some(starship) = &starship {
        rc.push_str(&format!("eval \"$('{}' init bash)\"\n", starship.display()));
    } else {
        say("no starship here: bash's own prompt is marked");
    }
    rc.push_str(&load("bash"));
    let (scratch, mut app) = start("terminal-integration-bash", &bash, ".bashrc", &rc);
    copies_the_last_command(&mut app);
    follows_the_directory(&mut app, &scratch);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn zsh_marks_its_prompts_and_says_its_directory() {
    let Some(zsh) = find(&["/bin/zsh", "/usr/bin/zsh", "zsh"]) else {
        say("no zsh here: nothing to check");
        return;
    };
    let (scratch, mut app) = start("terminal-integration-zsh", &zsh, ".zshrc", &load("zsh"));
    copies_the_last_command(&mut app);
    follows_the_directory(&mut app, &scratch);
}
