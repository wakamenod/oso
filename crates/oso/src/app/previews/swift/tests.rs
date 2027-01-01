//! Tests of a whole drawing with a shell script in the place of `xcrun`, and one in the place of
//! the drawing program.
//!
//! Must not depend on: Xcode, a real app, or oso's own state directory.

use std::fs;

use oso_platform::privacy::PrivateDir;

use super::super::draws::Ends;
use super::super::picture::{As, NO_PICTURE};
use super::*;
use crate::saver::tests::Scratch;

pub(in crate::app::previews) const CARD: &str = "#Preview { Text(\"a\") }";

/// Builds an app where it is told to, and compiles the script beside it as the drawing program.
const XCRUN: &str = r#"
here=$(dirname "$0"); all="$*"; echo "$1" >> "$here/asked"
case "$*" in *-driver-print-jobs*) cat "$here"/state/previews/swift/*/data/I/jobs; exit ;; esac
case "$1 $2" in
"--sdk iphonesimulator") while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; [ "$1" = -target ] && echo "$2" >> "$here/asked"; shift; done
    echo drawer > "$out" ;;
"swiftc --version") echo "Swift 1 of a test" ;;
swiftc*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    cp "$here/drawer" "$out"; chmod 700 "$out" ;;
xcodebuild*) for arg; do case "$arg" in OTHER_SWIFT_FLAGS=*) echo "$arg" >> "$here/flags" ;; esac; done
    [ -f "$here/saves" ] && mv "$here/saves" "$here/app/Sources/Card.swift"
    [ -f "$here/waits" ] && { mv "$here/waits" "$here/runs"; sleep 60; }
    [ -f "$here/killed" ] && { rm "$here/killed"; kill -9 $$; }
    [ -f "$here/broken" ] && { cat "$here/broken"; exit 65; }
    while [ $# -gt 0 ]; do [ "$1" = -derivedDataPath ] && data=$2; shift; done
    case "$all" in *"platform=iOS Simulator"*)
        app="$data/Build/Products/Debug-iphonesimulator/Card.app"; code=$app; mkdir -p "$app/PlugIns/W.appex" "$app/Watch" ;;
    *) app="$data/Build/Products/Debug/Card.app/Contents"; code="$app/MacOS"; mkdir -p "$code" ;; esac
    echo app > "$code/Card"; echo code > "$code/Card.debug.dylib"; echo plist > "$app/Info.plist"
    if [ -f "$here/log" ]; then mkdir -p "$data/I"
        for name in Card.SwiftFileList Card.LinkFileList jobs log; do
            sed "s|DATA|$data|g;s|ROOT|$here|g" "$here/$name" | sed 's|/private/|/|g' > "$data/I/$name"
        done; cat "$data/I/log"; fi ;;
"swift-frontend "*|"clang "*)
    [ -f "$here/quick-fails" ] && exit 1
    while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done; cat "$here/quick-code" > "$out" ;;
"plutil -extract") if [ "$3" = UIDeviceFamily ]; then cat "$here/family" 2>/dev/null; else printf invalid.example.app; fi ;;
esac
"#;
const DRAWER: &str = "#!/bin/sh\necho \"$2 $4\" > \"$3\"
case \"$(cat \"$1\")\" in
code) if [ -e \"$3.pipes\" ]; then rm \"$(dirname \"$3\")/quick.png\"; mkfifo \"$(dirname \"$3\")/quick.png\"; : > \"$3\"; fi ;;
pipes) : > \"$(dirname \"$3\")/picture.png.pipes\" ;; crash) rm \"$3\"; kill -9 $$ ;; *) cat \"$1\" >> \"$3\" ;; esac\n";

pub(in crate::app::previews) struct Project {
    pub(in crate::app::previews) scratch: Scratch,
    pub(in crate::app::previews) tools: Tools,
    pub(in crate::app::previews) place: Place,
    pub(in crate::app::previews) handle: Handle,
}

impl Project {
    pub(in crate::app::previews) fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("preview-swift-{name}"));
        fs::create_dir_all(scratch.path().join("app/Sources")).unwrap();
        scratch.file(
            "app/Sources/Card.swift",
            format!("import SwiftUI\n\n{CARD}\n\n{CARD}\n").as_bytes(),
        );
        scratch.file("drawer", DRAWER.as_bytes());
        let state = scratch.path().join("state");
        PrivateDir::open(&state).unwrap();
        let xcrun = Tool::fake(
            &scratch.file("xcrun", XCRUN.as_bytes()),
            Duration::from_secs(60),
        );
        Self {
            tools: Tools { xcrun, state },
            place: Place::default(),
            handle: Handle::default(),
            scratch,
        }
    }

    pub(in crate::app::previews) fn job(&self, text: &str, nth: usize) -> Job {
        let root = self.scratch.path().join("app");
        Job {
            target: Arc::new(Target {
                dir: root.clone(),
                project: "Card.xcodeproj".into(),
                workspace: false,
                scheme: "Card".into(),
            }),
            file: root.join("Sources/Card.swift"),
            trust: TrustedRoot::for_tests(root),
            text: text.into(),
            nth,
            key: (String::new(), nth),
            scale: 2,
            edited: None,
            drawn_as: As::MAC,
            picked: None,
            makes: None,
        }
    }

    fn draw(&self, job: &Job) -> (Result<PathBuf, Failed>, Option<Arc<Folder>>) {
        let mut folder = None;
        let none = |_| panic!("nothing was edited");
        let place = (&self.place, &mut folder);
        let drew = draw(job, &self.tools, place, &self.handle, &none);
        (drew.map(|picture| picture.expect("a new one")), folder)
    }

    /// Has the build say its commands, as Xcode does.
    fn says_commands(&self) {
        self.says_commands_of("Debug/Card.app/Contents/MacOS");
    }

    /// The same, with the app's code in the folder `code` of the products.
    pub(in crate::app::previews) fn says_commands_of(&self, code: &str) {
        let root = "ROOT/app/Sources/Card.swift";
        let library = format!("DATA/Build/Products/{code}/Card.debug.dylib");
        let log = format!(
            "\nSwiftDriver Card normal arm64\n    cd ROOT/app\n    builtin-SwiftDriver -- /X/swiftc \
             -module-name Card @DATA/I/Card.SwiftFileList \
             -dependency-scan-serialize-diagnostics-path DATA/I/scan.dia\n\nLd {library} normal\n    \
             cd ROOT/app\n    /X/clang -dynamiclib -filelist DATA/I/Card.LinkFileList -o {library}\n\n"
        );
        let job = format!("/X/swift-frontend -frontend -c -primary-file {root} -o DATA/I/Card.o\n");
        for (name, text) in [
            ("log", log),
            ("jobs", job),
            ("Card.SwiftFileList", format!("{root}\n")),
            ("Card.LinkFileList", "DATA/I/Card.o\n".into()),
        ] {
            self.scratch.file(name, text.as_bytes());
        }
    }

    /// Saves the card once more and draws it: what came first, to be checked, and at the end.
    fn edit(&self) -> (Option<String>, Ended) {
        let mut job = self.job(CARD, 0);
        let file = job.file.clone();
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{text}// an edit\n")).unwrap();
        job.edited = Some(file);
        fs::write(self.scratch.path().join("asked"), "").unwrap();
        let first = std::cell::RefCell::new(None);
        let quick = |tells| {
            let Tells::Quick(picture, folder) = tells else {
                panic!("the Mac has no simulator")
            };
            assert!(picture.starts_with(&folder.0));
            assert!(!self.asked().contains("xcodebuild"), "before the whole one");
            *first.borrow_mut() = Some(fs::read_to_string(picture).unwrap());
        };
        let place = (&self.place, &mut None);
        let drew = draw(&job, &self.tools, place, &self.handle, &quick);
        (first.into_inner(), told(&job.key, drew))
    }

    pub(in crate::app::previews) fn asked(&self) -> String {
        fs::read_to_string(self.scratch.path().join("asked")).unwrap_or_default()
    }
}

#[test]
fn a_drawing_that_panicked_is_a_failed_one_and_the_next_is_drawn() {
    let project = Project::new("fell");
    let fell = fallen_too(|_| {
        let _turn = project.place.turn.lock();
        panic!("a test's")
    });
    assert_eq!(fell, (Ended::Failed(NO_PICTURE.into()), None));
    let (drew, folder) = project.draw(&project.job(CARD, 0));
    assert!(drew.unwrap().is_file() && folder.is_some());
}

fn because(why: &str) -> Failed {
    Failed::Because(why.into())
}

#[test]
fn a_preview_is_built_and_drawn_into_this_osos_own_folder() {
    let project = Project::new("draws");
    let (first, one) = project.draw(&project.job(CARD, 0));
    let (second, two) = project.draw(&project.job(CARD, 1));
    let (first, second) = (first.unwrap(), second.unwrap());
    // Each has its own function, and the display's scale.
    let said = |picture: &Path| fs::read_to_string(picture).unwrap();
    assert!(said(&first).starts_with("oso_preview_") && said(&first).ends_with("_0 2\n"));
    assert!(said(&second).ends_with("_1 2\n"));
    let pictures = project.tools.state.join(PICTURES);
    assert!(first.starts_with(&pictures) && first.starts_with(&one.unwrap().0));
    assert_ne!(first, second);
    project.place.remove();
    assert_eq!(fs::read_dir(pictures).unwrap().count(), 0);
    drop(two);
    // What was built stays for the next.
    let built = fs::read_dir(project.tools.state.join(BUILDS.directory)).unwrap();
    assert_eq!(built.count(), 1);
}

#[test]
fn what_is_not_drawn_says_why_and_which_scheme_may_do() {
    let project = Project::new("fails");
    let (drew, _) = project.draw(&project.job("#Preview { Text(\"new\") }", 0));
    assert!(matches!(drew, Err(Failed::Because(why)) if why.contains("last saved")));
    let mut elsewhere = project.job(CARD, 0);
    elsewhere.file = project.scratch.file("Card.swift", b"");
    assert_eq!(project.draw(&elsewhere).0, Err(because(OUTSIDE)));
    assert_eq!(project.asked(), "", "nothing was started");

    let broken = |said: &str| {
        project.scratch.file("broken", said.as_bytes());
        told(
            &(String::new(), 0),
            project.draw(&project.job(CARD, 0)).0.map(Some),
        )
    };
    assert_eq!(
        broken("error: no such module 'X'\n"),
        Ended::Failed("no such module 'X'".into())
    );
    let other = broken(
        "xcodebuild: error: The project named \"Card\" does not contain a scheme named \"Card\".\n",
    );
    assert!(matches!(other, Ended::OtherScheme(_)), "{other:?}");
}

/// Xcode compiles the copy, but knows the file by its time: one saved as it builds looks compiled.
#[test]
fn a_save_during_a_build_makes_the_next_one_compile_all() {
    let project = Project::new("saves");
    let (state, root) = (&project.tools.state, project.scratch.path().join("app"));
    let draw = || project.draw(&project.job(CARD, 0)).0;
    let builds = || {
        let flags = fs::read_to_string(project.scratch.path().join("flags")).unwrap();
        flags.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let last_is_new = || {
        let builds = builds();
        let (last, before) = builds.split_last().unwrap();
        !before.contains(last)
    };
    let save = |added: &str| {
        let text = fs::read_to_string(root.join("Sources/Card.swift")).unwrap();
        (project.scratch).file("saves", format!("{text}{added}").as_bytes());
    };
    draw().unwrap();
    draw().unwrap();
    assert!(!last_is_new(), "nothing was saved");
    save("// 1\n");
    draw().unwrap();
    assert!(!last_is_new(), "the save came after its start");
    draw().unwrap();
    assert!(last_is_new());
    draw().unwrap();
    assert!(!last_is_new(), "once is enough");

    // One that fails is no different.
    project.scratch.file("broken", b"error: no\n");
    draw().unwrap_err();
    draw().unwrap_err();
    assert!(!last_is_new(), "it failed with the files as they are");
    save("// 2\n");
    draw().unwrap_err();
    draw().unwrap_err();
    assert!(last_is_new());
    fs::remove_file(project.scratch.path().join("broken")).unwrap();

    // One that did not end by itself leaves its number, though nothing was saved.
    draw().unwrap();
    project.scratch.file("killed", b"");
    draw().unwrap_err();
    assert!(!last_is_new(), "it was the last one's");
    draw().unwrap();
    assert!(last_is_new());
    project.scratch.file("waits", b"");
    let handle = Handle::default();
    let drew = std::thread::scope(|scope| {
        let (job, tools, place) = (project.job(CARD, 0), &project.tools, &project.place);
        let handle = &handle;
        let drew =
            scope.spawn(move || super::draw(&job, tools, (place, &mut None), handle, &|_| {}));
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while !project.scratch.path().join("runs").exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        handle.stop();
        drew.join().unwrap()
    });
    assert_eq!(drew, Err(Failed::Stopped));
    assert!(!last_is_new(), "it was the last one's");
    draw().unwrap();
    assert!(last_is_new());

    let own = BuildDir::take(state, &root.join("Card.xcodeproj"), "Card", On::Mac).unwrap();
    // As if oso had ended during a build.
    own.begins().unwrap();
    drop(own);
    draw().unwrap();
    assert!(last_is_new());
}

#[test]
fn one_that_is_stopped_or_not_trusted_starts_nothing() {
    let project = Project::new("stops");
    let job = project.job(CARD, 0);
    job.trust.revoke();
    assert_eq!(project.draw(&job).0, Err(Failed::Stopped));
    project.handle.stop();
    let drew = project.draw(&project.job(CARD, 0)).0;
    assert_eq!(told(&(String::new(), 0), drew.map(Some)), Ended::Stopped);
    assert_eq!(project.asked(), "");
}

#[test]
fn after_an_edit_the_file_alone_is_drawn_first_and_the_whole_build_counts() {
    let project = Project::new("quick");
    let scratch = &project.scratch;
    let same = Ended::Same((String::new(), 0));
    project.says_commands();
    scratch.file("quick-code", b"code\n");
    assert_eq!(project.edit().0, None, "no build is known yet");

    let (first, ended) = project.edit();
    assert!(first.unwrap().ends_with("_0 2\n"));
    assert_eq!(ended, same);
    scratch.file("quick-code", b"wrong\n");
    let (first, ended) = project.edit();
    assert!(first.unwrap().ends_with("wrong\n"));
    assert!(matches!(ended, Ended::Drew(..)), "{ended:?}");

    // The project's code runs as the second is drawn: it may put a pipe where the first was.
    scratch.file("quick-code", b"pipes\n");
    let (first, ended) = project.edit();
    assert!(first.is_some());
    assert!(matches!(ended, Ended::Drew(..)), "{ended:?}");

    // g: nothing is said to be edited.
    project.draw(&project.job(CARD, 0)).0.unwrap();
}

/// What the tests after the first begin with: a project whose build is known, and is `code`.
fn known(name: &str) -> Project {
    let project = Project::new(name);
    project.says_commands();
    project.scratch.file("quick-code", b"code\n");
    assert_eq!(project.edit().0, None, "no build is known yet");
    project
}

#[test]
fn an_error_and_a_crash_of_the_file_alone_are_not_told() {
    let project = known("quick-wrong");
    let scratch = &project.scratch;
    for (file, text) in [("quick-fails", ""), ("quick-code", "crash")] {
        scratch.file(file, text.as_bytes());
        let (first, ended) = project.edit();
        assert_eq!(first, None);
        assert!(project.asked().contains("swift-frontend"));
        assert!(matches!(ended, Ended::Drew(..)), "{ended:?}");
        let _ = fs::remove_file(scratch.path().join("quick-fails"));
    }
}

/// Then nothing is known for the next edit.
#[test]
fn a_whole_build_that_fails_has_the_next_edit_wait_for_one() {
    let project = known("quick-broken");
    let scratch = &project.scratch;
    scratch.file("broken", b"error: no\n");
    let (first, ended) = project.edit();
    assert!(first.is_some());
    assert_eq!(ended, Ended::Failed("no".into()));
    fs::remove_file(scratch.path().join("broken")).unwrap();
    assert_eq!(project.edit().0, None);
    assert!(project.edit().0.is_some());
}

#[test]
fn a_save_during_a_whole_build_is_drawn_quickly_too() {
    let project = Project::new("quick-saves");
    project.says_commands();
    project.scratch.file("quick-code", b"code\n");
    project.edit();
    let card = fs::read(project.job(CARD, 0).file).unwrap();
    project.scratch.file("saves", &card);
    assert!(project.edit().0.is_some());
    assert!(
        project.edit().0.is_some(),
        "the saved one is the edited one"
    );
    // Another file saved during it is not in the build as it is now.
    let list = b"ROOT/app/Sources/Card.swift\nROOT/app/Sources/Row.swift\n";
    project.scratch.file("Card.SwiftFileList", list);
    let row = project
        .scratch
        .file("app/Sources/Row.swift", b"struct Row {}\n");
    let later = SystemTime::now() + Duration::from_secs(60);
    fs::File::open(row).unwrap().set_modified(later).unwrap();
    project.edit();
    assert_eq!(project.edit().0, None);
}
