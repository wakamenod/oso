//! Tests of the person's own commands of `[run]` (ADR 0361), in directories of their own.
//!
//! Must not depend on: a tool; nothing is run.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;
use oso_core::editor::NamedTest;

use super::super::offered::Row;
use super::super::results::TestTool;
use super::super::test_command::{Not, Which};
use super::{project, row};
use crate::config::{OwnCommand, OwnProject, OwnTests, Part, Reads, RunSettings};

fn test(modules: &[&str], name: &str, call: bool) -> NamedTest {
    NamedTest {
        name: name.into(),
        modules: modules.iter().map(|&name| name.into()).collect(),
        range: 0..1,
        call,
        arguments: None,
    }
}

fn command(program: &str, words: &[&[Part]]) -> Option<OwnCommand> {
    Some(OwnCommand {
        program: program.into(),
        words: words.iter().map(|word| word.to_vec()).collect(),
    })
}

fn text(text: &str) -> Part {
    Part::Text(text.into())
}

/// `[run.tests.python]` and `[run.tests.javascript]`.
fn settings() -> RunSettings {
    let python = OwnTests {
        at_point: command("pytest", &[&[Part::File, text("::"), Part::Test]]),
        file: command("pytest", &[&[Part::File]]),
        all: None,
        reads: Some(Reads::Pytest),
    };
    let script = OwnTests {
        at_point: command("run it", &[&[Part::Test], &[text("in="), Part::File]]),
        ..OwnTests::default()
    };
    RunSettings {
        tests: vec![(Mode::Python, python), (Mode::JavaScript, script)],
        ..RunSettings::default()
    }
}

fn asked(run: &RunSettings, file: &str, mode: Mode, which: Which<'_>) -> Option<Result<Row, Not>> {
    let root = Path::new("/w/shop");
    row(run, (root, &root.join(file), mode), which, &[])
}

#[test]
fn a_command_gets_the_file_and_the_whole_name_and_runs_at_the_root() {
    let run = settings();
    let one = test(&["Sums"], "test_adds", false);
    let row = asked(&run, "a b/x_test.py", Mode::Python, Which::One(&one));
    let row = row.unwrap().unwrap();
    assert_eq!(row.text, "pytest 'a b/x_test.py::Sums::test_adds'");
    assert_eq!(row.words, ["a b/x_test.py::Sums::test_adds"]);
    assert_eq!(
        (row.tests.as_ref(), &*row.file),
        (Some(&TestTool::Pytest), "config.toml")
    );
    assert_eq!(row.directory(Path::new("/w/shop")), Path::new("/w/shop"));
    // A file whose tests oso does not find is the person's to run.
    let row = asked(&run, "x.py", Mode::Python, Which::File(&[]));
    assert_eq!(row.unwrap().unwrap().text, "pytest x.py");
    // What has no command of the person's is left to oso's own.
    assert_eq!(asked(&run, "x.py", Mode::Python, Which::All), None);
    assert_eq!(asked(&run, "x.rs", Mode::Rust, Which::File(&[])), None);
}

/// As Gradle, Maven and `swift test` say a test in a class in another.
#[test]
fn a_whole_name_is_as_the_language_s_tools_say_it() {
    let one = test(&["Sums", "Inner"], "adds two", false);
    for (mode, name) in [
        (Mode::Java, "Sums$Inner.adds two"),
        (Mode::Kotlin, "Sums$Inner.adds two"),
        (Mode::Swift, "Sums/Inner/adds two"),
        (Mode::Rust, "Sums::Inner::adds two"),
    ] {
        assert_eq!(super::whole_name(&one, mode), name);
    }
}

/// What a file's path or a test's name says is never read again, nor as an option.
#[test]
fn what_is_put_in_is_neither_read_again_nor_an_option() {
    let run = settings();
    let words = |file: &str, name: &str| {
        let one = test(&[], name, true);
        let row = asked(&run, file, Mode::JavaScript, Which::One(&one))?;
        Some(row.map(|row| row.words))
    };
    let row = words("{test}.js", "{file} '$(x)'").unwrap().unwrap();
    assert_eq!(row, ["{file} '$(x)'", "in={test}.js"]);
    for name in ["-x", "@x", "+x", "a\nb", "a\u{1b}b"] {
        let refused = words("a.js", name).unwrap();
        assert!(
            matches!(refused, Err(Not::Said(_))),
            "{name:?}: {refused:?}"
        );
    }
    assert_eq!(words("a.js", ""), Some(Err(Not::Unnamed)));
    assert!(matches!(words("a\nb.js", "x"), Some(Err(Not::Said(_)))));
    for (file, given) in [
        ("-c.py", "./-c.py"),
        ("@a.py", "./@a.py"),
        ("+a.py", "./+a.py"),
        ("b/-c.py", "b/-c.py"),
    ] {
        let row = asked(&run, file, Mode::Python, Which::File(&[]));
        assert_eq!(row.unwrap().unwrap().words, [given]);
    }
    // A file of no project's.
    let out = row_out(&run);
    assert!(matches!(out, Some(Err(Not::Said(_)))), "{out:?}");
}

