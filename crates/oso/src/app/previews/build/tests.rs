//! Tests of a build with a shell script in the place of `xcrun`.
//!
//! Must not depend on: Xcode, or oso's own state directory.

use std::fs;
use std::sync::{Arc, Barrier};

use super::*;
use crate::saver::tests::Scratch;

/// How long a test waits for a script to start or end, which takes long under load.
const PATIENCE: Duration = Duration::from_secs(60);

/// A project with a build directory, and a script that `xcrun` is.
struct Project {
    scratch: Scratch,
    tool: Tool,
    place: BuildDir,
    trust: TrustedRoot,
    handle: Arc<Handle>,
}

impl Project {
    fn new(name: &str, script: &str, limit: Duration) -> Self {
        let scratch = Scratch::new(&format!("preview-build-{name}"));
        fs::create_dir(scratch.path().join("app")).unwrap();
        let root = fs::canonicalize(scratch.path()).unwrap();
        let state = root.join("state");
        oso_platform::privacy::PrivateDir::open(&state).unwrap();
        let tool = Tool::fake(&scratch.file("xcrun", script.as_bytes()), limit);
        Self {
            tool,
            place: BuildDir::take(&state, &root.join("app"), "App", On::Mac).unwrap(),
            trust: TrustedRoot::for_tests(root.join("app")),
            handle: Arc::default(),
            scratch,
        }
    }

    fn build(&self) -> Result<(), Failed> {
        self.ended().and_then(|built| built)
    }

    fn ended(&self) -> Result<Result<(), Failed>, Failed> {
        let overlay = self.place.copies.path().join("overlay.yaml");
        let place = (&self.place, overlay.as_path());
        build(
            &self.tool,
            &target(self.trust.path(), "App"),
            &self.trust,
            place,
            &mut Steps::default(),
            &self.handle,
        )
    }

    fn file(&self, name: &str) -> PathBuf {
        self.trust.path().join(name)
    }
}

fn target(dir: &Path, scheme: &str) -> Target {
    Target {
        dir: dir.to_owned(),
        project: "App.xcodeproj".into(),
        workspace: false,
        scheme: scheme.into(),
    }
}

fn because(why: &str) -> Result<(), Failed> {
    Err(Failed::Because(why.into()))
}

#[test]
fn a_stand_in_that_cannot_run_is_never_replaced_by_the_real_tools() {
    for bad in ["", "xcrun", "/nowhere/xcrun"] {
        assert!(xcrun(Some(bad.into())).is_err(), "{bad}");
    }
}

#[test]
fn it_is_started_as_the_adr_says() {
    let project = Project::new(
        "words",
        "pwd > said; for word; do printf '%s\\n' \"$word\" >> said; done",
        LIMIT,
    );
    project.build().unwrap();
    let said = fs::read_to_string(project.file("said")).unwrap();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let (data, copies) = (project.place.data(), project.place.copies.path());
    let want = format!(
        "{}\nxcodebuild\n-project\nApp.xcodeproj\n-scheme\nApp\n-configuration\nDebug\n-derivedDataPath\n{}\n\
         -destination\nplatform=macOS,arch={arch}\nENABLE_DEBUG_DYLIB=YES\nCODE_SIGNING_ALLOWED=NO\n\
         OTHER_SWIFT_FLAGS=$(inherited) -vfsoverlay \"{}/overlay.yaml\" {}\n\
         -disableAutomaticPackageResolution\nbuild\n",
        project.trust.path().display(),
        data.display(),
        copies.display(),
        project.place.flag(),
    );
    assert_eq!(said, want);
}

#[test]
fn apples_tools_are_found_through_xcrun() {
    let tool = Tool::find().unwrap();
    assert!(tool.first.is_empty() && tool.limit == LIMIT);
}

#[test]
fn names_that_would_be_something_else_are_refused() {
    let place = Project::new("names", "", LIMIT).place;
    let overlay = Path::new("/o");
    let dir = Path::new("/p");
    for scheme in ["", "-quiet", "a\nb"] {
        assert!(
            arguments(&target(dir, scheme), &place, overlay).is_err(),
            "{scheme:?}"
        );
    }
    for overlay in ["/a\"b", "/a$(HOME)", "/a\\b", "/a'b"] {
        assert!(arguments(&target(dir, "App"), &place, Path::new(overlay)).is_err());
    }
    let workspace = Target {
        workspace: true,
        ..target(dir, "My App")
    };
    let args = arguments(&workspace, &place, Path::new("/with space")).unwrap();
    assert!(args.contains(&"-workspace".into()) && args.contains(&"My App".into()));
    let flags = format!(
        "OTHER_SWIFT_FLAGS=$(inherited) -vfsoverlay \"/with space\" {}",
        place.flag()
    );
    assert!(args.contains(&flags.into()));
}

