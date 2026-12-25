//! Java's server in the running app (ADR 0356): it starts for a trusted project alone, with its
//! data in oso's state directory, one directory for each root, another when one is in use; the word
//! after a class is renamed; and a library's class, shown read-only and to the person alone.
//!
//! Must not depend on: a `jdtls` or a Java installed; the fake server stands in for it. What is
//! never removed is `servers/data.rs`'s own tests'.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

/// The fake server's rules, with `more` after them.
fn rules(more: &[Value]) -> Value {
    let mut all = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": {"includeText": true}},
            "renameProvider": {"prepareProvider": true},
        }}}]}),
        json!({"method": "initialized", "do": [{"request": {
            "method": "workspace/configuration", "params": {"items": [{"section": "java"}]},
        }}]}),
        json!({"method": "shutdown", "do": [{"reply": null}]}),
    ];
    all.extend_from_slice(more);
    json!({"rules": all, "log_answers": true})
}

/// The app visiting `file`, the projects at `roots` trusted, with a jdtls that says what it was
/// given and becomes the fake server with `rules`, and a state directory of the flow's own.
fn visiting(scratch: &Scratch, file: &Path, roots: &[&Path], rules: &Value) -> App {
    let script = scratch.write("conf/fake-lsp.json", rules.to_string().as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    let program = scratch.write(
        "tools/jdtls",
        format!(
            "#!/bin/sh\necho \"jdtls ran with $*.\" >&2\nexec {:?} {:?}\n",
            super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
            script.to_str().unwrap()
        )
        .as_bytes(),
    );
    set_mode(&program, 0o755);
    let toml = format!("[lsp.servers.jdtls]\ncommand = [{program:?}, \"--jvm-arg=-Xmx1G\"]\n");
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

/// The directories of servers' data in the flow's state directory, by name.
fn directories(scratch: &Scratch) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(scratch.path().join("state/jdtls")) else {
        return Vec::new();
    };
    let mut all: Vec<_> = (entries.map(|entry| entry.unwrap().path()))
        .filter(|path| path.is_dir())
        .collect();
    all.sort();
    all
}

/// What the server is given for its data in `directory`.
fn given(directory: &Path) -> String {
    let at = directory.to_str().unwrap();
    format!("jdtls ran with --jvm-arg=-Xmx1G -configuration {at}/configuration -data {at}/data.")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_trusted_java_project_starts_its_server_and_a_restricted_one_does_not() {
    let scratch = Scratch::new("java-trust");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-java/App.java", b"class App {}\n");
    let other = scratch.write("proj-other/Main.java", b"class Main {}\n");
    let root = project(&scratch, "proj-java", &[]);
    project(&scratch, "proj-other", &[]);
    let mut app = visiting(&scratch, &other, &[&root], &rules(&[]));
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
    modeline_has(&mut app, "Java's server", "proj-java  lsp  ");
    let log = lsp_log_with(&mut app, "App.java", "answer: ", 1);
    assert_eq!(log.matches("jdtls ran with").count(), 1, "{log}");
    assert!(!log.contains("[jdtls proj-other]"), "{log}");
    // The settings it asks for are what `java` names, with no lookup of jars.
    assert!(log.contains("referencedLibraries"), "{log}");
    // The first ones name the file visited, by which it finds the folder of the sources.
    let uri = oso_lsp::uri::from_path(&file).unwrap();
    let options = log
        .lines()
        .find(|line| line.contains("initialize: "))
        .unwrap();
    assert!(options.contains(r#""settings":{"java":{"#), "{options}");
    let named = format!(r#""triggerFiles":["{uri}"]"#);
    assert!(options.contains(&named), "{options}");
    let made = directories(&scratch);
    let [directory] = &made[..] else {
        panic!("one directory: {made:?}");
    };
    assert!(log.contains(&given(directory)), "{log}");
    let kept = fs::read_to_string(directory.join("root")).unwrap();
    assert_eq!(Path::new(&kept), root);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn each_root_has_its_directory_and_one_in_use_gives_the_next() {
    let scratch = Scratch::new("java-dirs");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-one/One.java", b"class One {}\n");
    let other = scratch.write("proj-two/Two.java", b"class Two {}\n");
    let one = project(&scratch, "proj-one", &[]);
    let two = project(&scratch, "proj-two", &[]);
    let mut app = visiting(&scratch, &other, &[&one, &two], &rules(&[]));
    modeline_has(&mut app, "the first server", "proj-two  lsp  ");
    lsp_log_with(&mut app, "Two.java", "] initialized in ", 1);
    let first = directories(&scratch);
    app.open_file(&file);
    modeline_has(&mut app, "the second server", "proj-one  lsp  ");
    lsp_log_with(&mut app, "One.java", "] initialized in ", 2);
    let both = directories(&scratch);
    assert_eq!((first.len(), both.len()), (1, 2), "{both:?}");
    let mine = both.iter().find(|path| !first.contains(path)).unwrap();

    // While the server runs no one else can take its directory; once it has ended, the flow
    // does, as another oso would, and the next server goes beside it.
    let lock = fs::File::open(mine.join("lock")).unwrap();
    assert!(lock.try_lock().is_err(), "in use");
    app.run_command("lsp-shutdown", None).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while lock.try_lock().is_err() {
        assert!(std::time::Instant::now() < until, "still in use");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    app.run_command("lsp-start", None).unwrap();
    let mut next = mine.clone().into_os_string();
    next.push("-2");
    lsp_log_with(&mut app, "One.java", &given(Path::new(&next)), 1);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_rename_of_a_class_says_that_its_file_keeps_its_name() {
    let scratch = Scratch::new("java-rename");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-java/App.java", b"class App {}\n");
    let root = project(&scratch, "proj-java", &[]);
    let uri = oso_lsp::uri::from_path(&file).unwrap();
    let name = json!({"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 9}});
    let edit = json!({"changes": {uri: [{"range": name, "newText": "Tool"}]}});
    let rules = rules(&[
        json!({"method": "textDocument/prepareRename", "do": [{"reply": name}]}),
        json!({"method": "textDocument/rename", "do": [{"reply": edit}]}),
    ]);
    let mut app = visiting(&scratch, &file, &[&root], &rules);
    lsp_log_with(&mut app, "App.java", "] initialized in ", 1);
    app.send_keys("C-f C-f C-f C-f C-f C-f");
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-rename")));
    app.wait_for("the prompt", |state| {
        state["prompts"][0]["prompt"].as_str() == Some("Rename \u{2018}App\u{2019} to: ")
    });
    app.send_keys(&format!("{} RET", super::typing("Tool")));
    app.wait_for("the preview", |state| {
        state["buffer"]["name"] == "*lsp-rename*"
    });
    app.send_keys("y");
    app.wait_for("the word on the file", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("C-x s saves; the file is still named App.java"))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_saved_build_file_imports_nothing_and_the_command_does_from_that_file() {
    let scratch = Scratch::new("java-reload");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-java/App.java", b"class App {}\n");
    let build = scratch.write("proj-java/build.gradle", b"plugins { id 'java' }\n");
    let root = project(&scratch, "proj-java", &[]);
    let rules = json!({"log_answers": true, "rules": [
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2},
            "executeCommandProvider": {"commands": ["java.project.import"]},
        }}}]},
        {"method": "workspace/didChangeWatchedFiles", "do": [{"notify": {
            "method": "language/actionableNotification", "params": {
                "severity": 3,
                "message": "Words of the server's",
                "commands": [{"title": "Yes", "command": "java.projectConfiguration.status"}],
            },
        }}]},
        {"method": "workspace/executeCommand", "do": [{"reply": null}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]});
    let mut app = visiting(&scratch, &file, &[&root], &rules);
    lsp_log_with(&mut app, "App.java", "] initialized in ", 1);

    let echo_says = |app: &mut App, what: &str, words: &str| {
        app.wait_for(what, |state| state["echo"].as_str() == Some(words));
    };
    app.open_file(&build);
    app.wait_for("the build file's text", |state| {
        state["buffer"]["name"] == "build.gradle" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("C-e SPC C-x C-s");
    echo_says(
        &mut app,
        "the word on the build file",
        "jdtls: a build file changed; M-x java-reload-project imports it again",
    );
    let log = lsp_log_with(
        &mut app,
        "build.gradle",
        "told language/actionableNotification",
        1,
    );
    assert!(!log.contains("workspace/executeCommand"), "{log}");

    let command = super::typing("java-reload-project");
    app.send_keys(&format!("M-x {command} RET"));
    echo_says(
        &mut app,
        "the word on the import",
        "jdtls: importing the project again",
    );
    let import = r#"workspace/executeCommand: {"arguments":[],"command":"java.project.import"}"#;
    let log = lsp_log_with(&mut app, "build.gradle", import, 1);
    assert_eq!(log.matches("executeCommand: ").count(), 1, "{log}");
}

/// The URI of a library's class, with a path in it as the server's own have, and its text, whose
/// control and invisible characters are drawn and do nothing.
const CLASS: (&str, &str) = (
    "jdt://contents/java.base/java.lang/String.java?=/pathword%5C/x",
    "package java.lang;\n// libraryword \u{202e}\u{7}\nclass String {}\n",
);

/// Where `uri` is gone to: the class's name in [`CLASS`].
fn place(uri: &str) -> Value {
    json!({"uri": uri, "range": {
        "start": {"line": 2, "character": 6}, "end": {"line": 2, "character": 12},
    }})
}

/// The app at `App.java`, in a trusted project with a server that does `more`.
fn with_library(name: &str, more: impl Fn(&str) -> Vec<Value>) -> (Scratch, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let file = scratch.write(
        "proj-java/App.java",
        b"class App {\n  String s;\n  String t;\n}\n",
    );
    let root = project(&scratch, "proj-java", &[]);
    let uri = oso_lsp::uri::from_path(&file).unwrap();
    let mut app = visiting(&scratch, &file, &[&root], &rules(&more(&uri)));
    lsp_log_with(&mut app, "App.java", "] initialized in ", 1);
    (scratch, app)
}

fn shows(app: &mut App, name: &str) -> Value {
    app.wait_for(name, |state| state["buffer"]["name"] == name)
}

fn says(app: &mut App, words: &str) {
    app.wait_for(words, |state| state["echo"].as_str() == Some(words));
}

const SHOWN: &str = "String.java (java.base)";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_library_class_opens_read_only_and_m_comma_goes_back() {
    let (_scratch, mut app) = with_library("java-class", |here| {
        vec![
            json!({"method": "textDocument/definition", "do": [{"reply": [place(CLASS.0)]}]}),
            json!({"method": "java/classFileContents", "do": [{"reply": CLASS.1}]}),
            json!({"method": "textDocument/hover", "do": [{"reply": {"contents": "A string."}}]}),
            json!({"method": "textDocument/references", "do": [{"reply": [
                place(CLASS.0), place(CLASS.0), place(here),
            ]}]}),
        ]
    });
    let log = lsp_log_with(&mut app, "App.java", "initialize: ", 1);
    assert!(log.contains(r#""classFileContentsSupport":true"#), "{log}");
    assert!(log.contains(r#""scope":"projectOnly""#), "{log}");

    app.send_keys("C-n C-f C-f M-.");
    let state = shows(&mut app, SHOWN);
    assert_eq!(
        (&state["cursor"]["row"], &state["cursor"]["column"]),
        (&json!(2), &json!(6))
    );
    modeline_has(&mut app, "the server's mark", "lsp");
    let text = app.call("get-text", Some(json!({"start_row": 0, "rows": 9})));
    assert_eq!(text["rows"][2], "class String {}", "{text}");
    app.send_keys("x");
    let after = app.call("get-text", Some(json!({"start_row": 0, "rows": 9})));
    assert_eq!(after["rows"], text["rows"], "read-only");

    // The description works in it, and a definition in the class it shows stays there.
    app.send_keys("C-c C-d");
    app.wait_for("the description", |state| !state["hover"].is_null());
    app.send_keys("C-g C-a M-.");
    app.wait_for("the same class", |state| {
        state["buffer"]["name"] == SHOWN && state["cursor"]["column"] == 6
    });
    app.send_keys("M-, M-,");
    let state = shows(&mut app, "App.java");
    assert_eq!(
        (&state["cursor"]["row"], &state["cursor"]["column"]),
        (&json!(1), &json!(2))
    );
    app.send_keys("C-M-,");
    shows(&mut app, SHOWN);

    // `M-?` there lists the project's uses: here one, gone to.
    app.send_keys("M-?");
    let state = shows(&mut app, "App.java");
    assert_eq!(state["cursor"]["row"], 2);

    // The server gone, the text stays, and an ask says why there is none.
    app.run_command("lsp-shutdown", None).unwrap();
    app.wait_for("the server's end", |state| {
        let modeline = state["modeline"].as_str();
        modeline.is_some_and(|modeline| !modeline.contains("  lsp"))
    });
    app.run_command("lsp-go-back", None).unwrap();
    shows(&mut app, SHOWN);
    app.send_keys("M-.");
    says(
        &mut app,
        "The jdtls that gave this class has ended: go to the class again from a file",
    );
}

/// No URI of a server's is read as a path: only the server gets a class's back.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_crafted_uri_of_a_class_opens_no_file() {
    let (scratch, mut app) = with_library("java-crafted", |here| {
        let file = here.strip_prefix("file://").unwrap();
        let answer = |nth: u32, uri: &str| json!({"method": "textDocument/definition", "nth": nth, "do": [{"reply": place(uri)}]});
        vec![
            answer(1, &format!("jdt://{file}")),
            answer(2, &format!("jdt:{file}")),
            answer(3, &format!("jdt://contents/../../..{file}")),
            json!({"method": "java/classFileContents", "do": [{"reply": ""}]}),
        ]
    });
    drop(fs::write(
        scratch.path().join("proj-java/Other.java"),
        "class Other {}\n",
    ));
    for words in [
        "No definition found",
        "No definition found",
        "jdtls: definition failed: it has no text of that class",
    ] {
        app.send_keys("C-f M-.");
        says(&mut app, words);
    }
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "App.java");
}

/// The author's answer of 2026-12-25: an agent reads no library's class, in no way it has.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_gets_nothing_of_a_library_class() {
    let (_scratch, mut app) = with_library("java-class-agent", |_| {
        vec![
            json!({"method": "textDocument/definition", "do": [{"reply": place(CLASS.0)}]}),
            json!({"method": "java/classFileContents", "do": [{"reply": CLASS.1}]}),
        ]
    });
    let mut agent = super::agent::let_in(&mut app);
    // Its own jump says so and shows nothing.
    agent
        .run("lsp-find-definition", None, "look")
        .expect("it asks");
    says(
        &mut app,
        "The definition is in a library's class, which agents do not read",
    );
    assert_eq!(app.state()["buffer"]["name"], "App.java");

    app.send_keys("C-f M-.");
    let state = shows(&mut app, SHOWN);
    let (buffer, window) = (&state["buffer"]["id"], &state["window"]["id"]);
    // The channel waits while the person types.
    std::thread::sleep(std::time::Duration::from_millis(1300));
    for (method, params) in [
        ("state", None),
        ("screen", None),
        ("picture", None),
        ("picture", Some(json!({"window": window}))),
        ("text", Some(json!({"buffer": buffer}))),
        ("text", Some(json!({"region": true}))),
        ("diagnostics", Some(json!({"buffer": buffer}))),
    ] {
        let shown = format!("{:?}", agent.call(method, params.clone()));
        for word in [
            "libraryword",
            "class String",
            "java.lang",
            "pathword",
            "java.base",
        ] {
            assert!(!shown.contains(word), "{method} {params:?}: {shown}");
        }
    }
    let ran = agent.run("lsp-find-definition", None, "look");
    assert!(!format!("{ran:?}").contains("libraryword"), "{ran:?}");
    says(&mut app, "A library's class is the person's alone");
}
