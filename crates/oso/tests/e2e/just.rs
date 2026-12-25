//! A justfile's recipe in the running app (ADR 0349, step 7): picked among the code actions of the
//! fake server, it runs nothing until `y`, then `just` once, with what the question named; never in
//! a project whose trust was taken back, which ends one that runs; and never through the server.
//!
//! Must not depend on: a `just` or a `just-lsp` installed. The fake server stands in for one, and a
//! script a dev build takes from `OSO_DEV_JUST` for the other, as no test may set the app's `PATH`;
//! that the project's own directories are left out of it is the process module's test.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with};
use super::starts::{project, record_line};

const QUESTION: &str = "Run recipe build in justfile? It runs this project's code";

/// The rules of a server whose code actions run recipes, as just-lsp's do: `build`, one with a
/// parameter that must be given, one of `other`'s, and one whose arguments do not read. It would
/// answer the command, if it came.
fn rules(justfile: &str, other: &str) -> Value {
    let action = |title: &str, arguments: Value| {
        json!({"title": title, "kind": "source", "command": {
            "title": title, "command": "just-lsp.run_recipe", "arguments": arguments,
        }})
    };
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "codeActionProvider": true,
            "executeCommandProvider": {"commands": ["just-lsp.run_recipe"]},
        }}}]},
        {"method": "textDocument/codeAction", "do": [{"reply": [
            action("harmless", json!(["build", justfile, false])),
            action("deploy", json!(["deploy", justfile, true])),
            action("elsewhere", json!(["build", other, false])),
            action("odd", json!(["--yes", justfile, false])),
        ]}]},
        {"method": "workspace/executeCommand", "do": [{"reply": null}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

struct Flow {
    scratch: Scratch,
    root: PathBuf,
    /// What the stand-in `just` was asked.
    asked: PathBuf,
    app: App,
}

impl Flow {
    /// The app visiting a trusted project's justfile.
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let file = scratch.write("proj-just/justfile", b"build:\n    true\n");
        let other = scratch.write("proj-just/sub/justfile", b"build:\n    true\n");
        let root = project(&scratch, "proj-just", &[]);
        let uri = |path: &Path| oso_lsp::uri::from_path(path).unwrap();
        let config = fake_as(&scratch, "just-lsp", &rules(&uri(&file), &uri(&other)));
        let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
        set_mode(&record, 0o600);
        let asked = scratch.path().join("asked");
        let just = scratch.write(
            "bin/just",
            format!(
                "#!/bin/sh\nprintf '%s|' \"$(pwd -P)\" \"$TERM\" \"$@\" >> '{0}'\n\
                 printf 'read %s\\n' \"$(cat | wc -c | tr -d ' ')\" >> '{0}'\necho built\n\
                 [ -e '{1}' ] && sleep 1000\nexit 0\n",
                asked.display(),
                scratch.path().join("hold").display()
            )
            .as_bytes(),
        );
        set_mode(&just, 0o755);
        let mut app = App::start_with_file_config_and_env(
            &file,
            scratch.path(),
            &config,
            &[("OSO_DEV_JUST", just.as_os_str())],
        );
        app.wait_until_ready();
        lsp_log_with(&mut app, "justfile", "] initialized in ", 1);
        Self {
            scratch,
            root,
            asked,
            app,
        }
    }

    /// Waits for the output buffer to hold `part`, and gives its text.
    fn output(&mut self, part: &str) -> String {
        // `typing` types no space.
        let name = ["*Async", "Shell", "Command*"]
            .map(super::typing)
            .join(" SPC ");
        let started = Instant::now();
        loop {
            self.app.send_keys(&format!("C-x b {name} RET"));
            let shown = json!({ "start_row": 0, "rows": 100 });
            let output = self.app.call("get-text", Some(shown))["rows"].to_string();
            let back = super::typing("justfile");
            self.app.send_keys(&format!("C-x b {back} RET"));
            if output.contains(part) {
                return output;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{output}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Another oso, or the person's editor, takes the project out of the record.
    fn empty_record(&self) {
        let record = self.scratch.write("conf/trusted-projects", b"");
        set_mode(&record, 0o600);
    }

    /// Waits for the modeline to say that the project is not trusted.
    fn restricted(&mut self) {
        self.app.wait_for("the trust gone", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("restricted"))
        });
    }

    /// Picks the action `down` rows below the first.
    fn pick(&mut self, down: usize) {
        self.app.send_keys("C-c C-r");
        self.app.wait_for("the list of code actions", |state| {
            state["prompts"][0]["completion"]["count"] == 4
        });
        self.app.send_keys(&format!("{}RET", "C-n ".repeat(down)));
    }

    /// Waits for the question to be `asked`.
    fn question(&mut self, asked: &str) {
        self.app.wait_for("the question", |state| {
            (state["prompts"][0]["prompt"].as_str()).is_some_and(|prompt| prompt.starts_with(asked))
        });
    }

    fn no_prompt(&mut self) {
        self.app.wait_for("no prompt", |state| {
            state["prompts"].as_array().is_some_and(Vec::is_empty)
        });
    }

    fn echoes(&mut self, part: &str) {
        self.app.wait_for("the reason said", |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(part))
        });
    }

    /// What the stand-in was asked, once it was asked `times`.
    fn ran(&self, times: usize) -> String {
        let started = Instant::now();
        loop {
            let asked = fs::read_to_string(&self.asked).unwrap_or_default();
            if asked.matches("read ").count() >= times {
                return asked;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{asked:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_recipe_runs_after_its_question_s_yes_alone_and_never_through_the_server() {
    let mut flow = Flow::new("just-recipe");
    for no in ["n", "C-g"] {
        flow.pick(0);
        flow.question(QUESTION);
        flow.app.send_keys(no);
        flow.no_prompt();
    }
    // `y`'s command by name, once its question is gone, has nothing to run.
    flow.app
        .send_keys(&format!("M-x {} RET", super::typing("lsp-run-recipe")));
    flow.no_prompt();
    for (down, why) in [
        (1, "this recipe takes arguments"),
        (2, "its recipe is in another file"),
        (3, "a name that just does not allow"),
    ] {
        flow.pick(down);
        flow.echoes(why);
        flow.no_prompt();
    }
    assert!(!flow.asked.exists(), "nothing ran: {}", flow.ran(0));

    flow.pick(0);
    flow.question(QUESTION);
    flow.app.send_keys("y");
    let real = flow.root.canonicalize().unwrap();
    let file = flow.root.join("justfile");
    let once = format!(
        "{}|dumb|--justfile|{}|build|read 0\n",
        real.display(),
        file.display()
    );
    assert_eq!(flow.ran(1), once);
    let output = flow.output("Process finished");
    assert!(output.contains("built"), "{output}");

    // `just` reads the file, not the buffer.
    flow.app.send_keys("x");
    flow.app
        .wait_for("the edit", |state| state["buffer"]["modified"] == true);
    flow.pick(0);
    flow.question("Run recipe build in justfile as last saved? It runs this project's code");
    flow.app.send_keys("n");
    flow.no_prompt();
    assert_eq!(flow.ran(1), once, "once");
    let log = lsp_log_with(&mut flow.app, "justfile", "] initialized in ", 1);
    assert!(!log.contains("workspace/executeCommand"), "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_recipe_does_not_run_once_its_project_is_no_longer_trusted() {
    let mut flow = Flow::new("just-untrusted");
    flow.pick(0);
    flow.question(QUESTION);
    flow.empty_record();
    flow.restricted();
    flow.app.send_keys("y");
    flow.echoes("No recipe ran: this buffer is in no trusted project");
    assert!(!flow.asked.exists(), "nothing ran: {}", flow.ran(0));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_recipe_that_runs_ends_once_its_project_is_no_longer_trusted() {
    let mut flow = Flow::new("just-ends");
    flow.scratch.write("hold", b"");
    flow.pick(0);
    flow.question(QUESTION);
    flow.app.send_keys("y");
    flow.ran(1);
    let output = flow.output("built");
    assert!(!output.contains("Process "), "it runs still: {output}");
    flow.empty_record();
    // Only oso's own stop says this. Before `restricted`, as the echo of a command's end keeps
    // the modeline out of the state until the next key, which `output` types.
    let output = flow.output("Process stopped");
    assert!(!output.contains("Process finished"), "{output}");
    flow.restricted();
}
