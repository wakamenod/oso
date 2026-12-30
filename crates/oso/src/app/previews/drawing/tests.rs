//! Tests with a shell script in the place of `xcrun`, and one it "compiles" in the place of the
//! drawing program.
//!
//! Must not depend on: Xcode, a real app, or oso's own state directory.

use std::os::unix::fs::{PermissionsExt, symlink};

use oso_platform::privacy::PrivateDir;

use super::super::draws::Ends;
use super::*;
use crate::saver::tests::Scratch;

/// Notes what it is asked, and does as Apple's tools would.
const XCRUN: &str = r#"
printf '%s\n' "$*" >> "$(dirname "$0")/asked"
case "$1 $2" in
"swiftc --version") echo "Swift 1 of a test" ;;
swiftc*) while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
    cp "$(dirname "$0")/drawer" "$out"; chmod 700 "$out" ;;
"plutil -extract") case "$3" in CFBundleIdentifier) printf invalid.example.app ;; *) printf de ;; esac ;;
"plutil -replace") echo "$5" > "$6" ;;
esac
"#;

/// Says what it is given, and writes a picture.
const DRAWER: &str =
    "#!/bin/sh\nprintf '%s\\n' \"$HOME\" \"$CFFIXED_USER_HOME\" \"$@\" > \"$HOME/../said\"\n";

struct Project {
    scratch: Scratch,
    tools: Tools,
    place: BuildDir,
    trust: TrustedRoot,
    handle: Handle,
}

impl Project {
    /// `drawer` goes on where the drawing program has noted what it was given.
    fn new(name: &str, drawer: &str) -> Self {
        let scratch = Scratch::new(&format!("preview-drawing-{name}"));
        let root = fs::canonicalize(scratch.path()).unwrap();
        fs::create_dir(root.join("app")).unwrap();
        let state = root.join("state");
        PrivateDir::open(&state).unwrap();
        scratch.file("drawer", format!("{DRAWER}{drawer}\n").as_bytes());
        let xcrun = Tool::fake(&scratch.file("xcrun", XCRUN.as_bytes()), LIMIT);
        let project = Self {
            place: BuildDir::take(&state, &root.join("app"), "App", On::Mac).unwrap(),
            tools: Tools { xcrun, state },
            trust: TrustedRoot::for_tests(root.join("app")),
            handle: Handle::default(),
            scratch,
        };
        project.app("Card");
        project
    }

    /// The contents of the built app of this name.
    fn built(&self, name: &str) -> PathBuf {
        let products = self.place.data().join("Build/Products/Debug");
        products.join(format!("{name}.app/Contents"))
    }

    /// Adds a built app of this name.
    fn app(&self, name: &str) -> PathBuf {
        let app = self.built(name);
        for folder in ["MacOS", "Resources", "PlugIns/Widget.appex"] {
            fs::create_dir_all(app.join(folder)).unwrap();
        }
        fs::write(app.join("MacOS").join(name), "the app's own").unwrap();
        fs::write(app.join(format!("MacOS/{name}.debug.dylib")), "code").unwrap();
        fs::write(app.join("Info.plist"), "invalid.example.app").unwrap();
        fs::write(app.join("Resources/Assets.car"), "images").unwrap();
        symlink("Assets.car", app.join("Resources/Link")).unwrap();
        app
    }

    fn draw(&self) -> Result<PathBuf, Failed> {
        self.draw_with(None)
    }

    fn draw_with(&self, again: Option<&Rebuilt>) -> Result<PathBuf, Failed> {
        let to = self.place.path().join("picture.png");
        let picture = Picture {
            function: "oso_preview_ab_0",
            scale: 2,
            to: &to,
            again,
            phone: None,
            wide: false,
        };
        let by = Run {
            trust: &self.trust,
            handle: &self.handle,
        };
        draw(&self.tools, &self.place, &picture, by).map(|()| to)
    }

