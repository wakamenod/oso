//! Drawing a Swift file's previews on the Mac and as on an iPhone (ADR 0360, steps 6 and 7): the question that names the scheme
//! or asks for one, the picture below the list, another scheme after one that gives no app, a stop,
//! a package that is in no Xcode project, and the picture of a saved file built alone with its marks.
//!
//! Must not depend on: Xcode, or logic a lower layer can test. A shell script this flow writes stands
//! in for `xcrun`, another for `simctl` and another for the drawing program: nothing is built, signed or
//! reached, and no simulator is made or started.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::config::set_mode;
use super::harness::{App, Scratch, process_exists};
use super::images::{PICTURES, bmp};
use super::previews_compose::{SIZE, has_picture, list_says, started_once, wait_for_colour};
use super::starts::{project, record_line};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];
const CODE: &str = "import SwiftUI\n\n#Preview(\"Card\") {\n  Text(\"a\")\n}\n";

/// `xcrun`: `xcodebuild` notes its scheme in `log`, then does what `mode` says. The scheme `Tool`
/// has no app. The drawing program it "compiles" copies a picture: a blue one from code that the
/// compiler and the linker made of one file alone, by the commands in the build's log. Its whole screen is
/// `whole.bmp` and its dark one `dark.bmp`, which a flow may give it.
const XCRUN: &str = r#"#!/bin/sh
here=$(dirname "$0")
case "$*" in *-driver-print-jobs*) cat "$here/jobs"; exit ;; esac
case "$1 $2" in
"swiftc --version") echo "Swift 1 of a test" ;;
"--sdk iphonesimulator") while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done; echo phone > "$out" ;;
swiftc*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    printf '#!/bin/sh\ncp "%s/$(cat "$1").bmp" "$3"; cd "%s"; cp whole.bmp "$5"; cp dark.bmp "$6"; exit 0\n' "$here" "$here" > "$out"
    chmod 700 "$out" ;;
