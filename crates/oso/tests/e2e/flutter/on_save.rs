//! The person's saves reload the app that runs, in the running app (ADR 0343, step 8).
//!
//! Must not depend on: a Flutter SDK. The fake says with which reason it was asked, and holds its build
//! and its answers while the package has a file that says so, so that no step here is a race.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::agent::let_in;
use super::{App, Flow, echo_is, label, listed, quit, run_on_macos, typing, windows};

/// How long the channel waits after the person's last key, and a moment more.
const AFTER_TYPING: Duration = Duration::from_millis(1200);

/// The package's directory, with two Dart files.
fn package(flow: &Flow) -> PathBuf {
    let package = (flow.file.parent().and_then(Path::parent)).expect("a package");
    for file in ["main.dart", "two.dart"] {
        fs::write(package.join("lib").join(file), "// text\n").expect("the file");
    }
    package.to_owned()
}

/// Waits until the tool was asked for `count` reloads by saves.
fn asked(flow: &Flow, count: usize) {
    let started = Instant::now();
    let saves = || flow.asked().matches("app.restart save").count();
    while saves() < count {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{}",
            flow.asked()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(saves(), count, "{}", flow.asked());
}

fn visit(app: &mut App, name: &str) {
    app.send_keys(&format!("C-x C-f {} RET", typing(name)));
    is_visited(app, name);
}

/// Waits until the file `name` is loaded and its project is known, which is found off the UI thread: until then
/// oso takes the project for one that is not trusted, and a save reloads nothing.
fn is_visited(app: &mut App, name: &str) {
    app.wait_for(name, |state| {
        state["buffer"]["name"] == name
            && state["buffer"]["loading"] != json!(true)
            && modeline(state).contains("  proj-flutter  ")
    });
}

fn is_written(app: &mut App) {
    app.wait_for("the file written", |state| {
        state["buffer"]["modified"] == false
    });
}

fn is_reloaded(app: &mut App) {
    app.wait_for("the reload to be done", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Reloaded app in "))
    });
}

