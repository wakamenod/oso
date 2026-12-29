//! Tests with a shell script in the place of `xcrun`, and a build folder as Xcode leaves one.
//!
//! Must not depend on: Xcode, or oso's own state directory.

use oso_platform::privacy::PrivateDir;

use super::super::picture::On;
use super::*;
use crate::app::previews::build::Handle;
use crate::git::TrustedRoot;
use crate::saver::tests::Scratch;

const XCRUN: &str = r#"
here=$(dirname "$0"); echo "$1" >> "$here/asked"
[ -f "$here/does-$1" ] && . "$here/does-$1"
case "$*" in *-driver-print-jobs*) cat "$here/jobs"; exit ;; esac
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
echo made > "$out"
"#;
const LOG: &str = "
SwiftDriver App normal arm64
    cd ROOT/app
    builtin-SwiftDriver -- /X/swiftc -module-name App @DATA/I/App.SwiftFileList -dependency-scan-serialize-diagnostics-path DATA/I/scan.dia

Ld DATA/P/App.app/Contents/MacOS/App.debug.dylib normal
    cd ROOT/app
    /X/clang -dynamiclib -filelist DATA/I/App.LinkFileList -o DATA/P/App.app/Contents/MacOS/App.debug.dylib
";
const JOBS: &str = "/X/swift-frontend -frontend -c -primary-file ROOT/app/Card.swift ROOT/app/Row.swift -o DATA/I/Card.o
/X/swift-frontend -frontend -c ROOT/app/Card.swift -primary-file ROOT/app/Row.swift -o DATA/I/Row.o
";

struct Project {
    scratch: Scratch,
    root: PathBuf,
    place: BuildDir,
    trust: TrustedRoot,
    handle: Handle,
    last: Last,
}

impl Project {
    /// One whose whole build went well just now.
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("preview-again-{name}"));
        let root = fs::canonicalize(scratch.path()).unwrap();
        PrivateDir::open(root.join("state")).unwrap();
        let place = BuildDir::take(&root.join("state"), &root.join("app"), "App", On::Mac).unwrap();
        let mut project = Self {
            trust: TrustedRoot::for_tests(root.join("app")),
            handle: Handle::default(),
            last: Last::default(),
            scratch,
            root,
            place,
        };
        for (file, text) in [
            ("app/Card.swift", "struct Card {}\n"),
            ("app/Row.swift", "struct Row {}\n"),
            ("xcrun", XCRUN),
            ("jobs", &project.said(JOBS)),
        ] {
            project.write(&project.root.join(file), text);
        }
        for (file, text) in [
            (
                "I/App.SwiftFileList",
                "ROOT/app/Card.swift\nROOT/app/Row.swift\n",
            ),
            ("I/App.LinkFileList", "DATA/I/Card.o\nDATA/I/Row.o\n"),
            (
                "Build/Products/Debug/App.app/Contents/MacOS/App.debug.dylib",
                "old",
            ),
        ] {
            project.write(&project.place.data().join(file), &project.said(text));
        }
        let log = project.said(LOG);
        project.last.begins().take(log.as_bytes());
        project.last.went(&project.place.data(), later());
        project
    }

    /// `text` as Xcode writes it, without the `/private` of a path.
    fn said(&self, text: &str) -> String {
        let name = |path: &Path| plain(path).to_str().unwrap().to_owned();
        text.replace("DATA/P", "DATA/Build/Products/Debug")
            .replace("DATA", &name(&self.place.data()))
            .replace("ROOT", &name(&self.root))
    }

    fn write(&self, file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn build(&self, file: &str) -> Result<Option<Rebuilt>, Failed> {
        let tool = Tool::fake(&self.root.join("xcrun"), Duration::from_secs(60));
        let by = Run {
            trust: &self.trust,
            handle: &self.handle,
        };
        let file = self.root.join("app").join(file);
        self.last.build(&tool, &self.place, &file, by)
    }

    fn asked(&self) -> String {
        fs::read_to_string(self.scratch.path().join("asked")).unwrap_or_default()
    }

    /// Every file below the build's own folder with its text.
    fn data(&self) -> Vec<(PathBuf, String)> {
        let (mut left, mut found) = (vec![self.place.data()], Vec::new());
        while let Some(dir) = left.pop() {
            for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
                match entry.file_type().unwrap().is_dir() {
                    true => left.push(entry.path()),
                    false => {
                        let text = fs::read_to_string(entry.path()).unwrap();
                        found.push((entry.path(), text));
                    }
                }
            }
        }
        found.sort();
        found
    }
}

fn later() -> SystemTime {
    SystemTime::now() + Duration::from_secs(1)
}