    fn asked(&self) -> Vec<String> {
        let asked = fs::read_to_string(self.scratch.path().join("asked")).unwrap_or_default();
        asked.lines().map(str::to_owned).collect()
    }
}

#[test]
fn the_copy_draws_and_the_built_app_stays() {
    let project = Project::new(
        "draws",
        "echo png > \"$3\"; echo page > \"$5\"; echo dark > \"$6\"; echo night > \"$7\"",
    );
    let built = project.built("Card");
    let picture = project.draw().unwrap();
    assert!(picture.is_file());
    let others = Kind::OTHERS.map(|kind| kind.file(&picture));
    let texts = others.each_ref().map(|to| fs::read_to_string(to).unwrap());
    assert_eq!(texts, ["page\n", "dark\n", "night\n"]);
    let [whole, dark, night] = &others;

    let own = project.place.path();
    let contents = own.join("drawn/App.app/Contents");
    let said = fs::read_to_string(own.join("said")).unwrap();
    let home = own.join("home");
    let want = [
        home.to_str().unwrap(),
        home.to_str().unwrap(),
        contents.join("MacOS/Card.debug.dylib").to_str().unwrap(),
        "oso_preview_ab_0",
        picture.to_str().unwrap(),
        "2",
        whole.to_str().unwrap(),
        dark.to_str().unwrap(),
        night.to_str().unwrap(),
        "-AppleLanguages",
        "(de)",
    ]
    .join("\n");
    assert_eq!(said.trim_end(), want);

    let read = |path: PathBuf| fs::read_to_string(path).unwrap();
    assert_eq!(
        read(contents.join("Info.plist")).trim(),
        "invalid.example.app.oso-preview"
    );
    assert_eq!(read(contents.join("Resources/Assets.car")), "images");
    assert_eq!(
        fs::read_link(contents.join("Resources/Link")).unwrap(),
        Path::new("Assets.car")
    );
    assert!(!contents.join("PlugIns").exists());
    assert_eq!(read(built.join("MacOS/Card")), "the app's own");
    assert_eq!(read(built.join("Info.plist")), "invalid.example.app");
    assert!(built.join("PlugIns/Widget.appex").is_dir());
}

#[test]
fn a_quick_library_takes_the_place_of_the_builds_in_the_copy_alone() {
    let project = Project::new("quick", "echo png > \"$3\"");
    let (own, built) = (project.place.path(), project.built("Card"));
    let new = |name: &str| {
        let new = own.join("quick/Build/Products/Debug").join(name);
        fs::create_dir_all(new.parent().unwrap()).unwrap();
        fs::write(&new, "quick").unwrap();
        new
    };
    let library = built.join("MacOS/Card.debug.dylib");
    // As Xcode names it.
    let named = plain(&library);
    let framework = "PackageFrameworks/Kit.framework/Versions/A/Kit";
    let old = project.place.data().join("Build/Products/Debug");
    let again = Rebuilt {
        app: named.clone(),
        libraries: vec![
            (named, new("Card.app/Contents/MacOS/Card.debug.dylib")),
            (old.join(framework), new(framework)),
        ],
    };
    // Not from an app that comes first, whose code is the old one.
    project.app("Another");
    project.draw_with(Some(&again)).unwrap();
    let read = |path: PathBuf| fs::read_to_string(path).unwrap();
    let copy = own.join("drawn/App.app/Contents/MacOS/Card.debug.dylib");
    assert_eq!(read(copy), "quick");
    assert_eq!(read(library), "code");
    let said = read(own.join("said"));
    let first = own.join("quick/Build/Products/Debug").join(framework);
    assert!(
        said.contains(&format!(
            ".dark.whole.png\n-OsoFirst\n{}\n-Apple",
            first.display()
        )),
        "{said}"
    );
}

