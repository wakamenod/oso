//! oso's fake `flutter`, for tests only (ADR 0343): it speaks the protocol of `flutter daemon` and
//! of `flutter run --machine` on its standard streams as Flutter's tool does, with made-up
//! devices, emulators and apps, and reaches no device, no emulator and no network. A binary of dev builds only, so it never ships
//! (`just release-safety`). Not `main.rs`, so that cargo does not take its directory for a test.
//!
//! Must not depend on: oso's reader of the protocol; its lines are written by hand, so a test of
//! the reader can check the reader.
//!
//! - `--suppress-analytics --no-version-check daemon`, exactly, starts the daemon. It first writes words
//!   that are no message, as the tool does at an upgrade, then `daemon.connected`.
//! - `device.getDevices` gives `macOS` and `iPhone 16`, and what was started. `emulator.getEmulators`
//!   gives `Pixel 8`, and `emulator.launch` starts it: the answer, then `device.added` with its
//!   `emulatorId`. An emulator not known is an error.
//! - While a file `simulators` is beside it, a list as `simctl list -j devices` writes one, there is
//!   the emulator [`SIMULATORS`] too, and each simulator that is on is a device, by its UDID.
//! - While a file `running` beside it names `Pixel_8`, that runs too, by the name that such a device gives
//!   itself.
//! - `--suppress-analytics --no-version-check run --machine -d ID`, and any arguments after it, runs
//!   an app in the directory it is started in: words, a line of those arguments, `app.start`, a step of the build, a debugger's address
//!   with [`TOKEN`] in it, `app.started` and a line the app logs. `app.restart` is answered as done, or,
//!   while the package has a file `broken`, as failed, after an error that names a place in
//!   `lib/main.dart`. While the package has a file `building`, `app.started` waits for it to go, and
//!   while it has a file `held`, so does the answer to `app.restart`. `app.stop` ends it: the answer, `app.stop`, and its exit.
//! - `--suppress-analytics --no-version-check pub get` says that it got the packages, or, while the
//!   directory it is started in has a file `unresolved`, says why not, a made-up host in it, and ends
//!   with 65.
//! - `--suppress-analytics --no-version-check test --machine`, and any arguments after it, runs no test: it
//!   waits while the directory it is started in has a file `testing`, and says that all went well, or, while that
//!   has a file `broken`, that they did not, and ends with 1.
//! - Each request's method goes to `fake-flutter.log` beside it, a line each, with the reason that
//!   `app.restart` gives, after a line
//!   `started`, or `run ID` and the arguments for an app, or `pub get`, or `test`, and `closed` once its input ended, at which it ends, as the
//!   tool does.
//!
//! Anything else ends it with 2.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::{Value, json};

/// The emulator there is, by its id.
const EMULATOR: &str = "Pixel_8";

/// The one emulator that Flutter has for every simulator.
const SIMULATORS: &str = "apple_ios_simulator";

/// The token in the debugger's address, which oso shows nowhere.
const TOKEN: &str = "tOkEn-fake";
/// The app's id.
const APP: &str = "app-1";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--suppress-analytics", "--no-version-check", "daemon"] => daemon(),
        [
            "--suppress-analytics",
            "--no-version-check",
            "run",
            "--machine",
            "-d",
            device,
            ref given @ ..,
        ] => run(device, given),
        ["--suppress-analytics", "--no-version-check", "pub", "get"] => pub_get(),
        [
            "--suppress-analytics",
            "--no-version-check",
            "test",
            "--machine",
            ..,
        ] => test(),
        _ => {
            let _ = writeln!(
                std::io::stderr(),
                "fake-flutter: not an invocation it knows"
            );
            ExitCode::from(2)
        }
    }
}

/// `flutter run --machine` on `device`, with the arguments `given` besides.
fn run(device: &str, given: &[&str]) -> ExitCode {
    let mut out = std::io::stdout();
    let given = given.join(" ");
    note(format!("run {device} {given}").trim_end());
    let _ = writeln!(out, "Launching lib/main.dart in debug mode...");
    if !given.is_empty() {
        let _ = writeln!(out, "Given {given}");
    }
    for message in app_starts(device) {
        if message[0]["event"] == "app.started" {
            wait_while("building");
        }
        let _ = writeln!(out, "{message}");
    }
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some(request) = request(&line) else {
            continue;
        };
        let method = request["method"].as_str().unwrap_or("no method");
        let reason = request["params"]["reason"].as_str().unwrap_or_default();
        note(format!("{method} {reason}").trim_end());
        let id = &request["id"];
        if request["method"] == "app.stop" && request["params"]["appId"] == APP {
            let _ = writeln!(out, "{}", json!([{"id": id, "result": true}]));
            let _ = writeln!(out, "{}", event("app.stop", &json!({"appId": APP})));
            return ExitCode::SUCCESS;
        }
        if request["method"] == "app.restart" && request["params"]["appId"] == APP {
            wait_while("held");
            for message in reloaded(id, std::path::Path::new("broken").exists()) {
                let _ = writeln!(out, "{message}");
            }
            continue;
        }
        let _ = writeln!(
            out,
            "{}",
            json!([{"id": id, "error": "command not understood"}])
        );
    }
    note("closed");
    ExitCode::SUCCESS
}

