//! Flutter in the running app (ADR 0343, steps 6 and 7): the device chosen from what `flutter
//! daemon` tells is kept over a restart, an emulator chosen is started and becomes the device,
//! and `flutter-forget` empties what is kept; an app runs on the device chosen, writes in its
//! log, and ends when asked and with oso; the arguments given it are kept, and agents read its log
//! unless they may hold a secret; the menu shows once a package is visited, and `flutter pub get`'s
//! words when it fails. `flutter` is the dev-only `fake-flutter`, in a made-up
//! SDK that the project's `.fvm` link leads to, with a home and a version manager's directory of
//! the flow's own: no real SDK, device or emulator is reached.
//!
//! Must not depend on: the app's internals, or what the tests of the reader, the daemon's thread
//! and the kept file check.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::config::set_mode;
use super::harness::{App, Scratch};
use super::starts::{project, record_line};
use super::typing;

mod on_save;

/// A trusted project with a package in `packages/app`, whose link leads to the made-up SDK.
pub(super) struct Flow {
    pub(super) scratch: Scratch,
    config: PathBuf,
    pub(super) file: PathBuf,
    pub(super) sdk: PathBuf,
    /// More variables oso starts with.
    pub(super) more: Vec<(&'static str, PathBuf)>,
}

impl Flow {
    pub(super) fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let sdk = scratch.path().join("home/fvm/versions/9.9.9");
        // A copy, which finds what is beside it by its own path.
        let program = scratch.write("home/fvm/versions/9.9.9/bin/flutter", b"");
        fs::copy(
            super::harness::bin(env!("CARGO_BIN_EXE_fake-flutter")),
            &program,
        )
        .expect("the fake is there");
        set_mode(&program, 0o755);
        let file = scratch.write("proj-flutter/packages/app/lib/notes.txt", b"text\n");
        scratch.write("proj-flutter/packages/app/pubspec.yaml", b"name: app\n");
        let root = project(&scratch, "proj-flutter", &[]);
        fs::create_dir(root.join(".fvm")).expect("the link's directory");
        std::os::unix::fs::symlink(&sdk, root.join(".fvm/flutter_sdk")).expect("the link");
        // No Dart server: one that this machine has must not start here.
        let config = scratch.write("conf/config.toml", b"[lsp.servers.dart]\nenabled = false\n");
        let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
        set_mode(&scratch.path().join("conf"), 0o700);
        set_mode(&config, 0o644);
        set_mode(&record, 0o600);
        Self {
            scratch,
            config,
            file,
            sdk,
            more: Vec::new(),
        }
    }

    /// Starts oso at the package's file, and waits for Flutter's commands.
    pub(super) fn start(&self) -> App {
        let mut app = self.start_at(&self.file);
        app.wait_for("Flutter's commands", |state| !hides_flutter(state));
        app
    }

    fn start_at(&self, file: &Path) -> App {
        let home = self.scratch.path().join("home");
        let cache = home.join("fvm");
        // No SDK of this machine's: a flow that has a made-up one names it after this.
        let none = home.join("no-android-sdk");
        let mut set = vec![
            ("OSO_DEV_ANDROID_SDK", none.as_os_str()),
            ("HOME", home.as_os_str()),
            ("FVM_CACHE_PATH", cache.as_os_str()),
        ];
        set.extend(self.more.iter().map(|(name, at)| (*name, at.as_os_str())));
        let mut app =
            App::start_with_file_config_and_env(file, self.scratch.path(), &self.config, &set);
        app.wait_until_ready();
        // The project is found off the UI thread, and its trust with it.
        app.wait_for("the trusted project in the modeline", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("  proj-flutter  1:0"))
        });
        app
    }

    /// What the fake was asked so far.
    pub(super) fn asked(&self) -> String {
        fs::read_to_string(self.sdk.join("bin/fake-flutter.log")).unwrap_or_default()
    }
}