fn row_out(run: &RunSettings) -> Option<Result<Row, Not>> {
    let file = Path::new("/w/other/a.py");
    row(
        run,
        (Path::new("/w/shop"), file, Mode::Python),
        Which::File(&[]),
        &[],
    )
}

/// A repository and a worktree of it, in a directory of their own, removed at the end.
struct Trees(PathBuf);

impl Trees {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("oso-own-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let entry = base.join("shop/.git/worktrees/fix");
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::create_dir_all(base.join("fix")).unwrap();
        let back = format!("{}\n", base.join("fix/.git").display());
        std::fs::write(entry.join("gitdir"), back).unwrap();
        let claim = format!("gitdir: {}\n", entry.display());
        std::fs::write(base.join("fix/.git"), claim).unwrap();
        Self(base)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Trees {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_project_s_command_goes_first_and_its_worktrees_have_it_too() {
    let trees = Trees::new("trees");
    let (shop, fix) = (trees.at("shop"), trees.at("fix"));
    let mut run = settings();
    run.projects = vec![OwnProject {
        root: shop.display().to_string(),
        compile: Some("just ci".into()),
        tests: OwnTests {
            file: command("just", &[&[text("t")], &[Part::File]]),
            ..OwnTests::default()
        },
    }];
    let trusted = [shop.clone(), fix.clone()];
    for root in [&shop, &fix] {
        let of = |which| {
            let file = root.join("a.py");
            row(&run, (root, &file, Mode::Python), which, &trusted)
        };
        let file = of(Which::File(&[])).unwrap().unwrap();
        assert_eq!((file.text.as_str(), file.tests), ("just t a.py", None));
        // What the project does not have is the language's.
        let one = test(&[], "test_a", false);
        let one = of(Which::One(&one)).unwrap().unwrap();
        assert_eq!(one.text, "pytest a.py::test_a");
        let compile = project(&run, root, &trusted).unwrap().compile.as_deref();
        assert_eq!(compile, Some("just ci"));
    }
    // Not where the main repository is not trusted, or does not record the worktree back.
    assert_eq!(project(&run, &fix, std::slice::from_ref(&fix)), None);
    std::fs::write(shop.join(".git/worktrees/fix/gitdir"), "/w/x/.git\n").unwrap();
    assert_eq!(project(&run, &fix, &trusted), None);
    assert_eq!(project(&run, &trees.at("none"), &trusted), None);
}

/// `-only-testing` runs none of the newer library's by a name with no brackets, and `xcodebuild` then ends with 0.
#[test]
fn xcodebuild_gets_the_newer_library_s_names_with_their_brackets() {
    let tests = OwnTests {
        at_point: command(
            "xcodebuild",
            &[&[text("test")], &[text("-only-testing:T/"), Part::Test]],
        ),
        reads: Some(Reads::Xcodebuild),
        ..OwnTests::default()
    };
    let run = RunSettings {
        tests: vec![(Mode::Swift, tests)],
        ..RunSettings::default()
    };
    let named = |name: &str, arguments| {
        let one = NamedTest {
            arguments,
            ..test(&["Sums", "Inner"], name, false)
        };
        let row = asked(&run, "T/a.swift", Mode::Swift, Which::One(&one)).unwrap();
        row.map(|row| (row.words[1].clone(), row.tests))
    };
    let words = |arguments| named("testAdds", arguments);
    let raw = named("`adds two`", Some(false)).unwrap_err();
    assert!(
        matches!(&raw, Not::Said(why) if why.contains("in backquotes")),
        "{raw:?}"
    );
    let of = |name: &str| {
        Ok((
            format!("-only-testing:T/Sums/Inner/{name}"),
            Some(TestTool::Xcodebuild),
        ))
    };
    assert_eq!(words(None), of("testAdds"));
    assert_eq!(words(Some(false)), of("testAdds()"));
    let why = words(Some(true)).unwrap_err();
    assert!(
        matches!(&why, Not::Said(why) if why.contains("a test with arguments")),
        "{why:?}"
    );
}
