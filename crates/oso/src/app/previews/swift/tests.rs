//! Tests of a whole drawing with a shell script in the place of `xcrun`, and one in the place of
//! the drawing program.
//!
//! Must not depend on: Xcode, a real app, or oso's own state directory.

use std::fs;

use oso_platform::privacy::PrivateDir;

use super::super::draws::Ends;
use super::super::picture::NO_PICTURE;
use super::*;
use crate::saver::tests::Scratch;

const CARD: &str = "#Preview { Text(\"a\") }";

/// Builds an app where it is told to, and compiles the script beside it as the drawing program.
const XCRUN: &str = r#"
here=$(dirname "$0"); echo "$1" >> "$here/asked"
case "$1 $2" in
"swiftc --version") echo "Swift 1 of a test" ;;
swiftc*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    cp "$here/drawer" "$out"; chmod 700 "$out" ;;
xcodebuild*) for arg; do case "$arg" in OTHER_SWIFT_FLAGS=*) echo "$arg" >> "$here/flags" ;; esac; done
    [ -f "$here/saves" ] && mv "$here/saves" "$here/app/Sources/Card.swift"
    [ -f "$here/waits" ] && { mv "$here/waits" "$here/runs"; sleep 60; }
    [ -f "$here/killed" ] && { rm "$here/killed"; kill -9 $$; }
    [ -f "$here/broken" ] && { cat "$here/broken"; exit 65; }
    while [ $# -gt 0 ]; do [ "$1" = -derivedDataPath ] && data=$2; shift; done
    app="$data/Build/Products/Debug/Card.app/Contents"; mkdir -p "$app/MacOS"
    echo app > "$app/MacOS/Card"; echo code > "$app/MacOS/Card.debug.dylib"; echo plist > "$app/Info.plist" ;;
"plutil -extract") printf invalid.example.app ;;
esac
"#;
const DRAWER: &str = "#!/bin/sh\necho \"$2 $4\" > \"$3\"\n";

struct Project {
    scratch: Scratch,
    tools: Tools,
    place: Place,
    handle: Handle,
}

impl Project {
    fn new(name: &str) -> Self {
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

    fn job(&self, text: &str, nth: usize) -> Job {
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
        }
    }

    fn draw(&self, job: &Job) -> (Result<PathBuf, Failed>, Option<Arc<Folder>>) {
        let mut folder = None;
        let drew = draw(job, &self.tools, &self.place, &self.handle, &mut folder);
        (drew, folder)
    }

    fn asked(&self) -> String {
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
        told(&(String::new(), 0), project.draw(&project.job(CARD, 0)).0)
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
        let drew = scope.spawn(move || super::draw(&job, tools, place, handle, &mut None));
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

    let own = BuildDir::take(state, &root.join("Card.xcodeproj"), "Card").unwrap();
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
    assert_eq!(told(&(String::new(), 0), drew), Ended::Stopped);
    assert_eq!(project.asked(), "");
}
