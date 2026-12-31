//! The tests of `[run]` in [`parse`](super::parse): the person's own commands for tests and a build, and
//! what is said of a bad one (ADR 0361).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use oso_core::buffer::Mode;

use super::run::{Part, Reads, RunSettings};
use super::tests::{Fixture, messages};

/// `text` as `[run]`, and what is said of it.
fn read(text: &str) -> (RunSettings, Vec<String>) {
    let loaded = Fixture::new().parse(text);
    let said = messages(&loaded);
    (loaded.settings.run, said)
}

fn text(text: &str) -> Part {
    Part::Text(text.to_owned())
}

#[test]
fn a_language_and_a_project_have_commands_of_their_own() {
    let (run, said) = read(
        r#"
[run]
env = ["JAVA_HOME"]
[run.tests.python]
at-point = ["pytest", "-x", "{file}::{test}"]
file = ["pytest", "{file}"]
reads = "pytest"
[run.projects."~/src/shop"]
compile = " just ci "
all = ["just", "test"]
"#,
    );
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(run.env, ["JAVA_HOME"]);
    let [(Mode::Python, python)] = &run.tests[..] else {
        panic!("{:?}", run.tests);
    };
    let at_point = python.at_point.as_ref().unwrap();
    assert_eq!(at_point.program, "pytest");
    let both = vec![Part::File, text("::"), Part::Test];
    assert_eq!(at_point.words, [vec![text("-x")], both]);
    assert_eq!(python.file.as_ref().unwrap().words, [[Part::File]]);
    assert_eq!((&python.all, python.reads), (&None, Some(Reads::Pytest)));
    let [shop] = &run.projects[..] else {
        panic!("{:?}", run.projects);
    };
    assert_eq!(shop.root, "~/src/shop");
    assert_eq!(shop.compile.as_deref(), Some("just ci"));
    assert_eq!(shop.tests.all.as_ref().unwrap().words, [[text("test")]]);
    assert_eq!(shop.tests.reads, None);
}

#[test]
fn braces_that_hold_no_name_are_text() {
    let words = r#"["a", "{}", "{1,2}", "{", "x{A}{{test}}", ""]"#;
    let (run, said) = read(&format!("[run.tests.go]\nat-point = {words}\n"));
    assert_eq!(said, Vec::<String>::new());
    let (_, go) = &run.tests[0];
    let last = vec![text("x{A}{"), Part::Test, text("}")];
    assert_eq!(
        go.at_point.as_ref().unwrap().words,
        [
            vec![text("{}")],
            vec![text("{1,2}")],
            vec![text("{")],
            last,
            vec![text("")]
        ]
    );
}

/// A command with a mistake is left out, and the mistake is told with its table and its key.
#[test]
fn a_command_that_would_run_something_else_is_told_and_left_out() {
    for (line, why) in [
        (
            r#"at-point = ["pytest", "{file}"]"#,
            "at-point needs a {test}",
        ),
        (r#"file = ["pytest"]"#, "file needs a {file}"),
        (
            r#"file = ["pytest", "{file}", "{test}"]"#,
            "file takes {file} and no {test}",
        ),
        (
            r#"all = ["pytest", "{file}"]"#,
            "all takes no {file} and no {test}",
        ),
        (
            r#"all = ["pytest", "{line}"]"#,
            "all has \"{line}\"; it takes {file} and {test}",
        ),
        (
            r#"all = ["{file}"]"#,
            "all takes a program that is written out",
        ),
        (
            r#"all = ["{tool}"]"#,
            "all takes a program that is written out",
        ),
        (r#"all = [""]"#, "all takes a"),
        (r#"all = ["a", "b\nc"]"#, "no line break"),
        (
            r#"all = []"#,
            "all takes a list of words, the program first: from 1 to 64",
        ),
        (
            r#"all = "pytest""#,
            "all takes a list of words, the program first: a string",
        ),
        (
            r#"all = ["./gradlew", "test"]"#,
            "a name on PATH or an absolute path",
        ),
        (
            r#"all = ["bin/test"]"#,
            "a name on PATH or an absolute path",
        ),
        (
            r#"reads = "go""#,
            "reads takes one of cargo, unittest, pytest, rspec, minitest, xcodebuild, not \"go\"",
        ),
        ("reads = 1", "not a number"),
        (
            r#"reads = "pytest""#,
            "reads needs an at-point, file or all",
        ),
        (r#"compile = "make""#, "unknown name \"compile\""),
    ] {
        let (run, said) = read(&format!("[run.tests.python]\n{line}\n"));
        assert_eq!(run, RunSettings::default(), "{line}");
        assert_eq!(said.len(), 1, "{line}: {said:?}");
        let table = said[0].contains("[run.tests.python]");
        assert!(table && said[0].contains(why), "{line}: {said:?}");
    }
}

#[test]
fn a_bad_table_is_told_and_the_others_are_kept() {
    for (text, why) in [
        ("[run]\nshell = 1", "unknown name \"shell\" in [run]"),
        ("[run]\nenv = [\"PATH\"]", "[run] env cannot pass \"PATH\""),
        ("[run.tests.cobol]", "not \"cobol\""),
        ("[run.tests.fundamental]", "not \"fundamental\""),
        (
            "[run.projects.shop]",
            "[run.projects] takes an absolute path",
        ),
        (
            "[run.projects.\"~/a\"]\ncompile = \"a\\nb\"",
            "compile takes a command as you type it",
        ),
        (
            "[run.projects.\"~/a\"]\ncompile = \"\"",
            "compile takes a command as you type it",
        ),
        (
            "[run.projects.\"~/a\"]\ncompile = [\"a\"]",
            "compile takes a command as you type it",
        ),
    ] {
        let more = "[run.tests.rust]\nall = [\"cargo\", \"nextest\", \"run\"]";
        let (run, said) = read(&format!("{text}\n{more}\n"));
        assert_eq!(said.len(), 1, "{text}: {said:?}");
        assert!(said[0].contains(why), "{text}: {said:?}");
        assert_eq!((run.tests.len(), run.projects.len()), (1, 0), "{text}");
    }
}