"swift-frontend "*|"clang "*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    echo blue > "$out" ;;
xcodebuild*)
    case "$*" in *"platform=iOS Simulator"*) on=iphone ;; *) on=mac ;; esac
    while [ $# -gt 0 ]; do case $1 in -scheme) of=$2;; -derivedDataPath) data=$2;; esac; shift; done
    echo "$of $$" >> "$here/log"
    case $(cat "$here/mode") in slow) sleep 60; echo late >> "$here/log";;
        broken) echo "error: a word too many"; exit 65;;
        iphone) [ $on = mac ] && { echo "xcodebuild: error: Unable to find a destination matching it:"; exit 70; };; esac
    if [ $on = iphone ]; then app="$data/Build/Products/Debug-iphonesimulator/App.app"; mkdir -p "$app"
        echo app > "$app/App"; echo code > "$app/App.debug.dylib"; echo plist > "$app/Info.plist"; exit 0; fi
    products="$data/Build/Products/Debug"; mkdir -p "$products"
    [ "$of" = Tool ] && exit 0
    app="$products/App.app/Contents"; mkdir -p "$app/MacOS"
    echo app > "$app/MacOS/App"; echo red > "$app/MacOS/App.debug.dylib"; echo plist > "$app/Info.plist"
    root=$(cd "$here/../proj-swift" && pwd -P); root=${root#/private}; data=${data#/private}
    file="$root/Sources/Card.swift"; library="${app#/private}/MacOS/App.debug.dylib"; mkdir -p "$data/I"
    echo "$file" > "$data/I/App.SwiftFileList"; echo "$data/I/Card.o" > "$data/I/App.LinkFileList"
    echo "/X/swift-frontend -frontend -c -primary-file $file -o $data/I/Card.o" > "$here/jobs"
    printf '\nSwiftDriver App normal\n    cd %s\n    builtin-SwiftDriver -- /X/swiftc -module-name App %s %s\n' \
        "$root" "@$data/I/App.SwiftFileList" "-dependency-scan-serialize-diagnostics-path $data/I/scan.dia"
    printf '\nLd %s normal\n    cd %s\n    /X/clang -dynamiclib -filelist %s -o %s\n\n' \
        "$library" "$root" "$data/I/App.LinkFileList" "$library" ;;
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
        started_once(&xcrun);
        let simctl = scratch.write("tool/simctl", SIMCTL.as_bytes());
        set_mode(&simctl, 0o755);
        started_once(&simctl);
        scratch.write("tool/mode", b"draws");
        scratch.write("tool/green.bmp", &bmp(SIZE, GREEN));
        scratch.write("tool/red.bmp", &bmp(SIZE, RED));
        scratch.write("tool/blue.bmp", &bmp(SIZE, BLUE));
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
        let simctl = self.scratch.path().join("tool/simctl");
        let state = self.scratch.path().join("state");
        let env = [
            ("OSO_DEV_XCRUN", xcrun.as_os_str()),
            ("OSO_DEV_SIMCTL", simctl.as_os_str()),
            ("OSO_STATE_DIR", state.as_os_str()),
        ];
        let mut app = App::start_with_file_config_and_env(
            &self.file,
            self.scratch.path(),
            &self.config,
            &env,
        );
        // First, so that the file is judged: what a command says before is withheld, and hides the
        // modeline from the state until the next key.
        app.wait_until_ready();
        app.visual_aids_off();
        app.wait_for("the project", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("  proj-swift  "))
        });
        app
    }

    /// What the next builds do.
    fn mode(&self, mode: &str) {
        fs::write(self.scratch.path().join("tool/mode"), mode).unwrap();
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
    flow.mode("slow");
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

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn after_a_save_the_file_alone_is_drawn_and_marked_until_the_whole_build_ends() {
    let flow = Flow::new("previews-quick", &["Shop"]);
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    wait_for_colour(&mut app, RED);

    // The whole build hangs, so what shows is the file's own.
    flow.mode("slow");
    app.send_keys("M-> / / SPC a C-x C-s C-x o");
    list_says(&mut app, "being checked");
    wait_for_colour(&mut app, BLUE);
    flow.wait_for_builds(2);
    app.send_keys("C-g");
    list_says(&mut app, "not checked · g draws it");
    wait_for_colour(&mut app, BLUE);

    // g waits for the whole build alone.
    flow.mode("draws");
    app.send_keys("g");
    wait_for_colour(&mut app, RED);
    flow.wait_for_builds(3);
    let marked = |state: &serde_json::Value| state["text"].to_string().contains("checked");
    app.wait_for("no mark", |state| !marked(state));

    // The whole build fails: the reason, with the file's own picture below it.
    flow.mode("broken");
    app.send_keys("C-x o / / SPC b C-x C-s C-x o");
    let state = list_says(&mut app, "a word too many");
    assert!(!marked(&state));
    app.wait_for("the picture", |state| !PICTURES || has_picture(state));
}

/// `z` shows the page that the view stands on, for each picture of the list, and the view alone again.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn z_shows_the_whole_screen_and_goes_back() {
    let flow = Flow::new("previews-whole", &["Shop"]);
    flow.scratch.write("tool/whole.bmp", &bmp(SIZE, GREEN));
    let echoes = |app: &mut App, words: &str| {
        app.wait_for(words, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(words))
        });
    };
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("n C-x o");
    list_says(&mut app, "Not drawn yet · g draws it");
    app.send_keys("z");
    echoes(&mut app, "The whole screen shows once it is drawn");
    app.send_keys("g");
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    wait_for_colour(&mut app, GREEN);
    list_says(&mut app, "whole screen · z goes back");

    let is_whole = |state: &serde_json::Value| state["text"].to_string().contains("whole screen");
    app.send_keys("z");
    wait_for_colour(&mut app, RED);
    app.wait_for("no words", |state| !is_whole(state));
    app.send_keys("z");
    wait_for_colour(&mut app, GREEN);
    list_says(&mut app, "whole screen · z goes back");

    // The next drawing gives no whole screen: the view alone shows, and says nothing else.
    fs::remove_file(flow.scratch.path().join("tool/whole.bmp")).unwrap();
    app.send_keys("g");
    flow.wait_for_builds(2);
    wait_for_colour(&mut app, RED);
    app.wait_for("no words", |state| !is_whole(state));
    app.send_keys("z z");
    echoes(&mut app, "There is no picture of the whole screen");
}

