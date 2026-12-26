//! Kotlin's server in the running app (ADR 0359): it starts for a trusted project alone, with its
//! directory in oso's state directory; it imports the project once by itself, and then only by
//! `kotlin-reload-project`; and beside Java's server each command reaches its own.
//!
//! Must not depend on: a `kotlin-lsp` or a Java installed; the fake server stands in for both. The
//! wait for a directory in use, and what is removed, are `servers/data.rs`'s own tests'.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

/// The fake server's rules: `more`, and both servers' ways to import are answered.
fn rules(more: &[Value]) -> Value {
    let mut rules = json!({"log_answers": true, "log_documents": true, "rules": [
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2},
            "executeCommandProvider": {"commands": ["java.project.import", "decompile"]},
        }}}]},
        {"method": "workspace/executeCommand", "do": [{"reply": null}]},
        {"method": "intellij/reloadWorkspace", "do": [{"reply": null}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]});
    if let Some(all) = rules["rules"].as_array_mut() {
        all.splice(0..0, more.iter().cloned());
    }
    rules
}

/// The app visiting `file`, the projects at `roots` trusted, with a kotlin-lsp and a jdtls that say
/// what they were given and become the fake server, and a state directory of the flow's own.
fn visiting(scratch: &Scratch, file: &Path, roots: &[&Path]) -> App {
    visiting_with(scratch, file, roots, &[])
}

/// As [`visiting`], the server doing `more` too.
fn visiting_with(scratch: &Scratch, file: &Path, roots: &[&Path], more: &[Value]) -> App {
    let script = scratch.write("conf/fake-lsp.json", rules(more).to_string().as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    let mut toml = String::new();
    for name in ["kotlin-lsp", "jdtls"] {
        let program = scratch.write(
            &format!("tools/{name}"),
            format!(
                "#!/bin/sh\necho \"{name} ran with $*.\" >&2\nexec {:?} {:?}\n",
                super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
                script.to_str().unwrap()
            )
            .as_bytes(),
        );
        set_mode(&program, 0o755);
        toml += &format!("[lsp.servers.{name}]\ncommand = [{program:?}, \"--stdio\"]\n");
    }
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&config, 0o644);
    let records: String = roots.iter().map(|root| record_line(root)).collect();
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    let state = scratch.path().join("state");
    let env = [("OSO_STATE_DIR", state.as_os_str())];
    let mut app = App::start_with_file_config_and_env(file, scratch.path(), &config, &env);
    app.wait_until_ready();
    app
}

/// The directories of Kotlin servers' data in the flow's state directory.
fn directories(scratch: &Scratch) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(scratch.path().join("state/kotlin-lsp")) else {
        return Vec::new();
    };
    (entries.map(|entry| entry.unwrap().path()))
        .filter(|path| path.is_dir())
        .collect()
}

