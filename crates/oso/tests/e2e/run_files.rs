//! The commands that a project's own files offer in `compile`'s prompt, in the running app (ADR 0361,
//! step 3c): listed and run only in a trusted project, with no shell, and never once its trust was
//! taken back. And the recipe at the cursor of a justfile, by the key that runs a test (step 11).
//!
//! Must not depend on: a `just` installed. A script that a dev build takes from `OSO_DEV_JUST` stands
//! in for it, as no test may set the app's `PATH`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::starts::{project, record_line};

fn asks(state: &Value) -> bool {
    (state["prompts"].as_array()).is_some_and(|all| !all.is_empty())
}

fn listed(state: &Value) -> bool {
    let rows = &state["prompts"][0]["completion"]["rows"];
    rows.as_array().is_some_and(|rows| rows[..] == ["just ci"])
}

/// Whether the file shown is known to be in the project and to hold no secrets, as a thread finds out:
/// until then the prompt asks for nothing that the project's files offer.
fn looked_at(state: &Value) -> bool {
    let project = (state["modeline"].as_str()).is_some_and(|line| line.contains("shop"));
    project && state["buffer"]["secret"] == false
}

struct Flow {
    scratch: Scratch,
    root: PathBuf,
    /// What the stand-in was asked, a line for each run: its directory and its words.
    asked: PathBuf,
    app: App,
}

impl Flow {
    /// The app visiting `src/first.txt` of a trusted project with a justfile there and in `web`.
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let root = project(&scratch, "shop", &["first.txt"]);
        scratch.write("shop/justfile", b"ci:\n    true\nneeds one:\n    true\n");
        scratch.write("shop/web/justfile", b"page:\n    true\n");
        scratch.write("shop/web/a.txt", b"a\n");
        scratch.write("shop/.env", b"TOKEN=x\n");
        let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
        set_mode(&record, 0o600);
        let config = scratch.write("conf/config.toml", b"");
        set_mode(&config, 0o600);
        let asked = scratch.path().join("asked");
        let script = format!(
            "#!/bin/sh\nprintf '%s|' \"$(pwd -P)\" \"$@\" >> '{0}'\necho >> '{0}'\n",
            asked.display()
        );
        let just = scratch.write("bin/just", script.as_bytes());
        set_mode(&just, 0o755);
        let file = root.join("src/first.txt");
        let set = [("OSO_DEV_JUST", just.as_os_str())];
        let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &set);
        app.wait_until_ready();
        app.wait_for("the file's project", looked_at);
        let root = root.canonicalize().unwrap();
        Self {
            scratch,
            root,
            asked,
            app,
        }
    }

    /// Waits until the stand-in was asked for `runs`, each a directory below the root and a recipe.
    fn ran(&self, runs: &[(&str, &str)]) {
        let line = |(below, recipe): &(&str, &str)| {
            let directory = self.root.join(below).display().to_string();
            format!("{}|{recipe}|\n", directory.trim_end_matches('/'))
        };
        let text: String = runs.iter().map(line).collect();
        let started = Instant::now();
        let read = || std::fs::read_to_string(&self.asked).unwrap_or_default();
        while read() != text {
            let late = started.elapsed() > Duration::from_secs(20);
            assert!(!late, "{:?}, not {text:?}", read());
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Visits the file `path` of the project, and waits until oso looked at it.
    fn visit(&mut self, path: &str) {
        let whole = self.root.join(path);
        // A header half as wide may not name the project, nor say `restricted`.
        self.app.send_keys("C-x 1");
        self.app.send_keys("C-x C-f");
        self.app.wait_for("the file's prompt", asks);
        let typed = super::typing(&whole.display().to_string());
        self.app.send_keys(&format!("C-a C-k {typed} RET"));
        let name = whole.file_name().unwrap().to_str().unwrap();
        self.app.wait_for(name, |state| {
            state["buffer"]["name"] == name && (name == ".env" || looked_at(state))
        });
    }

    /// Answers `compile`'s prompt with nothing, once `ready` holds of it.
    fn answer_nothing(&mut self, ready: impl Fn(&Value) -> bool) {
        self.app.send_keys("C-x p c");
        self.app.wait_for("compile's prompt", ready);
        self.app.send_keys("RET");
        self.app.wait_for("no prompt", |state| !asks(state));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_project_s_recipe_is_listed_and_runs_with_no_shell() {
    let mut flow = Flow::new("run-files");
    // An empty answer runs nothing: no command ran here before, and no row is chosen unasked.
    flow.answer_nothing(listed);
    assert!(!flow.asked.exists(), "an empty answer ran something");

    flow.app.send_keys("C-x p c");
    flow.app.wait_for("the row", listed);
    flow.app.send_keys("C-n RET");
    flow.ran(&[("", "ci")]);
    flow.app.send_keys("C-c c r");
    flow.ran(&[("", "ci"); 2]);

    // A row of a file below the root runs there. It comes back as the same row where that file
    // offers nothing: the stand-in is no program that a shell would find.
    flow.visit("web/a.txt");
    flow.app.send_keys("C-x p c");
    flow.app.wait_for("the file's row", |state| {
        let rows = &state["prompts"][0]["completion"]["rows"];
        (rows.as_array()).is_some_and(|rows| rows.contains(&"cd web && just page".into()))
    });
    flow.app.send_keys("C-n RET");
    flow.ran(&[("", "ci"), ("", "ci"), ("web", "page")]);
    flow.visit("src/first.txt");
    flow.answer_nothing(|state| {
        state["prompts"][0]["completion"]["rows"][0] == "cd web && just page"
    });
    flow.ran(&[("", "ci"), ("", "ci"), ("web", "page"), ("web", "page")]);
}

/// With a file that may hold secrets in view the prompt has no list, and an empty answer takes the
/// last command all the same.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_recipe_that_ran_runs_again_only_while_the_project_is_trusted() {
    let mut flow = Flow::new("run-again");
    let unlisted = |state: &Value| asks(state) && state["prompts"][0]["completion"].is_null();
    flow.app.send_keys("C-x p c");
    flow.app.wait_for("the row", listed);
    flow.app.send_keys("C-n RET");
    flow.ran(&[("", "ci")]);
    flow.visit(".env");
    flow.answer_nothing(unlisted);
    flow.ran(&[("", "ci"); 2]);

    // The person takes the trust back.
    flow.visit("src/first.txt");
    let record = flow.scratch.write("conf/trusted-projects", b"");
    set_mode(&record, 0o600);
    flow.app.wait_for("the trust gone", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("restricted"))
    });
    flow.app.send_keys("C-c c r");
    flow.app.wait_for("why nothing ran", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("this project is not trusted"))
    });
    flow.visit(".env");
    flow.answer_nothing(unlisted);
    std::thread::sleep(Duration::from_secs(1));
    flow.ran(&[("", "ci"); 2]);
}