#[test]
fn a_quick_library_that_the_copy_cannot_get_gives_no_picture() {
    let project = Project::new("quick-not", "echo png > \"$3\"");
    let products = project.place.data().join("Build/Products/Debug");
    let new = project.scratch.file("libKit.dylib", b"quick");
    let mut again = Rebuilt {
        app: project.built("Card").join("MacOS/Card.debug.dylib"),
        libraries: vec![(products.join("libKit.dylib"), new)],
    };
    let why = project.draw_with(Some(&again)).unwrap_err();
    assert!(matches!(why, Failed::Because(why) if why.contains("not new")));
    // Nor one for an app that is gone.
    again.app = products.join("Gone.app/Contents/MacOS/Gone.debug.dylib");
    again.libraries.clear();
    project.draw_with(Some(&again)).unwrap_err();
    assert!(
        !project.place.path().join("said").exists(),
        "nothing was started"
    );
}

#[test]
fn it_is_signed_with_no_identity_and_no_other_can_be_given() {
    let copy = Path::new("/state/App.app");
    let want = [
        "codesign",
        "--force",
        "--deep",
        "--sign",
        "-",
        "/state/App.app",
    ];
    assert_eq!(signing(copy), want.map(OsString::from));

    let project = Project::new("signs", "echo png > \"$3\"");
    project.draw().unwrap();
    let asked = project.asked();
    let signs: Vec<&String> = asked
        .iter()
        .filter(|line| line.contains("codesign"))
        .collect();
    let copy = project.place.path().join("drawn/App.app");
    assert_eq!(
        signs,
        [&format!(
            "codesign --force --deep --sign - {}",
            copy.display()
        )]
    );
}

#[test]
fn the_program_is_compiled_once_and_the_home_is_empty_each_time() {
    let project = Project::new("once", "ls -A \"$HOME\" > \"$3\"; : > \"$HOME/kept\"");
    for _ in 0..2 {
        let picture = project.draw().unwrap();
        assert_eq!(fs::read_to_string(&picture).unwrap(), "");
        fs::remove_file(picture).unwrap();
    }
    let compiled = |line: &&String| line.starts_with("swiftc") && line.contains("draw.swift");
    assert_eq!(project.asked().iter().filter(compiled).count(), 1);
}

#[test]
fn the_last_two_programs_are_kept() {
    let project = Project::new("programs", "echo png > \"$3\"");
    let all = project.tools.state.join(PROGRAMS.directory);
    let programs = || {
        let entries = fs::read_dir(&all).unwrap().map(|entry| entry.unwrap());
        let mut dirs: Vec<PathBuf> = entries
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        dirs
    };
    let draw_with = |version: &str| {
        let xcrun = XCRUN.replace("Swift 1", version);
        fs::write(project.scratch.path().join("xcrun"), xcrun).unwrap();
        fs::remove_file(project.draw().unwrap()).unwrap();
        programs()
    };
    let first = draw_with("Swift 1");
    assert_eq!(first.len(), 1);
    assert_eq!(draw_with("Swift 2").len(), 2);
    // Back to the first, so the second is the one unused for longest.
    let both = draw_with("Swift 1");
    let last = draw_with("Swift 3");
    assert_eq!(last.len(), 2);
    assert!(last.contains(&first[0]));
    assert_eq!(both.iter().filter(|one| last.contains(one)).count(), 1);
}

#[test]
fn a_program_that_another_oso_compiles_is_waited_for_until_a_stop() {
    let project = Project::new("waits", "echo png > \"$3\"");
    let name = hash_of(&format!("Swift 1 of a test\n\n{PROGRAM}"));
    let other = PROGRAMS
        .take(&project.tools.state, &name, Duration::ZERO)
        .unwrap();
    let compiled = |project: &Project| project.asked().iter().any(|line| line.contains("-o "));
    let drawn = thread::scope(|scope| {
        let draws = scope.spawn(|| project.draw());
        thread::sleep(Duration::from_millis(300));
        assert!(!draws.is_finished() && !compiled(&project));
        project.handle.stop();
        draws.join().unwrap()
    });
    assert_eq!(drawn, Err(Failed::Stopped));
    drop(other);

    let project = Project::new("after", "echo png > \"$3\"");
    let other = PROGRAMS
        .take(&project.tools.state, &name, Duration::ZERO)
        .unwrap();
    thread::scope(|scope| {
        let draws = scope.spawn(|| project.draw());
        thread::sleep(Duration::from_millis(300));
        assert!(!compiled(&project));
        drop(other);
        assert!(draws.join().unwrap().is_ok());
    });
}