/// `d` shows the dark picture that the same drawing gave, and the light one again. With `z` too, and no dark
/// picture of the whole screen, the dark view alone stays.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn d_shows_the_dark_picture_and_goes_back() {
    let flow = Flow::new("previews-dark", &["Shop"]);
    flow.scratch.write("tool/whole.bmp", &bmp(SIZE, GREEN));
    flow.scratch.write("tool/dark.bmp", &bmp(SIZE, BLUE));
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    wait_for_colour(&mut app, RED);
    app.send_keys("C-x o d");
    wait_for_colour(&mut app, BLUE);
    list_says(&mut app, "dark · d goes back");
    app.send_keys("z");
    app.wait_for("no dark whole screen", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("There is no picture of the whole screen"))
    });
    wait_for_colour(&mut app, BLUE);
    app.send_keys("d");
    wait_for_colour(&mut app, GREEN);
    list_says(&mut app, "whole screen · z goes back");
    app.send_keys("z");
    wait_for_colour(&mut app, RED);
    flow.wait_for_builds(1);

    // A drawing that gives no dark picture shows the light one.
    fs::remove_file(flow.scratch.path().join("tool/dark.bmp")).unwrap();
    app.send_keys("d");
    wait_for_colour(&mut app, BLUE);
    app.send_keys("g");
    flow.wait_for_builds(2);
    wait_for_colour(&mut app, RED);
    app.send_keys("d d");
    app.wait_for("no dark picture", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("There is no dark picture"))
    });
}

/// `simctl` for a set of oso's own: a device is a file in the set, named by its UDID, that says its state. It
/// starts as long as there is a file `boots`, and what is launched in it draws a green picture.
const SIMCTL: &str = r#"#!/bin/sh
[ $# = 0 ] && exit
here=$(cd "$(dirname "$0")" && pwd); echo "$*" >> "$here/calls"
[ "$2" = --set ] && cd "$3" || exit 9
case $4 in
create) of=0A1B2C3D-0000-4000-8000-00000000000A; [ "$6" = E ] && of=${of%A}B; [ "$6" = P ] && of=${of%A}C; echo "$5" > "$here/$of"; echo Shutdown > $of; echo $of ;;
boot) echo Booted > "$5" ;;
bootstatus) while [ -e "$here/boots" ]; do sleep 0.05; done ;;
ui) echo "$7" > "$here/text" ;;
launch) of=green; grep -q accessibility "$here/text" && of=blue; case $* in *0B\ *) of=red ;; *"-OsoOrientation landscape"*) of=blue ;; esac; cp "$here/$of.bmp" "${11}" ;;
list) [ "$6" = runtimes ] && { echo '{"runtimes":[{"platform":"iOS","name":"iOS 26.5","identifier":"R",
        "supportedDeviceTypes":[{"name":"iPhone 17","identifier":"K"},{"name":"iPhone 17e","identifier":"E"},{"name":"iPad (A16)","identifier":"P"}]}]}'; exit; }
    printf '{"devices":{"R":['
    c=; for of in *; do [ -f "$of" ] || continue; k=K; case $of in *B) k=E ;; *C) k=P ;; esac
        printf '%s{"udid":"%s","name":"%s","state":"%s","deviceTypeIdentifier":"%s"}' "$c" "$of" "$(cat "$here/$of")" "$(cat "$of")" $k; c=,; done
    echo ']}}' ;;
shutdown) echo Shutdown > "$5" ;;
delete) rm "$5" ;;
esac
"#;