/// The imports in `log`: whether each had the import on.
fn imports(log: &str) -> Vec<bool> {
    (log.lines())
        .filter(|line| line.contains("intellij/reloadWorkspace: "))
        .map(|line| !line.contains("buildTools"))
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_trusted_kotlin_project_is_imported_once_and_a_restricted_one_never() {
    let scratch = Scratch::new("kotlin-trust");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-kotlin/App.kt", b"class App\n");
    let other = scratch.write("proj-other/Main.kt", b"class Main\n");
    let root = project(&scratch, "proj-kotlin", &[]);
    project(&scratch, "proj-other", &[]);
    let mut app = visiting(&scratch, &other, &[&root]);
    modeline_has(
        &mut app,
        "the restricted project",
        "proj-other  restricted  ",
    );
    assert_eq!(
        directories(&scratch),
        [] as [PathBuf; 0],
        "nothing is made for it"
    );

    app.open_file(&file);
    modeline_has(&mut app, "Kotlin's server", "proj-kotlin  lsp  ");
    let reload = "intellij/reloadWorkspace: ";
    let log = lsp_log_with(&mut app, "App.kt", reload, 2);
    assert_eq!(imports(&log), [true, false], "{log}");
    assert!(!log.contains("[kotlin-lsp proj-other]"), "{log}");
    let made = directories(&scratch);
    let [directory] = &made[..] else {
        panic!("one directory: {made:?}");
    };
    let given = format!(
        "kotlin-lsp ran with --stdio --system-path={}/system.",
        directory.display()
    );
    assert!(log.contains(&given), "{log}");
    let first = (log.lines()).find(|line| line.contains("initialize: "));
    assert!(first.unwrap().contains(r#""buildTools":{"#), "{log}");
    let kept = fs::read_to_string(directory.join("root")).unwrap();
    assert_eq!(Path::new(&kept), root);
    assert!(directory.join("imported").exists());

    // The next start imports nothing.
    app.run_command("lsp-restart", None).unwrap();
    let log = lsp_log_with(&mut app, "App.kt", "] initialized in ", 2);
    assert_eq!(imports(&log).len(), 2, "{log}");
    assert_eq!(directories(&scratch), made);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn in_a_project_of_both_each_language_s_command_reaches_its_own_server() {
    let scratch = Scratch::new("kotlin-reload");
    set_mode(scratch.path(), 0o700);
    let kotlin = scratch.write("proj-both/App.kt", b"class App\n");
    let java = scratch.write("proj-both/Tool.java", b"class Tool {}\n");
    let build = scratch.write("proj-both/build.gradle.kts", b"plugins {}\n");
    let root = project(&scratch, "proj-both", &[]);
    let mut app = visiting(&scratch, &java, &[&root]);
    lsp_log_with(&mut app, "Tool.java", "] initialized in ", 1);
    app.open_file(&kotlin);
    let reload = "intellij/reloadWorkspace: ";
    lsp_log_with(&mut app, "App.kt", reload, 2);

    let echo_says = |app: &mut App, what: &str, words: &str| {
        app.wait_for(what, |state| state["echo"].as_str() == Some(words));
    };
    app.open_file(&build);
    app.wait_for("the build file's text", |state| {
        state["buffer"]["name"] == "build.gradle.kts" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("C-e SPC C-x C-s");
    echo_says(
        &mut app,
        "the word on the build file",
        "kotlin-lsp: a build file changed; M-x kotlin-reload-project imports it again",
    );
    let log = lsp_log_with(&mut app, "build.gradle.kts", reload, 2);
    assert_eq!(imports(&log).len(), 2, "a save imports nothing: {log}");

    let command = super::typing("kotlin-reload-project");
    app.send_keys(&format!("M-x {command} RET"));
    echo_says(
        &mut app,
        "the word on the import",
        "kotlin-lsp: importing the project again",
    );
    let log = lsp_log_with(&mut app, "build.gradle.kts", reload, 4);
    assert_eq!(imports(&log), [true, false, true, false], "{log}");
    assert!(!log.contains("workspace/executeCommand: "), "{log}");

    let command = super::typing("java-reload-project");
    app.send_keys(&format!("M-x {command} RET"));
    echo_says(
        &mut app,
        "the word on Java's import",
        "jdtls: importing the project again",
    );
    let ran = "workspace/executeCommand: ";
    let log = lsp_log_with(&mut app, "build.gradle.kts", ran, 1);
    assert_eq!(imports(&log).len(), 4, "{log}");
}

/// A server that waits for its directory, which the test holds as another oso's server would, does
/// not start once the person stopped it or took the trust back, and a quit does not wait for it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_stopped_as_it_waits_for_its_directory_never_starts() {
    let scratch = Scratch::new("kotlin-waits");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-kotlin/App.kt", b"class App\n");
    let root = project(&scratch, "proj-kotlin", &[]);
    let mut app = visiting(&scratch, &file, &[&root]);
    lsp_log_with(&mut app, "App.kt", "] initialized in ", 1);
    app.run_command("lsp-shutdown", None).unwrap();
    lsp_log_with(&mut app, "App.kt", "] ended: ", 1);
    let made = directories(&scratch);
    let lock = fs::File::options()
        .write(true)
        .open(made[0].join("lock"))
        .unwrap();
    lock.lock().unwrap();

    let waits = |app: &mut App| {
        modeline_has(app, "the server that waits", "proj-kotlin  lsp  ");
    };
    let not_started = "] not started: it was stopped first";
    for (at, stop) in ["lsp-shutdown", "untrust-project"].into_iter().enumerate() {
        app.run_command("lsp-start", None).unwrap();
        waits(&mut app);
        app.run_command(stop, None).unwrap();
        let asked = Instant::now();
        // Free again, as if the other server had ended just after.
        lock.unlock().unwrap();
        let log = lsp_log_with(&mut app, "App.kt", not_started, at + 1);
        assert!(asked.elapsed() < Duration::from_secs(5), "{log}");
        assert_eq!(log.matches("] started ").count(), 1, "{log}");
        lock.lock().unwrap();
    }

    // What was taken back is so for that start alone: trusted again it starts by itself, and after
    // `lsp-shutdown` by `lsp-start`.
    lock.unlock().unwrap();
    let command = super::typing("trust-project");
    app.send_keys(&format!("M-x {command} RET"));
    app.send_keys("y");
    lsp_log_with(&mut app, "App.kt", "] initialized in ", 2);
    for starts in [3, 4] {
        app.run_command("lsp-shutdown", None).unwrap();
        lsp_log_with(&mut app, "App.kt", "] ended: ", starts - 1);
        app.run_command("lsp-start", None).unwrap();
        lsp_log_with(&mut app, "App.kt", "] initialized in ", starts);
    }

    app.run_command("lsp-shutdown", None).unwrap();
    lock.lock().unwrap();
    app.run_command("lsp-start", None).unwrap();
    waits(&mut app);
    let asked = Instant::now();
    app.send_keys("C-x C-c");
    app.wait_for_exit();
    assert!(asked.elapsed() < Duration::from_secs(8), "the quit waited");
}

/// Two classes of libraries as kotlin-lsp names them, with a path in each, and a text.
const IN_JAR: &str = "jar:///pathword/kotlin-stdlib.jar!/kotlin/Lib.class";
const IN_JAVA: &str = "jrt:///pathword/jdk!/java.base/java/util/Other.class";

/// Step 6: `M-.` into a library shows the text the server gives, in its own language and read-only;
/// what is asked there reaches the server, which has it open meanwhile alone, and no path shows.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_library_class_opens_in_its_language_and_is_the_server_s_only_while_asked_about() {
    let scratch = Scratch::new("kotlin-class");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-kotlin/App.kt", b"val a = lib()\n");
    let root = project(&scratch, "proj-kotlin", &[]);
    let place = |uri: &str| {
        json!([{"targetUri": uri,
            "targetRange": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 9}},
            "targetSelectionRange": {
                "start": {"line": 1, "character": 6}, "end": {"line": 1, "character": 9},
            },
        }])
    };
    let gives = |nth: u32, code: &str, language: &str| {
        json!({"method": "workspace/executeCommand", "nth": nth, "do": [
            {"reply": {"code": code, "language": language}},
        ]})
    };
    let link = "From: [`kotlin.Lib`](command:x.go?%5B%22jar%3A%2F%2F%2Fpathword%22%5D)";
    let more = [
        json!({"method": "textDocument/definition", "nth": 1, "do": [{"reply": place(IN_JAR)}]}),
        json!({"method": "textDocument/definition", "do": [{"reply": place(IN_JAVA)}]}),
        gives(1, "package kotlin\nclass Lib\n", "kotlin"),
        gives(2, "package java.util;\nclass Other {}\n", "java"),
        json!({"method": "textDocument/hover", "do": [
            {"reply": {"contents": {"kind": "markdown", "value": link}}},
        ]}),
    ];
    let mut app = visiting_with(&scratch, &file, &[&root], &more);
    lsp_log_with(&mut app, "App.kt", "] initialized in ", 1);

    let shown = |app: &mut App, name: &'static str, mode: &'static str| {
        let state = app.wait_for(name, |state| state["buffer"]["name"] == name);
        assert_eq!(state["cursor"]["row"], 1);
        assert_eq!(state["cursor"]["column"], 6);
        modeline_has(app, "its language", mode);
        modeline_has(app, "the server's mark", "lsp");
    };
    app.send_keys("C-e C-b C-b C-b M-.");
    shown(&mut app, "Lib.class (kotlin-stdlib.jar)", "Kotlin");
    app.send_keys("x");
    let text = app.call("get-text", Some(json!({"start_row": 0, "rows": 9})));
    assert_eq!(text["rows"][1], "class Lib", "read-only: {text}");

    app.send_keys("C-c C-d");
    let state = app.wait_for("the description", |state| !state["hover"].is_null());
    let hover = state["hover"].to_string();
    assert!(!hover.contains("pathword"), "{hover}");
    app.send_keys("C-g M-.");
    shown(&mut app, "Other.class (java.base)", "Java");
    app.send_keys("M-, M-,");
    app.wait_for("the file", |state| state["buffer"]["name"] == "App.kt");

    let log = lsp_log_with(&mut app, "App.kt", &format!("closed {IN_JAR}"), 2);
    assert_eq!(
        log.matches(&format!("language kotlin {IN_JAR}")).count(),
        2,
        "{log}"
    );
    assert!(!log.contains(&format!("java {IN_JAVA}")), "{log}");
    let own = |line: &&str| !line.contains("stderr") && line.contains("pathword");
    assert_eq!(log.lines().find(own), None, "{log}");
}