#[test]
fn another_app_of_the_scheme_is_tried_if_the_first_has_no_such_preview() {
    let has = "case \"$1\" in *Watch*) echo png > \"$3\" ;; *) exit 4 ;; esac";
    let project = Project::new("second", has);
    assert_eq!(project.draw(), Err(Failed::Scheme(NOT_IN_THE_APP.into())));
    project.app("Watch");
    assert!(project.draw().is_ok());
    // One whose code is in its program alone cannot be drawn from.
    let bare = project.app("Bare");
    fs::remove_file(bare.join("MacOS/Bare.debug.dylib")).unwrap();
    let products = project.place.products();
    let found: Vec<String> = apps(&project.place)
        .into_iter()
        .map(|app| app.program)
        .collect();
    assert_eq!(found, ["Card", "Watch"]);
    fs::remove_dir_all(products).unwrap();
    assert_eq!(project.draw(), Err(Failed::Scheme(NO_APP.into())));
}

#[test]
fn why_there_is_no_picture_is_told() {
    let told = |name: &str, drawer: &str| match Project::new(name, drawer).draw() {
        Err(Failed::Because(why)) => why,
        other => panic!("{other:?}"),
    };
    let crash = "echo 'App/Card.swift:28: Fatal error: nil' >&2; exit 5";
    assert_eq!(
        told("crash", crash),
        "The preview was not drawn: App/Card.swift:28: Fatal error: nil"
    );
    assert_eq!(
        told("why", "echo 'oso: no view' >&2; exit 3"),
        "The preview was not drawn: no view"
    );
    assert_eq!(
        told("silent", "kill -9 $$"),
        "The preview was not drawn: it said nothing"
    );
    assert_eq!(told("nothing", ""), "The drawing gave no picture.");
}

#[test]
fn a_tool_that_fails_and_a_stop_end_it() {
    let project = Project::new("fails", "echo png > \"$3\"");
    let xcrun = project.scratch.path().join("xcrun");
    fs::write(
        &xcrun,
        XCRUN.replace(
            "swiftc*)",
            "codesign*) echo 'not signed'; exit 1 ;;\nswiftc*)",
        ),
    )
    .unwrap();
    assert_eq!(project.draw(), Err(because("codesign failed: not signed")));
    assert!(
        !project.place.path().join("said").exists(),
        "an app that is not signed does not run"
    );
    fs::write(
        &xcrun,
        XCRUN.replace("printf invalid.example.app", "printf 'a b'"),
    )
    .unwrap();
    assert!(matches!(project.draw(), Err(Failed::Because(why)) if why.contains("bundle ID")));
    fs::write(&xcrun, XCRUN).unwrap();
    project.handle.stop();
    assert_eq!(project.draw(), Err(Failed::Stopped));
}