/// `i` shows the iPhone's look, in a simulator that oso makes after a question, and `i` again the Mac's, which draws
/// nothing. Once no window shows the list, the simulator is shut down.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
#[cfg(target_os = "macos")]
fn i_shows_the_iphones_look_and_goes_back() {
    let flow = Flow::new("previews-iphone", &["Shop"]);
    let calls = |verb: &str| {
        let calls = fs::read_to_string(flow.scratch.path().join("tool/calls")).unwrap_or_default();
        calls
            .lines()
            .filter(|call| call.split(' ').nth(3) == Some(verb))
            .count()
    };
    let boots = flow.scratch.write("tool/boots", b"");
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    wait_for_colour(&mut app, RED);
    assert_eq!(calls("list"), 0, "the Mac's needs no simulator");

    let question =
        "Make a simulator for previews, iPhone 17 with iOS 26.5? It takes about 2 GB of disk.";
    app.send_keys("C-x o i");
    asks(&mut app, question);
    app.send_keys("n");
    list_says(&mut app, "Not drawn yet · g draws it · iPhone");
    assert_eq!((calls("create"), flow.log().len()), (0, 1));
    app.send_keys("g");
    asks(&mut app, question);
    app.send_keys("y");
    list_says(&mut app, "Starting the simulator… C-g ends it");
    fs::remove_file(boots).unwrap();
    wait_for_colour(&mut app, GREEN);
    list_says(&mut app, "iPhone · i goes back");
    flow.wait_for_builds(2);

    app.send_keys("i");
    wait_for_colour(&mut app, RED);
    app.wait_for("no mark", |state| {
        !state["text"].to_string().contains("iPhone")
    });
    app.send_keys("i");
    wait_for_colour(&mut app, GREEN);
    flow.wait_for_builds(2);
    assert_eq!(
        (calls("create"), calls("launch"), calls("shutdown")),
        (1, 1, 0)
    );

    // The largest text size is drawn once, in the same simulator, and kept beside the usual one.
    app.send_keys("t");
    wait_for_colour(&mut app, BLUE);
    list_says(&mut app, "iPhone · largest text");
    flow.wait_for_builds(3);
    app.send_keys("t");
    wait_for_colour(&mut app, GREEN);
    app.send_keys("t");
    wait_for_colour(&mut app, BLUE);
    app.send_keys("i");
    wait_for_colour(&mut app, RED);
    app.send_keys("t");
    app.wait_for("no size on the Mac", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("ignores its size setting"))
    });
    flow.wait_for_builds(3);
    assert_eq!(
        (
            calls("create"),
            calls("launch"),
            calls("ui"),
            calls("shutdown")
        ),
        (1, 2, 2, 0)
    );

    app.send_keys("q");
    let until = Instant::now() + Duration::from_secs(20);
    while calls("shutdown") == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(calls("shutdown"), 1);
}

/// `m` lists the iPhones, and the one that is picked gets a simulator of its own after the question. The first is
/// turned off meanwhile and kept, and so is its picture.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
#[cfg(target_os = "macos")]
fn m_picks_another_iphone() {
    let flow = Flow::new("previews-model", &["Shop"]);
    flow.mode("iphone");
    let calls = |verb: &str| {
        let calls = fs::read_to_string(flow.scratch.path().join("tool/calls")).unwrap_or_default();
        (calls.lines())
            .filter(|call| call.split(' ').nth(3) == Some(verb))
            .count()
    };
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    asks(&mut app, "previews, iPhone 17 with iOS 26.5?");
    app.send_keys("y");
    wait_for_colour(&mut app, GREEN);
    app.send_keys("C-x o m");
    asks(&mut app, "Show the previews on");
    app.send_keys("1 7 e RET");
    asks(&mut app, "previews, iPhone 17e with iOS 26.5?");
    assert_eq!((calls("create"), calls("shutdown")), (1, 0));
    app.send_keys("y");
    wait_for_colour(&mut app, RED);
    list_says(&mut app, "iPhone 17e");
    assert_eq!((calls("create"), calls("shutdown")), (2, 1));
}