fn modeline(state: &Value) -> &str {
    state["modeline"].as_str().unwrap_or_default()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_reloads_the_app_once_it_can_and_many_saves_are_one_reload() {
    let flow = Flow::new("flutter-save");
    let package = package(&flow);
    fs::write(package.join("building"), "").expect("the mark");
    let mut app = flow.start();
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
    app.wait_for("the choice of a device", |state| {
        listed(state, 3) && label(state) == "Device: "
    });
    app.send_keys(&format!("{} RET", typing("macos")));
    echo_is(&mut app, "flutter run on macOS\u{2026}");

    // A save during the first build waits until the app runs.
    visit(&mut app, "main.dart");
    app.send_keys("SPC C-x C-s");
    is_written(&mut app);
    assert!(!flow.asked().contains("app.restart"), "{}", flow.asked());
    fs::write(package.join("held"), "").expect("the mark");
    fs::remove_file(package.join("building")).expect("the mark");
    asked(&flow, 1);

    // Two more while that reload runs are one after it, whose answer comes with no hold.
    app.send_keys("SPC C-x C-s");
    is_written(&mut app);
    visit(&mut app, "two.dart");
    app.send_keys("SPC C-x C-s");
    is_written(&mut app);
    asked(&flow, 1);
    fs::remove_file(package.join("held")).expect("the mark");
    asked(&flow, 2);
    is_reloaded(&mut app);

    // `C-x s` writes both, and they are one.
    app.send_keys(&format!(
        "SPC C-x b {} RET SPC C-x s !",
        typing("main.dart")
    ));
    is_written(&mut app);
    asked(&flow, 3);
    is_reloaded(&mut app);

    // A file that is no Dart file reloads nothing, nor does any once it is turned off. The one by
    // hand comes after what those saves would have asked for.
    visit(&mut app, "notes.txt");
    app.send_keys("SPC C-x C-s");
    is_written(&mut app);
    app.send_keys("C-c f s");
    echo_is(&mut app, "A save reloads no Flutter app");
    app.send_keys(&format!("C-x b {} RET SPC C-x C-s", typing("main.dart")));
    is_written(&mut app);
    app.send_keys("C-c f r");
    is_reloaded(&mut app);
    asked(&flow, 3);
    assert_eq!(flow.asked().matches("app.restart manual").count(), 1);
    assert_eq!(windows(&app.state()), 1, "nothing failed");
    quit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_s_reload_that_fails_shows_the_log_at_the_first_failure_in_a_row() {
    let flow = Flow::new("flutter-save-fails");
    let package = package(&flow);
    let mut app = flow.start();
    run_on_macos(&mut app);
    visit(&mut app, "main.dart");
    let failed = "app: reload failed: made-up refusal";

    fs::write(package.join("broken"), "").expect("the mark");
    app.send_keys("SPC C-x C-s");
    echo_is(&mut app, failed);
    let state = app.wait_for("the log shown", |state| windows(state) == 2);
    assert_eq!(state["buffer"]["name"], "main.dart", "and not selected");

    // Closed, it stays closed while the reloads go on failing.
    app.send_keys("C-x 1 SPC C-x C-s");
    asked(&flow, 2);
    echo_is(&mut app, failed);
    let state = app.state();
    assert_eq!(windows(&state), 1, "the person closed it");
    assert!(
        modeline(&state).contains("flutter: reload failed"),
        "{state}"
    );

    fs::remove_file(package.join("broken")).expect("the mark");
    app.send_keys("SPC C-x C-s");
    is_reloaded(&mut app);
    let state = app.state();
    assert!(modeline(&state).contains("flutter: macOS"), "{state}");
    assert_eq!(windows(&state), 1);

    // The next failure is a first one again.
    fs::write(package.join("broken"), "").expect("the mark");
    app.send_keys("SPC C-x C-s");
    app.wait_for("the log shown again", |state| windows(state) == 2);
    quit(app);
}

/// The person looked at the log where they type now: a window that showed a buffer before is otherwise the first to show it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_s_failed_reload_never_takes_the_window_that_the_person_types_in() {
    let flow = Flow::new("flutter-save-types");
    let package = package(&flow);
    let mut app = flow.start();
    run_on_macos(&mut app);
    visit(&mut app, "main.dart");
    app.send_keys(&format!(
        "C-x b {} SPC {} RET",
        typing("*flutter:"),
        typing("app*")
    ));
    app.wait_for("the log here", |state| {
        state["buffer"]["name"] == "*flutter: app*"
    });
    app.send_keys(&format!("C-x b {} RET", typing("main.dart")));

    fs::write(package.join("broken"), "").expect("the mark");
    app.send_keys("SPC C-x C-s");
    echo_is(&mut app, "app: reload failed: made-up refusal");
    app.send_keys("x y");
    let state = app.wait_for("the log beside", |state| windows(state) == 2);
    assert_eq!(state["buffer"]["name"], "main.dart", "{state}");
    assert_eq!(state["text"]["rows"][0], " xy// text", "{state}");
    quit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_s_save_waits_for_the_person_s_next_one_or_for_any_reload() {
    let flow = Flow::new("flutter-save-agent");
    package(&flow);
    let mut app = flow.start();
    run_on_macos(&mut app);
    visit(&mut app, "main.dart");
    let mut agent = let_in(&mut app);
    let mut saves = |app: &mut App| {
        let text = json!({ "name": "insert", "arg": "// a\n", "reach": "change" });
        agent.call("run", Some(text)).expect("the text");
        let saved = agent.run("save-buffer", None, "change").expect("the save");
        assert_eq!(
            saved["waits"], "reload waits for the person in main.dart",
            "{saved}"
        );
        app.wait_for("the header to say so", |state| {
            modeline(state).contains("waits: reload")
        });
    };
    saves(&mut app);
    assert!(!flow.asked().contains("app.restart"), "{}", flow.asked());

    // The person's save there lets it go, with nothing new to write.
    app.send_keys("C-x C-s");
    is_reloaded(&mut app);
    asked(&flow, 1);
    assert!(!modeline(&app.state()).contains("waits"));

    // And so does a reload by hand, which takes the file from the disk.
    std::thread::sleep(AFTER_TYPING);
    saves(&mut app);
    app.send_keys("C-c f r");
    app.wait_for("nothing to wait", |state| {
        !modeline(state).contains("waits")
    });
    is_reloaded(&mut app);
    asked(&flow, 1);
    assert_eq!(flow.asked().matches("app.restart manual").count(), 1);
    quit(app);
}

/// Waits until the tests were started `count` times in all.
fn tested(flow: &Flow, count: usize) {
    let started = Instant::now();
    let runs = || flow.asked().lines().filter(|line| *line == "test").count();
    while runs() < count {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{}",
            flow.asked()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(runs(), count, "{}", flow.asked());
}

fn ended(state: &Value) -> bool {
    !modeline(state).contains("run 0:")
}

/// Lets the tests that `testing` holds end, and takes the line that says so away with a key. The state has no
/// header while that line stands, as agents are not told it, and it goes by itself only where the window is seen,
/// which CI's on Linux is not.
fn let_tests_end(app: &mut App, package: &Path) {
    fs::remove_file(package.join("testing")).expect("the mark");
    app.wait_for("the run's end", ended);
    app.send_keys("C-g");
}

/// Waits until the header says that the reload and the tests failed, with the file still selected.
fn both_failed(app: &mut App) {
    let state = app.wait_for("both failures", |state| {
        modeline(state).contains("flutter: reload failed  tests on save  \u{2717} ")
    });
    assert_eq!(state["buffer"]["name"], "main.dart", "{state}");
}

/// Visits the file `name` of the package's `lib`, from whatever is selected.
fn visit_at(app: &mut App, package: &Path, name: &str) {
    let path = format!("{}/lib/{name}", package.display());
    app.send_keys(&format!("C-x C-f {} RET", typing(&path)));
    is_visited(app, name);
}

/// An app that runs, and the package's tests, which ran once and run at each save now (ADR 0361, step 9c).
fn with_tests(flow: &Flow) -> (PathBuf, App) {
    let package = package(flow);
    let pubspec = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n";
    fs::write(package.join("pubspec.yaml"), pubspec).expect("the file");
    fs::create_dir(package.join("test")).expect("the directory");
    let test = "void main() {\n  test('adds', () {});\n}\n";
    fs::write(package.join("test/a_test.dart"), test).expect("the file");
    let mut app = flow.start();
    run_on_macos(&mut app);

    app.send_keys(&format!(
        "C-x C-f {} RET",
        typing(&format!("{}/test/a_test.dart", package.display()))
    ));
    is_visited(&mut app, "a_test.dart");
    // oso says to try again while it does not know the file's tests yet.
    let started = Instant::now();
    loop {
        app.send_keys("C-c c f");
        let state = app.wait_for("the command, or why there is none", |state| {
            listed(state, 1) || state["echo"].as_str().is_some_and(|echo| !echo.is_empty())
        });
        if listed(&state, 1) {
            break;
        }
        let late = started.elapsed() > Duration::from_secs(20);
        let why = state["echo"].to_string();
        assert!(!late && why.contains("not known yet"), "{why}");
    }
    app.send_keys("RET");
    tested(flow, 1);
    app.wait_for("the run's end", ended);
    app.send_keys("C-c c s");
    app.wait_for("the header to say both", |state| {
        modeline(state).contains("flutter: macOS  tests on save  ")
    });
    (package, app)
}

/// With the tests at each save too, a save asks for both, and neither waits for the other.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_reloads_the_app_and_runs_the_tests_beside_each_other() {
    let flow = Flow::new("flutter-save-tests");
    let (package, mut app) = with_tests(&flow);

    // Both go on at once.
    visit_at(&mut app, &package, "main.dart");
    for mark in ["held", "testing"] {
        fs::write(package.join(mark), "").expect("the mark");
    }
    app.send_keys("SPC C-x C-s");
    asked(&flow, 1);
    tested(&flow, 2);
    app.wait_for("the header to say all three", |state| {
        modeline(state).contains("flutter: macOS  tests on save  run 0:")
    });
    fs::remove_file(package.join("held")).expect("the mark");
    is_reloaded(&mut app);
    assert!(modeline(&app.state()).contains("run 0:"), "the tests go on");
    fs::remove_file(package.join("testing")).expect("the mark");
    app.wait_for("the run's end", ended);

    // What an agent's save leaves is both, and the person's save there lets both go.
    let mut agent = let_in(&mut app);
    let text = json!({ "name": "insert", "arg": "// a\n", "reach": "change" });
    agent.call("run", Some(text)).expect("the text");
    let saved = agent.run("save-buffer", None, "change").expect("the save");
    assert_eq!(
        saved["waits"], "tests, reload waits for the person in main.dart",
        "{saved}"
    );
    app.send_keys("C-x C-s");
    asked(&flow, 2);
    tested(&flow, 3);
    app.wait_for("the run's end", ended);

    // Code that does not compile fails both, and the header keeps both, whichever fails first: here the reload.
    for mark in ["broken", "testing"] {
        fs::write(package.join(mark), "").expect("the mark");
    }
    app.send_keys("SPC C-x C-s");
    app.wait_for("the reload's failure", |state| {
        modeline(state).contains("flutter: reload failed  tests on save  run 0:")
    });
    let_tests_end(&mut app, &package);
    both_failed(&mut app);

    fs::remove_file(package.join("broken")).expect("the mark");
    fs::write(package.join("testing"), "").expect("the mark");
    app.send_keys("SPC C-x C-s");
    asked(&flow, 4);
    tested(&flow, 5);
    is_reloaded(&mut app);
    let_tests_end(&mut app, &package);
    app.wait_for("no failure", |state| {
        let line = modeline(state);
        line.contains("flutter: macOS  tests on save  ") && !line.contains('\u{2717}')
    });

    // Here the tests, whose output is in view until the reload's log takes its window. The reload's words take
    // the place of the line that says the tests' end.
    for mark in ["broken", "testing", "held"] {
        fs::write(package.join(mark), "").expect("the mark");
    }
    app.send_keys("SPC C-x C-s");
    app.wait_for("the tests to go on", |state| !ended(state));
    fs::remove_file(package.join("testing")).expect("the mark");
    app.wait_for("the run's end", ended);
    fs::remove_file(package.join("held")).expect("the mark");
    both_failed(&mut app);
    quit(app);
}

/// With another file unsaved only the app reloads, and why the tests did not run stays after that.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_reload_s_end_says_too_why_the_tests_of_its_save_did_not_run() {
    let flow = Flow::new("flutter-save-untested");
    let (package, mut app) = with_tests(&flow);
    visit_at(&mut app, &package, "main.dart");
    visit_at(&mut app, &package, "two.dart");
    app.send_keys(&format!("SPC C-x b {} RET", typing("main.dart")));
    fs::write(package.join("held"), "").expect("the mark");
    let why = "two.dart is not saved";
    let says = |app: &mut App, first: &str| {
        app.wait_for("why no tests ran", |state| {
            (state["echo"].as_str()).is_some_and(|echo| {
                echo.starts_with(first) && echo.contains("Tests not run: ") && echo.contains(why)
            })
        });
    };
    app.send_keys("SPC C-x C-s");
    says(&mut app, "Tests not run: ");
    fs::remove_file(package.join("held")).expect("the mark");
    says(&mut app, "Reloaded app in ");
    asked(&flow, 1);
    // A reload that fails says so first.
    fs::write(package.join("broken"), "").expect("the mark");
    app.send_keys("SPC C-x C-s");
    says(&mut app, "app: reload failed: made-up refusal. ");
    fs::remove_file(package.join("broken")).expect("the mark");
    app.send_keys(&format!("C-x 1 C-x b {} RET C-x C-s", typing("two.dart")));
    // The tests' end may take the reload's words away, so only what ran is looked at.
    asked(&flow, 3);
    tested(&flow, 2);
    quit(app);
}