fn hides_flutter(state: &Value) -> bool {
    (state["hidden_commands"].as_array()).is_some_and(|names| names.contains(&json!("flutter")))
}

/// Quits `app` as the person does, its records written.
pub(super) fn quit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

pub(super) fn label(state: &Value) -> &str {
    state["prompts"][0]["prompt"].as_str().unwrap_or_default()
}

pub(super) fn listed(state: &Value, count: usize) -> bool {
    let completion = &state["prompts"][0]["completion"];
    completion["pending"] == json!(false)
        && (completion["rows"].as_array()).is_some_and(|rows| rows.len() == count)
}

/// Opens the prompt, and gives the state once it lists `count` rows and its label is `wanted`.
pub(super) fn devices(app: &mut App, count: usize, wanted: &str) -> Value {
    app.send_keys(&format!("M-x {} RET", typing("flutter-select-device")));
    app.wait_for("the devices listed", |state| {
        listed(state, count) && label(state) == wanted
    })
}

pub(super) fn echo_is(app: &mut App, wanted: &str) {
    let what = format!("{wanted:?} in the echo area");
    app.wait_for(&what, |state| state["echo"] == wanted);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_device_chosen_is_kept_over_a_restart_and_forgotten_for_good() {
    let flow = Flow::new("flutter-device");
    let mut app = flow.start();
    let state = devices(&mut app, 3, "Device: ");
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["macOS", "iPhone 16", "Pixel 8"])
    );
    app.send_keys(&format!("{} RET", typing("iphone")));
    echo_is(&mut app, "app runs on iPhone 16");
    quit(app);

    let mut app = flow.start();
    // No Flutter tool runs until the person asks for it.
    assert_eq!(flow.asked().matches("started").count(), 1);
    devices(&mut app, 3, "Device (now iPhone 16): ");
    app.send_keys("C-g");
    app.send_keys(&format!("M-x {} RET", typing("flutter-forget")));
    echo_is(&mut app, "Forgot the device and arguments of app");
    devices(&mut app, 3, "Device: ");
    app.send_keys("C-g");
    quit(app);

    let mut app = flow.start();
    devices(&mut app, 3, "Device: ");
    app.send_keys("C-g");
    let kept = fs::read_to_string(flow.scratch.path().join("state/flutter/projects"));
    assert!(!kept.expect("the file").contains("iPhone"));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_chosen_starts_and_becomes_the_device_and_the_daemon_ends_with_oso() {
    let flow = Flow::new("flutter-emulator");
    let mut app = flow.start();
    devices(&mut app, 3, "Device: ");
    app.send_keys(&format!("{} RET", typing("pixel")));
    echo_is(&mut app, "app runs on Pixel 8");
    // It is a device now, so no longer an emulator to start.
    devices(&mut app, 3, "Device (now Pixel 8): ");
    app.send_keys("C-g");
    let asked = flow.asked();
    assert_eq!(asked.matches("emulator.launch").count(), 1, "{asked}");
    assert_eq!(asked.matches("started").count(), 1, "{asked}");
    let pid = daemon(&flow.sdk);
    assert!(pid.is_some(), "the daemon runs");
    quit(app);
    let started = Instant::now();
    while daemon(&flow.sdk).is_some() {
        assert!(started.elapsed() < Duration::from_secs(10), "it goes on");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process of the SDK's `flutter daemon`, if one runs.
fn daemon(sdk: &Path) -> Option<String> {
    running(sdk, "daemon")
}

/// The process of the SDK's `flutter` whose arguments end in `last`, if one runs.
fn running(sdk: &Path, last: &str) -> Option<String> {
    let pattern = format!("{} .*{last}$", sdk.join("bin/flutter").to_str()?);
    let found = super::harness::output_of("pgrep", &["-f", &pattern]).ok()?;
    found.lines().next().map(str::to_owned)
}

/// Waits until the app the flow runs on macOS has gone.
fn wait_until_the_app_is_gone(flow: &Flow) {
    let started = Instant::now();
    // With the arguments it was given.
    while running(&flow.sdk, "-d macos.*").is_some() {
        assert!(started.elapsed() < Duration::from_secs(10), "it goes on");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs the package's app on macOS, chosen in the prompt that opens, as there are two devices.
fn run_on_macos(app: &mut App) {
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
    app.wait_for("the choice of a device", |state| {
        listed(state, 3) && label(state) == "Device: "
    });
    app.send_keys(&format!("{} RET", typing("macos")));
    echo_is(app, "app runs on macOS");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_app_runs_on_the_device_chosen_writes_its_log_and_ends_when_asked() {
    let flow = Flow::new("flutter-run");
    let mut app = flow.start();
    run_on_macos(&mut app);
    assert!(running(&flow.sdk, "macos").is_some());
    let state = app.state();
    assert_eq!(windows(&state), 1, "the log is not shown by itself");

    // One a project: nothing is started again.
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
    echo_is(
        &mut app,
        "app runs on macOS already: M-x flutter-hot-reload or flutter-quit",
    );
    assert_eq!(flow.asked().matches("run macos").count(), 1);

    app.send_keys(&format!("M-x {} RET", typing("flutter-show-log")));
    app.wait_for("the log in another window", |state| windows(state) == 2);
    app.send_keys("C-x o");
    let state = app.wait_for("the log selected, with the app's first words", |state| {
        state["buffer"]["name"] == "*flutter: app*" && state["text"]["rows"][2] != Value::Null
    });
    // This socket shows it to the flow; the agent channel withholds it.
    assert_eq!(
        state["text"]["rows"],
        json!([
            "Launching lib/main.dart in debug mode...",
            "Building the app...",
            "hello, debugged at http://127.0.0.1:52345",
            "",
        ]),
        "the debugger's token is cut"
    );
    assert!(!state.to_string().contains("tOkEn"), "{state}");
    app.send_keys("q");
    app.wait_for("the log's window gone", |state| windows(state) == 1);

    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "app stopped");
    wait_until_the_app_is_gone(&flow);
    assert_eq!(flow.asked().matches("app.stop").count(), 1);

    // The device is kept, so the next run asks nothing.
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
    echo_is(&mut app, "app runs on macOS");
    quit(app);
    wait_until_the_app_is_gone(&flow);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_reload_that_fails_shows_the_log_whose_places_open_and_a_later_one_works() {
    let flow = Flow::new("flutter-reload");
    let package = flow
        .file
        .parent()
        .and_then(Path::parent)
        .expect("a package");
    fs::write(package.join("lib/main.dart"), "one\ntwo words\n").expect("the file");
    fs::create_dir(package.join(".dart_tool")).expect("the directory");
    let packages = json!({"configVersion": 2, "packages": [
        {"name": "app", "rootUri": "../", "packageUri": "lib/"},
    ]});
    let config = package.join(".dart_tool/package_config.json");
    fs::write(config, packages.to_string()).expect("the configuration");
    let mut app = flow.start();
    run_on_macos(&mut app);

    app.send_keys(&format!("M-x {} RET", typing("flutter-hot-reload")));
    app.wait_for("the reload to be done", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Reloaded app in "))
    });
    assert_eq!(windows(&app.state()), 1, "nothing failed");

    fs::write(package.join("broken"), "").expect("the mark");
    app.send_keys(&format!("M-x {} RET", typing("flutter-hot-restart")));
    echo_is(&mut app, "app: restart failed: made-up refusal");
    let state = app.wait_for("the log shown", |state| windows(state) == 2);
    assert_eq!(state["buffer"]["name"], "notes.txt", "and not selected");

    // The place opens in the log's window, and `M-,` goes back.
    app.send_keys("C-x o");
    app.wait_for("the log selected", |state| {
        state["buffer"]["name"] == "*flutter: app*"
    });
    app.send_keys("M-< n RET");
    let state = app.wait_for("the file at its place", |state| {
        state["buffer"]["name"] == "main.dart" && state["cursor"]["row"] == 1
    });
    assert_eq!(state["cursor"]["column"], 2, "{}", state["cursor"]);
    let line = state["modeline"].as_str().expect("a modeline");
    assert!(line.contains("flutter: reload failed"), "{line}");
    app.send_keys("M-,");
    app.wait_for("the log again", |state| {
        state["buffer"]["name"] == "*flutter: app*"
    });

    fs::remove_file(package.join("broken")).expect("the mark");
    app.send_keys("r");
    app.wait_for("the reload from the log", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Reloaded app in "))
    });
    assert_eq!(flow.asked().matches("app.restart").count(), 3);
    quit(app);
    wait_until_the_app_is_gone(&flow);
}

/// Asks to run the app with arguments, and gives the state once their prompt is open.
fn arguments(app: &mut App) -> Value {
    app.send_keys(&format!("C-u M-x {} RET", typing("flutter-run")));
    app.wait_for("the arguments' prompt", |state| {
        label(state) == "Arguments of flutter run: "
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn arguments_are_kept_and_agents_read_the_log_unless_they_may_hold_a_secret() {
    let flow = Flow::new("flutter-arguments");
    let kept = || fs::read_to_string(flow.scratch.path().join("state/flutter/projects"));
    let mut app = flow.start();
    assert_eq!(arguments(&mut app)["prompts"][0]["text"], "");
    // A line not taken comes back, to be put right.
    app.send_keys(&format!("{} SPC x RET", typing("-d")));
    let state = app.wait_for("the refusal in the prompt", |state| {
        (state["prompts"][0]["message"].as_str())
            .is_some_and(|said| said.starts_with("-d is not taken here"))
    });
    assert_eq!(label(&state), "Arguments of flutter run: ");
    assert_eq!(state["prompts"][0]["text"], "-d x");
    app.send_keys(&format!("C-a C-k {} RET", typing("--flavor")));
    echo_is(&mut app, "Looking for the device…");
    app.wait_for("the choice of a device", |state| {
        listed(state, 3) && label(state) == "Device: "
    });
    app.send_keys(&format!("{} RET", typing("macos")));
    echo_is(&mut app, "app runs on macOS");
    assert!(
        flow.asked().contains("run macos --flavor\n"),
        "{}",
        flow.asked()
    );

    // An agent let in reads the log, but ends nothing.
    let mut agent = let_in(&mut app);
    app.send_keys(&format!("M-x {} RET", typing("flutter-show-log")));
    app.wait_for("the log in another window", |state| windows(state) == 2);
    app.send_keys("C-x o");
    let state = app.wait_for("the log selected", |state| {
        state["buffer"]["name"] == "*flutter: app*"
    });
    let log = json!({ "buffer": state["buffer"]["id"] });
    let text = agent.call("text", Some(log.clone())).expect("the log");
    assert!(text.to_string().contains("Given --flavor"), "{text}");
    assert!(!text.to_string().contains("tOkEn"), "{text}");
    let line = app.state()["modeline"].to_string();
    assert!(!line.contains("private"), "{line}");
    agent.run("flutter-quit", None, "change").unwrap_err();
    assert_eq!(flow.asked().matches("app.stop").count(), 0);
    app.send_keys("C-x o");
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "app stopped");

    // The kept ones are there to edit. A value is not kept on disk, and no agent reads that run.
    assert_eq!(arguments(&mut app)["prompts"][0]["text"], "--flavor");
    app.send_keys(&format!("SPC {} RET", typing("--dart-define=KEY=hunter2")));
    echo_is(&mut app, "app runs on macOS");
    assert!(flow.asked().contains("--dart-define=KEY=hunter2"));
    assert!(!kept().expect("the file").contains("hunter2"));
    let refused = agent.call("text", Some(log)).unwrap_err();
    assert!(refused.contains("only the person reads"), "{refused}");
    app.send_keys("C-x o");
    app.wait_for("the header to say so", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("private"))
    });
    quit(app);
    wait_until_the_app_is_gone(&flow);

    // So after a restart there are none.
    let mut app = flow.start();
    assert_eq!(arguments(&mut app)["prompts"][0]["text"], "");
    app.send_keys("C-g");
    quit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_menu_shows_once_a_package_is_visited_and_pub_get_its_words_when_it_fails() {
    let flow = Flow::new("flutter-menu");
    let root = flow.scratch.path().join("proj-flutter");
    // A trusted project's file that is in no package.
    let plain = flow.scratch.write("proj-flutter/plain.txt", b"text\n");
    let mut app = flow.start_at(&plain);
    app.send_keys("C-c f");
    let state = app.state();
    assert!(hides_flutter(&state) && state["menu"].is_null(), "{state}");
    assert_eq!(flow.asked(), "", "a look starts nothing");
    let file = typing("packages/app/lib/notes.txt");
    app.send_keys(&format!("C-x C-f {file} RET"));
    app.wait_for("Flutter's commands", |state| !hides_flutter(state));

    app.send_keys("C-c f");
    app.wait_for("the menu", |state| state["menu"] == "flutter");
    app.send_keys("g");
    app.wait_for("the packages got", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.starts_with("app: flutter pub get done in "))
    });
    assert_eq!(windows(&app.state()), 1, "nothing failed");

    // Its words show, not selected, and no agent reads them.
    fs::write(root.join("packages/app/unresolved"), "").expect("the mark");
    let mut agent = let_in(&mut app);
    app.send_keys("C-c f g");
    let state = app.wait_for("the output shown", |state| windows(state) == 2);
    assert_eq!(state["buffer"]["name"], "notes.txt");
    assert!(
        (state["echo"].as_str())
            .is_some_and(|echo| echo.starts_with("app: flutter pub get failed (")),
        "{}",
        state["echo"]
    );
    app.send_keys("C-x o");
    let state = app.wait_for("the output selected", |state| {
        state["buffer"]["name"] == "*flutter pub get: app*"
    });
    assert!(state["text"].to_string().contains("https://pub.example"));
    let seen = agent.call("state", None).expect("the state");
    assert!(!seen.to_string().contains("pub.example"), "{seen}");
    let output = json!({ "buffer": state["buffer"]["id"] });
    agent.call("text", Some(output)).unwrap_err();
    assert_eq!(flow.asked(), "pub get\npub get\n", "and no daemon");
    quit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_c_names_the_app_that_runs_and_ends_it() {
    let flow = Flow::new("flutter-exit");
    let mut app = flow.start();
    run_on_macos(&mut app);
    app.send_keys("C-x C-c");
    app.wait_for("the question", |state| {
        label(state) == "1 Flutter app runs in *flutter: app*; exit anyway? (y, n or w)"
    });
    app.send_keys("y");
    app.wait_for_exit();
    wait_until_the_app_is_gone(&flow);
    assert_eq!(flow.asked().matches("app.stop").count(), 1, "it was asked");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_names_the_app_that_runs_and_ends_it() {
    let flow = Flow::new("flutter-restart");
    let mut old = flow.start();
    run_on_macos(&mut old);
    let before = old.instances_beside();
    old.send_keys(&format!("M-x {} RET", typing("oso-restart")));
    old.wait_for("the question", |state| {
        label(state) == "a Flutter app runs in *flutter: app*; restart anyway? (y or n)"
    });
    old.send_keys("y");
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    wait_until_the_app_is_gone(&flow);
    assert_eq!(flow.asked().matches("app.stop").count(), 1, "it was asked");
}

pub(super) fn windows(state: &Value) -> usize {
    state["windows"].as_array().map_or(0, Vec::len)
}