/// An iPad is in the list of `m` too. It is drawn in portrait first, and `l` turns it, but no iPhone.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
#[cfg(target_os = "macos")]
fn an_ipad_is_picked_and_l_turns_it() {
    let flow = Flow::new("previews-ipad", &["Shop"]);
    flow.mode("iphone");
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    asks(&mut app, "previews, iPhone 17 with iOS 26.5?");
    app.send_keys("n");
    app.send_keys("C-x o l");
    app.wait_for("only an iPad", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("Only an iPad is shown in landscape"))
    });
    app.send_keys("m");
    asks(&mut app, "Show the previews on");
    app.send_keys("i p a d RET");
    asks(&mut app, "previews, iPad (A16) with iOS 26.5?");
    app.send_keys("y");
    wait_for_colour(&mut app, GREEN);
    let state = list_says(&mut app, "iPad (A16)");
    assert!(!state["text"].to_string().contains("landscape"));
    app.send_keys("l");
    wait_for_colour(&mut app, BLUE);
    list_says(&mut app, "iPad (A16) · landscape");
    app.send_keys("l");
    wait_for_colour(&mut app, GREEN);
}

/// An app that does not build for the Mac is drawn as on the iPhone by itself, after the one question.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
#[cfg(target_os = "macos")]
fn an_app_for_the_iphone_alone_is_drawn_there_by_itself() {
    let flow = Flow::new("previews-iphone-only", &["Shop"]);
    flow.mode("iphone");
    let mut app = flow.start();
    app.run_command("preview-open", None).unwrap();
    asks(&mut app, "oso builds its scheme Shop");
    app.send_keys("y");
    asks(&mut app, "Make a simulator for previews");
    app.send_keys("y");
    wait_for_colour(&mut app, GREEN);
    app.send_keys("C-x o");
    let state = list_says(&mut app, "iPhone");
    assert!(!state["text"].to_string().contains("goes back"));
    app.send_keys("i");
    app.wait_for("no Mac", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("does not build for the Mac"))
    });
    // The Mac's was tried once.
    flow.wait_for_builds(2);
    app.send_keys("g");
    flow.wait_for_builds(3);
}

/// `preview-delete-simulator` asks, shuts down what is on in oso's own set and deletes it. With no such set it
/// starts nothing.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
#[cfg(target_os = "macos")]
fn the_simulator_for_previews_is_deleted_after_a_question() {
    const ID: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
    let scratch = Scratch::new("previews-simulator");
    let simctl = scratch.write("simctl", SIMCTL.as_bytes());
    set_mode(&simctl, 0o755);
    started_once(&simctl);
    let state = scratch.path().join("state");
    let env = [
        ("OSO_DEV_SIMCTL", simctl.as_os_str()),
        ("OSO_STATE_DIR", state.as_os_str()),
    ];
    set_mode(scratch.path(), 0o700);
    let config = scratch.write("conf/config.toml", b"[lsp]\nstart = \"manual\"\n");
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let mut app = App::start_with_config_and_env(scratch.path(), &config, &env);
    app.wait_until_ready();
    let delete = |app: &mut App, answer: &str, said: &str| {
        app.run_command("preview-delete-simulator", None).unwrap();
        asks(app, "Delete every simulator that oso made for previews");
        app.send_keys(answer);
        app.wait_for(said, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(said))
        });
    };
    let calls = || fs::read_to_string(scratch.path().join("calls")).unwrap_or_default();
    delete(&mut app, "y", "oso has made no simulator for previews");
    assert_eq!(calls(), "");

    let set = state.join("previews/simulator/devices");
    for folder in [
        "previews",
        "previews/simulator",
        "previews/simulator/devices",
    ] {
        fs::create_dir_all(state.join(folder)).unwrap();
        set_mode(&state.join(folder), 0o700);
    }
    fs::write(set.join(ID), "Booted").unwrap();
    delete(&mut app, "y", "Deleted oso's simulators for previews");
    assert!(!set.join(ID).exists());
    let named = format!(
        "simctl --set {} ",
        fs::canonicalize(&set).unwrap().display()
    );
    let calls = calls();
    assert!(
        calls.lines().all(|call| call.starts_with(&named)),
        "{calls}"
    );
    assert!(calls.contains(&format!("shutdown {ID}")), "{calls}");
}