/// Waits while the package has the file `mark`.
fn wait_while(mark: &str) {
    while std::path::Path::new(mark).exists() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// `flutter pub get`.
fn pub_get() -> ExitCode {
    note("pub get");
    let mut out = std::io::stdout();
    let _ = writeln!(out, "Resolving dependencies...");
    if std::path::Path::new("unresolved").exists() {
        let _ = writeln!(
            std::io::stderr(),
            "Because app depends on made_up from https://pub.example, version solving failed."
        );
        return ExitCode::from(65);
    }
    let _ = writeln!(out, "Got dependencies!");
    ExitCode::SUCCESS
}

/// `flutter test`.
fn test() -> ExitCode {
    note("test");
    wait_while("testing");
    let well = !std::path::Path::new("broken").exists();
    let _ = writeln!(
        std::io::stdout(),
        "{}",
        json!({"type": "done", "success": well})
    );
    ExitCode::from(u8::from(!well))
}

/// What the tool says to a reload, `broken` or not.
fn reloaded(id: &Value, broken: bool) -> Vec<Value> {
    if !broken {
        return vec![json!([{"id": id, "result": {"code": 0, "message": "Reloaded 1 library"}}])];
    }
    let error = "Error: made up (package:app/main.dart:2:3)";
    vec![
        event(
            "app.log",
            &json!({"appId": APP, "log": error, "error": true}),
        ),
        json!([{"id": id, "result": {"code": 1, "message": "made-up refusal"}}]),
    ]
}

fn event(name: &str, params: &Value) -> Value {
    json!([{"event": name, "params": params}])
}

/// What an app on its way writes, up to its first words.
fn app_starts(device: &str) -> [Value; 5] {
    let address = format!("http://127.0.0.1:52345/{TOKEN}=/");
    [
        event(
            "app.start",
            &json!({"appId": APP, "deviceId": device, "supportsRestart": true, "mode": "debug"}),
        ),
        event(
            "app.progress",
            &json!({"appId": APP, "id": "0", "message": "Building the app...", "finished": false}),
        ),
        event(
            "app.debugPort",
            &json!({"appId": APP, "port": 52345, "wsUri": address}),
        ),
        event("app.started", &json!({"appId": APP})),
        event(
            "app.log",
            &json!({"appId": APP, "log": format!("hello, debugged at {address}")}),
        ),
    ]
}

/// `flutter daemon`.
fn daemon() -> ExitCode {
    let mut out = std::io::stdout();
    note("started");
    let _ = writeln!(
        out,
        "Waiting for another flutter command to release the lock..."
    );
    let connected =
        json!([{"event": "daemon.connected", "params": {"version": "0.6.1", "pid": 1}}]);
    let _ = writeln!(out, "{connected}");
    let mut launched = false;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Some(request) = request(&line) else {
            continue;
        };
        note(request["method"].as_str().unwrap_or("no method"));
        for message in answers(&request, &mut launched, simulators().as_ref()) {
            let _ = writeln!(out, "{message}");
        }
    }
    note("closed");
    ExitCode::SUCCESS
}

/// The list of simulators beside the program, if one is there.
fn simulators() -> Option<Value> {
    let exe = std::env::current_exe().ok()?;
    let list = std::fs::read(exe.with_file_name("simulators")).ok()?;
    serde_json::from_slice(&list).ok()
}

/// Whether the emulator was started by another program, which the list beside this one says.
fn runs() -> bool {
    let list = std::env::current_exe().map(|exe| exe.with_file_name("running"));
    let list = list.and_then(std::fs::read_to_string).unwrap_or_default();
    list.lines().any(|line| line == EMULATOR)
}