/// No simulator is named, so none is started or looked for.
#[test]
fn an_iphones_is_built_for_every_simulator_beside_the_macs() {
    let project = Project::new("iphone", "", LIMIT);
    let root = fs::canonicalize(project.scratch.path()).unwrap();
    let take = |on| BuildDir::take(&root.join("state"), &root.join("app"), "App", on);
    // The Mac's is in use, and is another.
    let place = take(On::IPhone).unwrap();
    assert_ne!(place.data(), project.place.data());
    let args = arguments(&target(&root, "App"), &place, Path::new("/o")).unwrap();
    let at = (args.iter().position(|arg| arg == "-destination")).unwrap();
    assert_eq!(args[at + 1], "generic/platform=iOS Simulator");
    assert_eq!(args[at + 2], format!("ARCHS={}", arch()).as_str());
    assert!(
        place
            .products()
            .ends_with("Build/Products/Debug-iphonesimulator")
    );
}

#[test]
fn only_one_with_an_exit_code_ended_by_itself() {
    let ended = |name: &str, script: &str, limit| Project::new(name, script, limit).ended();
    assert_eq!(ended("went", "exit 0", LIMIT), Ok(Ok(())));
    assert!(matches!(ended("failed", "exit 65", LIMIT), Ok(Err(_))));
    let by_signal = "echo 'error: x'; kill -9 $$";
    assert_eq!(ended("signal", by_signal, LIMIT), because("x").map(Ok));
    let limit = Duration::from_millis(200);
    assert!(ended("late", "sleep 300", limit).is_err());
}

#[test]
fn the_first_error_is_told_with_its_place() {
    let project = Project::new(
        "error",
        "echo 'note: x'; echo 'error: later'; echo \"$PWD/Sources/Card.swift:9:32: error: cannot find 'extra' in scope\"; \
         echo \"$PWD/B.swift:1:1: error: second\"; exit 65",
        LIMIT,
    );
    assert_eq!(
        project.build(),
        because("Sources/Card.swift:9:32: cannot find 'extra' in scope")
    );
    let errors = |text: &str| {
        let mut errors = Errors::new(Path::new("/private/tmp/app"), On::Mac);
        // In pieces, as they come.
        for piece in text.as_bytes().chunks(7) {
            errors.take(piece);
        }
        errors.said()
    };
    assert_eq!(
        errors("/tmp/app/A.swift:1:2: error: short name"),
        "A.swift:1:2: short name"
    );
    assert_eq!(
        errors("/else/A.swift:1:2: error: of a package\n"),
        "/else/A.swift:1:2: of a package"
    );
    assert_eq!(errors("error: no such module 'X'\n"), "no such module 'X'");
    assert_eq!(
        errors("/tmp/app/A.swift:1:2: error: a\u{1b}[31m\n"),
        "A.swift:1:2: a\\u{1b}[31m"
    );
    assert_eq!(
        errors("** BUILD FAILED **\n"),
        "The build failed and named no error."
    );
    for (said, other_scheme) in [
        (
            "xcodebuild: error: The project named \"App\" does not contain a scheme named \"Shop\".\n",
            true,
        ),
        ("error: no such module 'X'\n", false),
    ] {
        let mut errors = Errors::new(Path::new("/tmp/app"), On::Mac);
        errors.take(said.as_bytes());
        assert_eq!(
            matches!(errors.failed(), Failed::Scheme(_)),
            other_scheme,
            "{said}"
        );
    }
    for on in [On::Mac, On::IPhone] {
        let mut errors = Errors::new(Path::new("/tmp/app"), on);
        errors
            .take(b"xcodebuild: error: Unable to find a destination matching the provided one:\n");
        assert_eq!(errors.failed(), Failed::NotFor(on));
    }
    // What Xcode wrote for a project with a package, once with no `Package.resolved`, once with an old one.
    for why in [
        "a resolved file is required when automatic dependency resolution is disabled and should be placed at /a.",
        "an out-of-date resolved file was detected at /a, which is not allowed when automatic dependency resolution \
         is disabled; please make sure to update the file",
    ] {
        let said =
            format!("xcodebuild: error: Could not resolve package dependencies:\n  {why}\n\n");
        assert_eq!(errors(&said), NOT_RESOLVED);
    }
    assert_eq!(
        errors(
            "xcodebuild: error: Could not resolve package dependencies:\n  no network\n  more\n"
        ),
        "Could not resolve package dependencies: no network"
    );
    let long = format!(
        "/tmp/app/A.swift:1:2: error: {}\nerror: b\n",
        "x".repeat(100_000)
    );
    assert!(errors(&long).chars().count() <= MAX_SAID + 1);
}