#[test]
fn an_edited_file_is_compiled_and_linked_in_a_folder_of_its_own() {
    let project = Project::new("edit");
    let before = project.data();
    // Twice, as a second one begins with an empty folder.
    for text in ["struct Card { var a = 1 }\n", "struct Card { var a = 2 }\n"] {
        project.write(&project.root.join("app/Card.swift"), text);
        let built = project.build("Card.swift").unwrap().unwrap();
        assert_eq!(built.app, built.libraries[0].0.canonicalize().unwrap());
        let [(old, new)] = built.libraries.as_slice() else {
            panic!("{built:?}")
        };
        let library = "Build/Products/Debug/App.app/Contents/MacOS/App.debug.dylib";
        assert_eq!(plain(old), plain(&project.place.data().join(library)));
        assert_eq!(*new, project.place.path().join(OWN).join(library));
        assert_eq!(fs::read_to_string(new).unwrap(), "made\n");
        let list = project.place.path().join("quick/I/App.LinkFileList");
        let (own, data) = (project.place.path().join(OWN), project.place.data());
        let want = format!(
            "{}/I/Card.o\n{}/I/Row.o\n",
            own.display(),
            plain(&data).display()
        );
        assert_eq!(fs::read_to_string(list).unwrap(), want);
    }
    assert_eq!(project.asked(), "swiftc\nswift-frontend\nclang\n".repeat(2));
    assert_eq!(project.data(), before, "the build's own files");
}

#[test]
fn what_is_not_surely_known_starts_nothing() {
    let none = |project: &Project, file: &str| {
        assert_eq!(project.build(file), Ok(None), "{file}");
        assert_eq!(project.asked(), "");
    };
    let project = Project::new("closed");
    none(&project, "New.swift");
    project.write(&project.root.join("app/Row.swift"), "struct Row { }\n");
    none(&project, "Card.swift");
    fs::remove_file(project.root.join("app/Row.swift")).unwrap();
    none(&project, "Card.swift");

    // A build that began, one that did not say its commands, and one with a file written since.
    let mut project = Project::new("begun");
    project.last.begins();
    none(&project, "Card.swift");
    project
        .last
        .went(&project.place.data(), SystemTime::UNIX_EPOCH);
    none(&project, "Card.swift");
    project.last = Last::default();
    project.last.went(&project.place.data(), later());
    none(&project, "Card.swift");
}

/// As the names of an app's pictures, which each first build writes.
#[test]
fn a_file_the_build_writes_itself_is_no_edit() {
    let mut project = Project::new("generated");
    let own = project.place.data().join("I/Names.swift");
    let (list, names) = (
        "I/App.SwiftFileList",
        "ROOT/app/Card.swift\nDATA/I/Names.swift\n",
    );
    project.write(&project.place.data().join(list), &project.said(names));
    let begun = later();
    project.write(&own, "enum Names {}\n");
    let written = fs::File::open(&own).unwrap();
    written
        .set_modified(begun + Duration::from_secs(1))
        .unwrap();
    project.last.went(&project.place.data(), begun);
    assert!(project.build("Card.swift").unwrap().is_some());
    project.write(&own, "enum Names { case a }\n");
    assert_eq!(project.build("Card.swift"), Ok(None));
}

#[test]
fn an_error_is_left_to_xcode_and_a_stop_is_one() {
    for program in ["swiftc", "swift-frontend", "clang"] {
        let project = Project::new(&format!("error-{program}"));
        let does = project.root.join(format!("does-{program}"));
        project.write(&does, "exit 1\n");
        assert_eq!(project.build("Card.swift"), Ok(None), "{program}");
        assert!(project.asked().ends_with(&format!("{program}\n")));
    }
    // Another file changes while it links.
    let project = Project::new("during");
    let row = project.said("echo >> ROOT/app/Row.swift\n");
    project.write(&project.root.join("does-clang"), &row);
    assert_eq!(project.build("Card.swift"), Ok(None));

    let project = Project::new("stop");
    project.trust.revoke();
    assert_eq!(project.build("Card.swift"), Err(Failed::Stopped));
    assert_eq!(project.asked(), "");
}

#[test]
fn all_of_it_has_one_limit() {
    let project = Project::new("limit");
    project.write(&project.root.join("does-swift-frontend"), "sleep 60\n");
    let tool = Tool::fake(&project.root.join("xcrun"), Duration::from_secs(60));
    let by = Run {
        trust: &project.trust,
        handle: &project.handle,
    };
    let file = project.root.join("app/Card.swift");
    let begun = Instant::now();
    let until = begun + Duration::from_secs(2);
    let built = project.last.built(&tool, &project.place, &file, by, until);
    assert_eq!(built, None);
    assert!(begun.elapsed() < Duration::from_secs(30));
    assert!(!project.asked().contains("clang"));
}