/// Those of `list` that are on, as devices.
fn booted(list: &Value) -> impl Iterator<Item = Value> {
    let systems = list["devices"].as_object().into_iter().flatten();
    (systems.flat_map(|(_, all)| all.as_array().into_iter().flatten()))
        .filter(|one| one["state"] == "Booted")
        .map(|one| {
            json!({
                "id": one["udid"], "name": one["name"], "platform": "ios",
                "emulator": true, "emulatorId": SIMULATORS,
            })
        })
}

/// Adds `line` to the log beside the program.
fn note(line: &str) {
    let log: Option<PathBuf> = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("fake-flutter.log"));
    let file = log.and_then(|log| {
        let mut options = std::fs::OpenOptions::new();
        options.append(true).create(true).open(log).ok()
    });
    if let Some(mut file) = file {
        let _ = writeln!(file, "{line}");
    }
}

/// The request a line holds: an array of one object, as the tool reads it.
fn request(line: &str) -> Option<Value> {
    let mut message: Value = serde_json::from_str(line).ok()?;
    let one = message.as_array()?.len() == 1;
    (one && message[0].is_object()).then(|| message[0].take())
}

/// The lines that answer `request`.
fn answers(request: &Value, launched: &mut bool, simulators: Option<&Value>) -> Vec<Value> {
    let id = &request["id"];
    let pixel = json!({
        "id": "emulator-5554", "name": "Pixel 8", "platform": "android-arm64",
        "emulator": true, "emulatorId": EMULATOR,
    });
    match request["method"].as_str() {
        Some("device.getDevices") => {
            let mut devices = vec![
                json!({"id": "macos", "name": "macOS", "platform": "darwin", "emulatorId": null}),
                json!({"id": "00008130-FAKE", "name": "iPhone 16", "platform": "ios", "emulatorId": null}),
            ];
            if *launched {
                devices.push(pixel);
            } else if runs() {
                devices.push(json!({
                    "id": "emulator-5556", "name": "sdk gphone64 arm64", "platform": "android-arm64",
                    "emulator": true, "emulatorId": EMULATOR,
                }));
            }
            devices.extend(simulators.into_iter().flat_map(booted));
            vec![json!([{"id": id, "result": devices}])]
        }
        Some("emulator.getEmulators") => {
            let mut emulators = vec![json!(
                {"id": EMULATOR, "name": "Pixel 8", "category": "mobile", "platformType": "android"}
            )];
            emulators.extend(simulators.map(|_| {
                json!({"id": SIMULATORS, "name": "iOS Simulator", "category": "mobile", "platformType": "ios"})
            }));
            vec![json!([{"id": id, "result": emulators}])]
        }
        Some("emulator.launch") if request["params"]["emulatorId"] == EMULATOR => {
            *launched = true;
            vec![
                json!([{"id": id}]),
                json!([{"event": "device.added", "params": pixel}]),
            ]
        }
        Some("emulator.launch") => vec![json!([{"id": id, "error": "emulator not found"}])],
        Some("device.enable") => vec![json!([{"id": id}])],
        _ => vec![json!([{"id": id, "error": "command not understood"}])],
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{answers, request};

    #[test]
    fn an_emulator_launched_is_a_device_from_then_on() {
        let mut launched = false;
        let ask = |method: &str, launched: &mut bool| {
            let line = json!([{"id": 1, "method": method, "params": {"emulatorId": "Pixel_8"}}]);
            answers(&request(&line.to_string()).unwrap(), launched, None)
        };
        let before = ask("device.getDevices", &mut launched);
        assert_eq!(before[0][0]["result"].as_array().unwrap().len(), 2);
        let told = ask("emulator.launch", &mut launched);
        assert_eq!(told[1][0]["event"], "device.added");
        let after = ask("device.getDevices", &mut launched);
        assert_eq!(after[0][0]["result"].as_array().unwrap().len(), 3);
        assert!(ask("app.restart", &mut launched)[0][0]["error"].is_string());
        assert!(request("words").is_none() && request("[]").is_none());
    }

    #[test]
    fn a_simulator_is_a_device_while_it_is_on() {
        let list = json!({"devices": {"iOS-26-5": [
            {"udid": "A", "name": "iPhone 17", "state": "Booted"},
            {"udid": "B", "name": "iPad mini", "state": "Shutdown"},
        ]}});
        let ask = |method: &str| {
            let request = json!({"id": 1, "method": method});
            answers(&request, &mut false, Some(&list))[0][0]["result"].clone()
        };
        let devices = ask("device.getDevices");
        assert_eq!(devices.as_array().unwrap().len(), 3);
        assert_eq!(devices[2]["id"], "A");
        assert_eq!(ask("emulator.getEmulators")[1]["id"], super::SIMULATORS);
    }
}