/// Each recipe shows its command the first time and then runs at once, and between two none runs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_recipe_at_the_cursor_runs_and_shows_the_first_time() {
    let mut flow = Flow::new("run-recipe-at");
    let text = b"ci:\n    true\n\ndeploy:\n    true\nneeds one:\n    true\n";
    flow.scratch.write("shop/justfile", text);
    let shows = |command: &'static str| {
        move |state: &Value| {
            let rows = &state["prompts"][0]["completion"]["rows"];
            (rows.as_array()).is_some_and(|rows| rows[..] == [command])
        }
    };
    let says = |words: &'static str| {
        move |state: &Value| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(words)) && !asks(state)
        }
    };
    flow.visit("justfile");
    flow.app.send_keys("M-< C-n C-c c t");
    flow.app.wait_for("the first recipe", shows("just ci"));
    flow.app.send_keys("C-g");
    flow.app.wait_for("no prompt", |state| !asks(state));
    // A prompt that was left is no yes.
    flow.app.send_keys("C-c c t");
    flow.app
        .wait_for("the first recipe again", shows("just ci"));
    assert!(!flow.asked.exists(), "it ran before the yes");
    flow.app.send_keys("RET");
    flow.ran(&[("", "ci")]);
    flow.app.send_keys("C-c c t");
    flow.ran(&[("", "ci"); 2]);

    // Another one asks for itself.
    flow.app.send_keys("C-n C-c c t");
    flow.app
        .wait_for("no recipe", says("No recipe is at the cursor"));
    flow.app.send_keys("C-n C-c c t");
    flow.app.wait_for("the second recipe", shows("just deploy"));
    flow.app.send_keys("RET");
    flow.ran(&[("", "ci"), ("", "ci"), ("", "deploy")]);
    flow.app.send_keys("C-n C-n C-c c t");
    flow.app
        .wait_for("its argument", says("this recipe needs an argument"));
    flow.ran(&[("", "ci"), ("", "ci"), ("", "deploy")]);
}