#[test]
fn a_copy_keeps_modes_and_ends_at_its_limits() {
    let scratch = Scratch::new("preview-drawing-copy");
    let from = scratch.path().join("from");
    fs::create_dir(&from).unwrap();
    let app = App {
        path: from.clone(),
        program: String::new(),
        on: On::Mac,
    };
    let program = from.join("program");
    fs::write(&program, "").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let to = scratch.path().join("to");
    copy_app(&app, &to, &|| false).unwrap();
    let mode = fs::metadata(to.join("program"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755);
    assert!(
        copy_app(&app, &to, &|| false).is_err(),
        "over nothing that is there"
    );
    let mut left = 0;
    let other = scratch.path().join("other");
    assert!(copy_tree(&from, &other, (0, &mut left), &|| false).is_err());
    let other = scratch.path().join("deep");
    assert!(copy_tree(&from, &other, (MAX_DEPTH + 1, &mut 9), &|| false).is_err());
}

#[test]
fn nothing_is_written_through_a_link_of_the_app() {
    let project = Project::new("links", "echo png > \"$3\"");
    let built = project.built("Card");
    let outside = project.scratch.file("Info.plist", b"the project's");
    fs::remove_file(built.join("Info.plist")).unwrap();
    symlink(&outside, built.join("Info.plist")).unwrap();
    assert_eq!(project.draw(), Err(because(LINKED)));
    assert_eq!(fs::read_to_string(&outside).unwrap(), "the project's");

    let project = Project::new("folder", "echo png > \"$3\"");
    let built = project.built("Card");
    let elsewhere = project.scratch.path().join("elsewhere");
    fs::rename(built.join("MacOS"), &elsewhere).unwrap();
    symlink(&elsewhere, built.join("MacOS")).unwrap();
    assert_eq!(project.draw(), Err(because(LINKED)));
    let own = fs::read_to_string(elsewhere.join("Card")).unwrap();
    assert_eq!(own, "the app's own");
}

/// An app whose `place` in its contents links to `to`, and the drawing from it.
fn linked(name: &str, place: &str, to: &Path) -> (Project, Result<PathBuf, Failed>) {
    let project = Project::new(name, "echo png > \"$3\"");
    let link = project.built("Card").join(place);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(to, link).unwrap();
    let drawn = project.draw();
    (project, drawn)
}

#[test]
fn an_app_with_a_link_that_leaves_it_is_not_signed() {
    let scratch = Scratch::new("preview-drawing-outside");
    let outside = scratch.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("A"), "the project's").unwrap();
    let places = [
        ("_CodeSignature", outside.clone()),
        ("Frameworks", outside.clone()),
        ("Frameworks/Kit.framework", outside.clone()),
        ("Frameworks/libA.dylib", outside.join("A")),
        ("Frameworks/libB.dylib", outside.join("none")),
        ("Resources/Up", "../../../../..".into()),
    ];
    for (number, (place, to)) in places.iter().enumerate() {
        let (project, drawn) = linked(&format!("out-{number}"), place, to);
        assert_eq!(drawn, Err(because(LINKED)), "{place}");
        let changes = |line: &String| line.contains("codesign") || line.contains("-replace");
        assert!(!project.asked().iter().any(changes), "{place}");
    }
    let names: Vec<_> = (fs::read_dir(&outside).unwrap())
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["A"]);
    assert_eq!(
        fs::read_to_string(outside.join("A")).unwrap(),
        "the project's"
    );
}

#[test]
fn a_link_inside_the_app_stays() {
    let project = Project::new("inside", "echo png > \"$3\"");
    let kit = project.built("Card").join("Frameworks/Kit.framework");
    fs::create_dir_all(kit.join("Versions/A")).unwrap();
    fs::write(kit.join("Versions/A/Kit"), "code").unwrap();
    symlink("A", kit.join("Versions/Current")).unwrap();
    symlink("Versions/Current/Kit", kit.join("Kit")).unwrap();
    project.draw().unwrap();
    let copy = project
        .place
        .path()
        .join("drawn/App.app/Contents/Frameworks/Kit.framework");
    assert_eq!(
        fs::read_link(copy.join("Versions/Current")).unwrap(),
        Path::new("A")
    );
    assert_eq!(fs::read_to_string(copy.join("Kit")).unwrap(), "code");
}

/// The first picture is there whole or not at all, so what goes wrong with the other kinds does not lose it.
#[test]
fn a_crash_after_the_first_picture_keeps_it() {
    let crash = "echo png > \"$3\"; echo 'Fatal error: no dark look' >&2; exit 5";
    let project = Project::new("crash-after", crash);
    project.built("Card");
    let picture = project.draw().unwrap();
    assert_eq!(fs::read_to_string(&picture).unwrap(), "png\n");
    assert!(!Kind::OTHERS[0].file(&picture).exists());
}
