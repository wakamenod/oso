//! Drawing a Swift file's previews on the Mac (ADR 0360, step 6): the question that names the scheme
//! or asks for one, the picture below the list, another scheme after one that gives no app, a stop,
//! and a package that is in no Xcode project.
//!
//! Must not depend on: Xcode, or logic a lower layer can test. A shell script this flow writes stands
//! in for `xcrun`, and another for the drawing program: nothing is built, signed or reached.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::config::set_mode;
use super::harness::{App, Scratch, process_exists};
use super::images::{PICTURES, bmp};
use super::previews_compose::{SIZE, has_picture, list_says, wait_for_colour};
use super::starts::{project, record_line};

const RED: [u8; 3] = [255, 0, 0];
const CODE: &str = "import SwiftUI\n\n#Preview(\"Card\") {\n  Text(\"a\")\n}\n";

/// `xcrun`: `xcodebuild` notes its scheme in `log`, then does what `mode` says. The scheme `Tool`
/// has no app. The drawing program it "compiles" copies a picture.
const XCRUN: &str = r#"#!/bin/sh
here=$(dirname "$0")
case "$1 $2" in
"swiftc --version") echo "Swift 1 of a test" ;;
swiftc*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    printf '#!/bin/sh\ncp "%s/red.bmp" "$3"\n' "$here" > "$out"; chmod 700 "$out" ;;
xcodebuild*)
    while [ $# -gt 0 ]; do case $1 in -scheme) of=$2;; -derivedDataPath) data=$2;; esac; shift; done
    echo "$of $$" >> "$here/log"
    case $(cat "$here/mode") in slow) sleep 60; echo late >> "$here/log";; esac
    products="$data/Build/Products/Debug"; mkdir -p "$products"
    [ "$of" = Tool ] && exit 0
    app="$products/App.app/Contents"; mkdir -p "$app/MacOS"
    echo app > "$app/MacOS/App"; echo code > "$app/MacOS/App.debug.dylib"; echo plist > "$app/Info.plist" ;;
"plutil -extract") printf invalid.example.app ;;
esac
"#;

struct Flow {
    scratch: Scratch,
    file: PathBuf,
    config: PathBuf,
}

impl Flow {
    fn new(name: &str, schemes: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let xcrun = scratch.write("tool/xcrun", XCRUN.as_bytes());
        set_mode(&xcrun, 0o755);
        scratch.write("tool/mode", b"draws");
        scratch.write("tool/red.bmp", &bmp(SIZE, RED));
        let file = scratch.write("proj-swift/Sources/Card.swift", CODE.as_bytes());
        scratch.write("proj-swift/Package.swift", b"");
        for scheme in schemes {
            let shared = "proj-swift/App.xcodeproj/xcshareddata/xcschemes";
            scratch.write(&format!("{shared}/{scheme}.xcscheme"), b"");
        }
        let root = project(&scratch, "proj-swift", &[]);
        let config = b"[lsp]\nstart = \"manual\"\n[ui]\ninactive_dim = 0.0\n";
        let config = scratch.write("conf/config.toml", config);
        set_mode(&scratch.path().join("conf"), 0o700);
        set_mode(&config, 0o644);
        let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
        set_mode(&record, 0o600);
        Self {
            scratch,
            file,
            config,
        }
    }

    fn start(&self) -> App {
        let xcrun = self.scratch.path().join("tool/xcrun");
        let state = self.scratch.path().join("state");
        let env = [
            ("OSO_DEV_XCRUN", xcrun.as_os_str()),
            ("OSO_STATE_DIR", state.as_os_str()),
        ];
        let mut app = App::start_with_file_config_and_env(
            &self.file,
            self.scratch.path(),
            &self.config,
            &env,
        );
        app.visual_aids_off();
        app.wait_until_ready();
        app.wait_for("the project", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("  proj-swift  "))
        });
        app
    }

    /// The schemes that were built, oldest first, each with the process that did.
    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(self.scratch.path().join("tool/log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn wait_for_builds(&self, count: usize) -> String {
        let until = Instant::now() + Duration::from_secs(10);
        while self.log().len() < count && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let log = self.log();
        assert_eq!(log.len(), count, "{log:?}");
        log[count - 1].clone()
    }
}

/// Waits for a prompt that says `words`.
fn asks(app: &mut App, words: &str) {
    app.wait_for(words, |state| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|prompt| prompt.contains(words))
    });
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_swiftui_preview_is_drawn_once_its_scheme_is_agreed_to() {
    let flow = Flow::new("previews-swiftui", &["Shop"]);
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop and runs its code");
    app.send_keys("n C-x o");
    list_says(&mut app, "Not drawn yet · g draws it");
    assert!(flow.log().is_empty());
    app.send_keys("g");
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    assert!(flow.wait_for_builds(1).starts_with("Shop "));
    app.wait_for("the picture", |state| !PICTURES || has_picture(state));
    wait_for_colour(&mut app, RED);

    // The person's save builds again, with no question.
    app.send_keys("C-x o M-> / / SPC a C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    assert!(flow.wait_for_builds(2).starts_with("Shop "));
    wait_for_colour(&mut app, RED);

    // C-g ends a build that is under way.
    fs::write(flow.scratch.path().join("tool/mode"), "slow").unwrap();
    app.send_keys("C-x o g");
    let slow = flow.wait_for_builds(3);
    let pid = slow.split_whitespace().last().unwrap().parse().unwrap();
    assert!(process_exists(pid));
    app.send_keys("C-g");
    let until = Instant::now() + Duration::from_secs(20);
    while process_exists(pid) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!process_exists(pid));
    assert!(!flow.log().contains(&"late".to_owned()));
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn of_several_schemes_the_person_picks_one_and_another_if_it_has_no_app() {
    let flow = Flow::new("previews-schemes", &["Shop", "Tool"]);
    // As `swift-bind-xcode` was given it.
    flow.scratch
        .write("proj-swift/buildServer.json", br#"{"scheme": "Tool"}"#);
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "Scheme to build");
    // A name that would be an option is refused.
    app.send_keys("- q M-RET");
    app.wait_for("the refusal", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("Not a scheme's name"))
    });
    assert!(flow.log().is_empty());
    app.send_keys("C-x o g");
    asks(&mut app, "Scheme to build");
    app.send_keys("RET");
    assert!(flow.wait_for_builds(1).starts_with("Tool "));
    list_says(&mut app, "g asks for another scheme");
    app.send_keys("g");
    asks(&mut app, "Scheme to build");
    app.send_keys("S h o p RET");
    assert!(flow.wait_for_builds(2).starts_with("Shop "));
    wait_for_colour(&mut app, RED);
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_package_in_no_xcode_project_is_listed_and_says_why_it_is_not_drawn() {
    let flow = Flow::new("previews-package", &[]);
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    app.send_keys("C-x o");
    let state = list_says(&mut app, "This Swift package is in no");
    assert!(state["prompts"].as_array().is_none_or(Vec::is_empty));
    assert!(state["text"].to_string().contains("Card"));
    assert!(flow.log().is_empty());
}