/// What is started below the script in a group of its own, by its number in the file `below`.
const BELOW: &str = "set -m; trap 'exit 1' INT; sleep 300 & echo $! > below; ";

fn below(project: &Project) -> Carried {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let text = fs::read_to_string(project.file("below")).unwrap_or_default();
        if let Ok(pid) = text.trim().parse()
            && let Some(at) = process::start_time(pid).unwrap()
        {
            return Carried::new(pid, at);
        }
        assert!(Instant::now() < deadline, "it did not start");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_stop_ends_all_it_started() {
    let project = Project::new(
        "stop",
        &format!("{BELOW} while :; do sleep 0.1; done"),
        LIMIT,
    );
    let ended = thread::scope(|scope| {
        let builds = scope.spawn(|| project.build());
        let left = below(&project);
        // Seen by the next look.
        thread::sleep(Duration::from_millis(600));
        project.handle.stop();
        (builds.join().unwrap(), left)
    });
    assert_eq!(ended.0, Err(Failed::Stopped));
    assert!(!ended.1.runs().unwrap());
    assert_eq!(
        project.build(),
        Err(Failed::Stopped),
        "none starts after it"
    );
}

#[test]
fn what_a_build_that_ended_left_ends_too() {
    let script = format!("{BELOW} sleep 0.6; : > ends");
    let project = Project::new("left", &script, LIMIT);
    let left = thread::scope(|scope| {
        let builds = scope.spawn(|| project.build());
        let left = below(&project);
        builds.join().unwrap().unwrap();
        left
    });
    assert!(project.file("ends").exists());
    assert!(!left.runs().unwrap());
}

#[test]
fn one_that_takes_too_long_and_lost_trust_end_it() {
    let project = Project::new("late", "sleep 300", Duration::from_secs(1));
    assert_eq!(
        project.build(),
        because("xcodebuild took over 1 seconds and was ended.")
    );
    let project = Project::new("trust", ": > started; sleep 300", LIMIT);
    let ended = thread::scope(|scope| {
        let builds = scope.spawn(|| project.build());
        let deadline = Instant::now() + PATIENCE;
        while !project.file("started").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        project.trust.revoke();
        builds.join().unwrap()
    });
    assert_eq!(ended, Err(Failed::Stopped));
    fs::remove_file(project.file("started")).unwrap();
    assert!(project.build().is_err());
    assert!(
        !project.file("started").exists(),
        "nothing starts without trust"
    );
}

#[test]
fn leaving_asks_it_to_end() {
    let project = Project::new(
        "leave",
        &format!("{BELOW} while :; do sleep 0.1; done"),
        LIMIT,
    );
    let left = thread::scope(|scope| {
        let builds = scope.spawn(|| project.build());
        let left = below(&project);
        project.handle.end();
        assert_eq!(builds.join().unwrap(), Err(Failed::Stopped));
        left
    });
    assert!(!left.runs().unwrap());
    assert!(project.scratch.path().exists());
}

/// The build started it just before, with no look since, and it ignores `SIGTERM`.
#[test]
fn a_drawing_whose_thread_fell_leaves_nothing() {
    let stubborn = BELOW.replace("sleep 300 &", "(trap '' TERM; exec sleep 300) &");
    assert_ne!(stubborn, BELOW);
    let script = format!("{stubborn} echo said; sleep 300");
    let project = Project::new("fell", &script, LIMIT);
    let seen = Barrier::new(2);
    let left = thread::scope(|scope| {
        let runs = scope.spawn(|| {
            let (dir, trust) = (project.trust.path(), &project.trust);
            run(
                &project.tool,
                &[],
                (dir, trust),
                &project.handle,
                &mut |_| {
                    seen.wait();
                    panic!("a test's")
                },
            )
        });
        let left = below(&project);
        assert!(left.runs().unwrap(), "it leads a group of its own");
        seen.wait();
        assert!(runs.join().is_err());
        left
    });
    let deadline = Instant::now() + PATIENCE;
    while left.runs().unwrap() {
        assert!(Instant::now() < deadline, "it still runs");
        thread::sleep(Duration::from_millis(10));
    }
}
