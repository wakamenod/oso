//! The build of a program that is debugged after it (ADR 0371): a run as any other, which its start waits
//! for.
//!
//! Must not depend on: the debugger's sessions.

use std::path::Path;

use super::built::Builds;
use super::offered::{self, Row, Step, bytes_of};
use super::program::Program;
use super::results::{self, Results, TestTool};
use super::{App, Asked, ended};
use crate::app::shell_command::text::End;

/// Said of a test of another language's.
pub(super) const ONLY_THESE: &str = "oso debugs only Rust's, Go's and Python's tests so far";

/// The longest line kept of a program of tests that has not ended.
const MAX_LINE: usize = 64 * 1024;

impl Asked {
    /// The build `command` of the debugging session that starts as `start`, at `root`.
    pub(in crate::app) fn build(root: &Path, command: &str, start: u64) -> Self {
        Self {
            root: root.to_owned(),
            directory: root.to_owned(),
            command: command.to_owned(),
            secret: false,
            row: None,
            debug: Some(start),
        }
    }

    /// Nothing, for the debugging session that starts as `start`: it waits for the files of `root` alone.
    pub(in crate::app) fn no_build(root: &Path, start: u64) -> Self {
        Self::build(root, "", start)
    }

    /// The start that waits for its files alone, if `self` is of one.
    pub(super) fn only_files(&self) -> Option<u64> {
        self.debug
            .filter(|_| self.row.is_none() && self.command.is_empty())
    }

    /// The build of cargo's with `words`, run `below` `root` with `variable` set, of the debugging session
    /// that starts as `start`: with no shell, and only while the project is trusted.
    pub(in crate::app) fn build_by_cargo(
        root: &Path,
        (below, words, variable): (&str, &[String], &str),
        start: u64,
    ) -> Self {
        let row = Row::of_build(below, words, variable);
        Self {
            directory: row.directory(root),
            command: row.text.clone(),
            row: Some(row),
            ..Self::build(root, "", start)
        }
    }

    /// The same of Go's build with `words`.
    pub(in crate::app) fn build_by_go(
        root: &Path,
        (below, words): (&str, Vec<String>),
        start: u64,
    ) -> Self {
        let row = Row::of_go_build(below, words);
        Self {
            directory: row.directory(root),
            command: row.text.clone(),
            row: Some(row),
            ..Self::build(root, "", start)
        }
    }

    /// What has `tool`, uv or Poetry, make a Python program's environment ready by `words`, and then by `then`, of the
    /// debugging session that starts as `start`: as a build, with no shell and only while the project is trusted.
    pub(in crate::app) fn ready_by_tool(
        root: &Path,
        (below, tool, words): (&str, &'static str, Vec<String>),
        then: Option<Vec<String>>,
        start: u64,
    ) -> Self {
        let row = Row::of_tool(below, (tool, words), then);
        Self {
            directory: row.directory(root),
            command: row.text.clone(),
            row: Some(row),
            ..Self::build(root, "", start)
        }
    }
}

impl Row {
    /// The row that has `tool`, uv or Poetry, make an environment ready by `words` `below` the root, and then by those of
    /// `then`, and say its Python.
    pub(super) fn of_tool(
        below: &str,
        (tool, words): (&'static str, Vec<String>),
        then: Option<Vec<String>>,
    ) -> Self {
        let of = if below.is_empty() {
            String::new()
        } else {
            offered::shown(below, &[])
        };
        let command = offered::shown(tool, &words);
        let program = (Program::Named(tool), words);
        let mut row = Self::plain("pyproject.toml", program, &command, &of);
        below.clone_into(&mut row.below);
        row.builds = Some(Builds::OfTool);
        match then {
            Some(words) => row.followed_by(Step {
                program: tool,
                words,
            }),
            None => row,
        }
    }
}

/// The line that debugs one test, as a person could type it, and what oso knows beyond it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct TestLine {
    pub line: String,
    /// The program that builds or runs it, and what the prompt says beside it: the file that says how, or the tool.
    pub by: (Program, &'static str),
    /// The file, from its package, in which the program that has the test begins, where the line leaves
    /// several.
    pub from: Option<&'static str>,
    /// What to tell the person of the choice between two programs.
    pub note: Option<String>,
}

/// The line that debugs the test that `row` runs, of `file` in the project at `root`, whose real path is
/// `real`. It reads the disk.
///
/// # Errors
///
/// For a person, if it is no test of cargo's, Go's or Python's.
pub(super) fn test_line(
    (root, real): (&Path, &Path),
    file: &Path,
    row: &Row,
) -> Result<TestLine, String> {
    if row.program == Program::Named("go") {
        // What it writes is for a person here.
        let words = row.words.iter().filter(|word| *word != "-json");
        let words: Vec<String> = words.cloned().collect();
        return Ok(TestLine {
            line: row.text_with("go", &words),
            by: (row.program.clone(), "go.mod"),
            from: None,
            note: None,
        });
    }
    if let Program::Python(_) = row.program {
        let mut words = row.words.clone();
        let of_pytest = row.tests == Some(TestTool::Pytest);
        if of_pytest {
            // What the test prints comes at once, and not only once it failed.
            words.insert(2, "-s".to_owned());
        }
        return Ok(TestLine {
            line: row.text_with("python", &words),
            by: (
                row.program.clone(),
                if of_pytest { "pytest" } else { "unittest" },
            ),
            from: None,
            note: None,
        });
    }
    if row.program != Program::Named("cargo") {
        return Err(ONLY_THESE.to_owned());
    }
    let mut words = row.words.clone();
    let of = |word: &str| row.words.iter().any(|of| of == word);
    let mut note = None;
    if of("--lib") && of("--bins") {
        let package = row.directory(root);
        let module = file.strip_prefix(package.join("src")).ok().and_then(module);
        let says = |file: &str| {
            let text = bytes_of(&package.join("src").join(file), real).unwrap_or_default();
            module.is_some_and(|module| declares(&String::from_utf8_lossy(&text), module))
        };
        let (library, main) = (says("lib.rs"), says("main.rs"));
        let in_main = main && !library;
        words.retain(|word| word != if in_main { "--lib" } else { "--bins" });
        if library == main {
            let file = file.strip_prefix(root).unwrap_or(file).display();
            note = Some(format!(
                "{file} is debugged in the library, src/lib.rs. src/main.rs may have it too."
            ));
        }
    }
    // The person asked for this one, so one marked `#[ignore]` runs too.
    words.push("--include-ignored".to_owned());
    let from = (words.iter().any(|word| word == "--bins")).then_some("src/main.rs");
    let line = row.text_with("cargo", &words);
    Ok(TestLine {
        line,
        by: (row.program.clone(), "Cargo.toml"),
        from,
        note,
    })
}

/// The module that the file `below` `src` is, or is in, in the program's own file.
fn module(below: &Path) -> Option<&str> {
    let first = Path::new(below.components().next()?.as_os_str());
    first.file_stem()?.to_str()
}

/// Whether `text`, a program's own file, has `mod NAME;` for `module`, on a line of its own but for what
/// stands before it.
fn declares(text: &str, module: &str) -> bool {
    (text.lines())
        .map(|line| line.split("//").next().unwrap_or_default().trim_end())
        .filter_map(|line| line.strip_suffix(';')?.trim_end().strip_suffix(module))
        .map(|line| line.strip_suffix("r#").unwrap_or(line))
        .filter(|line| line.ends_with(char::is_whitespace))
        .filter_map(|line| line.trim_end().strip_suffix("mod"))
        .any(|line| line.is_empty() || line.ends_with(char::is_whitespace))
}

/// Whose tests a debugged program runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum TestsOf {
    Cargo,
    Go,
    Pytest,
    Unittest,
}

/// Reads what a program of tests prints as it is debugged, for how they did.
#[derive(Debug)]
pub(in crate::app) struct Tested {
    reader: Harness,
    /// The line that has not ended.
    line: String,
    /// Whether a line of the harness's came.
    began: bool,
}

/// Whose words tell how the tests did.
#[derive(Debug)]
enum Harness {
    /// Rust's.
    Cargo(results::Reader),
    /// Go's, as `-test.v` has it, with whether a test began that did not end.
    Go(Results, bool),
    /// pytest's or unittest's, and what begins a line that only it writes.
    Python(results::Reader, &'static str),
}

impl Tested {
    pub(in crate::app) fn new(of: TestsOf) -> Self {
        Self {
            reader: match of {
                TestsOf::Cargo => Harness::Cargo(TestTool::Cargo.reader()),
                TestsOf::Go => Harness::Go(Results::default(), false),
                TestsOf::Pytest => Harness::Python(TestTool::Pytest.reader(), "collected "),
                TestsOf::Unittest => Harness::Python(TestTool::Unittest.reader(), "Ran "),
            },
            line: String::new(),
            began: false,
        }
    }

    /// Whether what it tells comes on the program's error stream, as unittest's does.
    pub(in crate::app) fn is_told_as_errors(&self) -> bool {
        matches!(self.reader, Harness::Python(_, "Ran "))
    }

    /// Reads `text`, cleaned, as it came.
    pub(in crate::app) fn read(&mut self, text: &str) {
        self.line.push_str(text);
        if let Some(end) = self.line.rfind('\n') {
            let rest = self.line.split_off(end + 1);
            let lines = std::mem::replace(&mut self.line, rest);
            match &mut self.reader {
                Harness::Cargo(reader) => {
                    self.began |= (lines.lines()).any(|line| line.starts_with("test result: "));
                    reader.read(&lines, &mut |_, _| {});
                }
                Harness::Go(results, open) => {
                    for line in lines.lines() {
                        self.began |= go_line(line, results, open);
                    }
                }
                Harness::Python(reader, own) => {
                    self.began |= (lines.lines()).any(|line| line.starts_with(*own));
                    reader.read(&lines, &mut |_, _| {});
                }
            }
        } else if self.line.len() > MAX_LINE {
            // None that tells of tests is as long.
            self.line.clear();
        }
    }

    /// How they did, for a person, once the program ended with `code`; `name` is what was debugged. `None`
    /// where its words do not tell, as of a harness of the project's own.
    pub(in crate::app) fn end(mut self, code: i64, name: &str) -> Option<String> {
        self.read("\n");
        let results = match self.reader {
            Harness::Cargo(reader) | Harness::Python(reader, _) => reader.finish().0,
            Harness::Go(mut results, open) => {
                // What a test prints with no line's end stands before how it did, which is not read then.
                match code {
                    0 if open => results.passed += 1,
                    _ if open => results.failed += 1,
                    _ => {}
                }
                results
            }
        };
        if results == Results::default() && !self.began {
            return None;
        }
        // What a test prints stands between its name and how it did, so its name may not be read.
        let results = results.of_one(Some(name));
        ended::tested(&results, &End::Code(i32::try_from(code).ok()?))
    }
}

/// Reads a line of a program of Go's tests; whether it is one of the harness's. A test in another one is counted
/// with that.
fn go_line(line: &str, results: &mut Results, open: &mut bool) -> bool {
    if let Some(name) = line.strip_prefix("=== RUN   ") {
        *open |= !name.contains('/');
        return true;
    }
    for (begins, count) in [
        ("--- PASS: ", &mut results.passed),
        ("--- FAIL: ", &mut results.failed),
        ("--- SKIP: ", &mut results.ignored),
    ] {
        if line.starts_with(begins) {
            *count += 1;
            *open = false;
            return true;
        }
    }
    line == "testing: warning: no tests to run"
}

impl App {
    /// Runs the build `asked` of a program to be debugged (ADR 0371), as [`Self::compile`] does.
    pub(in crate::app) fn compile_for_debugger(&mut self, asked: Asked) {
        if asked.only_files().is_some() {
            // What runs there may go on.
            self.run_with_files(asked);
        } else {
            self.compile(asked);
        }
        self.step_held();
    }

    /// Whether the command that ran last for `root` is a build that a debugging session made of a
    /// `cargo run`: none that a person would run for a program they name.
    pub(in crate::app) fn last_was_cargo_s(&self, root: &Path) -> bool {
        (self.editor.run_command(root))
            .and_then(|(_, command, _)| self.runs.ran.of(root, command))
            .is_some_and(|row| row.builds.is_some())
    }

    /// Whether the build of the debugging session that starts as `start` runs or waits to.
    pub(in crate::app) fn build_goes_on(&self, start: u64) -> bool {
        let of = |asked: &Asked| asked.debug == Some(start);
        self.runs
            .waiting
            .as_ref()
            .is_some_and(|(asked, _)| of(asked))
            || self.runs.held.iter().any(|held| of(&held.asked))
            || (self
                .shells
                .runs
                .iter()
                .filter_map(|run| run.compiling.as_ref()))
            .any(|run| of(&run.asked) || run.then.as_ref().is_some_and(of))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_is_found_where_it_is_declared() {
        let text = "use a::b;\npub mod cart;\n#[cfg(unix)] mod r#type;\npub(crate) mod x ; // mod late;\nmodcart2;\nmod inline { }\n// mod none;\n";
        for name in ["cart", "type", "x"] {
            assert!(declares(text, name), "{name}");
        }
        for name in ["art", "late", "cart2", "inline", "none", "b"] {
            assert!(!declares(text, name), "{name}");
        }
        assert_eq!(module("cart.rs".as_ref()), Some("cart"));
        assert_eq!(module("cart/total.rs".as_ref()), Some("cart"));
    }

    /// What is said of `text`, which came in pieces of `size` bytes, and the end with `code`.
    fn said(text: &str, size: usize, code: i64) -> Option<String> {
        let mut tested = Tested::new(TestsOf::Cargo);
        for piece in text.as_bytes().chunks(size) {
            tested.read(std::str::from_utf8(piece).unwrap());
        }
        tested.end(code, "a::adds")
    }

    /// As the harness writes it with `--nocapture`, where the test printed `hello`.
    const ONE: &str = "\nrunning 1 test\ntest a::adds ... hello\nok\n\n\
        test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.00s\n\n";

    #[test]
    fn the_end_says_how_the_test_did_whatever_it_printed() {
        for size in [1, 7, 4096] {
            assert_eq!(said(ONE, size, 0).as_deref(), Some("a::adds passed"));
            let failed = ONE.replace("ok. 1 passed; 0 failed", "FAILED. 0 passed; 1 failed");
            assert_eq!(said(&failed, size, 101).as_deref(), Some("a::adds failed"));
        }
    }

    /// As cargo's own program wrote it, with the panic between the name and how it did.
    #[test]
    fn a_test_that_panics_failed() {
        let text = "\nrunning 1 test\ntest a::adds ... \nthread 'a::adds' (225490850) panicked at src/lib.rs:10:18:\n\
            assertion `left == right` failed\n  left: 3\n right: 4\n\
            note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\nFAILED\n\n\
            failures:\n\nfailures:\n    a::adds\n\n\
            test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s\n\n";
        for size in [1, 4096] {
            assert_eq!(said(text, size, 101).as_deref(), Some("a::adds failed"));
        }
    }

    #[test]
    fn a_name_that_matched_nothing_is_no_pass() {
        let none =
            "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured\n";
        assert_eq!(said(none, 64, 0).as_deref(), Some("No test ran"));
        let ignored = none.replace("0 ignored", "1 ignored");
        assert_eq!(
            said(&ignored, 64, 0).as_deref(),
            Some("No test ran: 1 ignored")
        );
    }

    #[test]
    fn a_program_that_tells_nothing_or_too_little_did_not_pass() {
        assert_eq!(said("hello\n", 64, 0), None);
        // As a test that calls `exit` does.
        assert_eq!(
            said("running 1 test\n", 64, 0).as_deref(),
            Some("a test program ended early")
        );
        // It counted as passed, and the program failed after it.
        let end = said(ONE, 64, 3);
        assert!(!end.is_some_and(|end| end.contains("passed")));
    }

    fn go_told(printed: &str, code: i64) -> Option<String> {
        let mut tested = Tested::new(TestsOf::Go);
        // As it may come.
        for piece in printed.split_inclusive(' ') {
            tested.read(piece);
        }
        tested.end(code, "TestAdd")
    }

    #[test]
    fn go_s_own_words_tell_how_a_test_did() {
        let run = "=== RUN   TestAdd\n";
        for (printed, code, wanted) in [
            ("--- PASS: TestAdd (0.00s)\nPASS\n", 0, "TestAdd passed"),
            (
                "    a_test.go:4: no\n--- FAIL: TestAdd (0.00s)\nFAIL\n",
                1,
                "TestAdd failed",
            ),
            (
                "--- SKIP: TestAdd (0.00s)\nPASS\n",
                0,
                "No test ran: 1 ignored",
            ),
            // One in it is not another one.
            (
                "=== RUN   TestAdd/two\n--- PASS: TestAdd (0.00s)\n    --- PASS: TestAdd/two (0.00s)\nPASS\n",
                0,
                "TestAdd passed",
            ),
            // What it prints may leave no line of its own for the end, or it may have none.
            (
                "hello--- PASS: TestAdd (0.00s)\nPASS\n",
                0,
                "TestAdd passed",
            ),
            ("panic: no\n", 2, "TestAdd failed"),
            (
                "--- PASS: TestAdd (0.00s)\n=== RUN   TestSub\n--- FAIL: TestSub (0.00s)\nFAIL\n",
                1,
                "1 failed, 1 passed",
            ),
        ] {
            assert_eq!(
                go_told(&(run.to_owned() + printed), code).as_deref(),
                Some(wanted),
                "{printed}"
            );
        }
        let none = "testing: warning: no tests to run\nPASS\n";
        assert_eq!(go_told(none, 0).as_deref(), Some("No test ran"));
        // A `TestMain` of the project's own may run none, and say what it likes.
        assert_eq!(go_told("hello\n", 0), None);
    }

    #[test]
    fn python_s_tools_tell_how_a_test_did() {
        let told = |of, text: &str, code| {
            let mut tested = Tested::new(of);
            tested.read(text);
            tested.end(code, "test_adds")
        };
        let pytest = |end: &str| {
            format!(
                "==== test session starts ====\ncollected 1 item\n\nt/test_a.py hello\n.\n\n{end}\n"
            )
        };
        let (pass, fail) = ("==== 1 passed in 0.01s ====", "==== 1 failed in 0.02s ====");
        let said = told(TestsOf::Pytest, &pytest(pass), 0);
        assert_eq!(said.as_deref(), Some("test_adds passed"));
        let said = told(TestsOf::Pytest, &pytest(fail), 1);
        assert_eq!(said.as_deref(), Some("test_adds failed"));
        let rule = "-".repeat(70);
        let unittest = |end: &str| {
            format!(
                "test_adds (t.test_a.Adds.test_adds) ... ok\n\n{rule}\nRan 1 test in 0.000s\n\n{end}\n"
            )
        };
        let said = told(TestsOf::Unittest, &unittest("OK"), 0);
        assert_eq!(said.as_deref(), Some("t.test_a.Adds.test_adds passed"));
        let said = told(TestsOf::Unittest, &unittest("FAILED (failures=1)"), 1);
        assert!(said.is_some_and(|said| said.contains("failed")));
        // Neither began, as where pytest is not there.
        assert_eq!(told(TestsOf::Pytest, "No module named pytest\n", 1), None);
        assert!(Tested::new(TestsOf::Unittest).is_told_as_errors());
        assert!(!Tested::new(TestsOf::Pytest).is_told_as_errors());
    }

    #[test]
    fn a_python_test_s_line_is_one_that_a_person_could_type() {
        let root = Path::new("/w");
        let line = |tests: TestTool, words: &[&str]| {
            let command = super::super::test_command::TestCommand {
                program: Program::Python(super::super::program::Python::Own),
                words: words.iter().map(|&word| word.to_owned()).collect(),
                directory: root.join("tools"),
            };
            let row = Row::of_tests(root, command, tests).unwrap();
            test_line((root, root), Path::new("/w/tools/t/test_a.py"), &row).unwrap()
        };
        let found = line(
            TestTool::Pytest,
            &["-m", "pytest", "t/test_a.py::Adds::test_b"],
        );
        assert_eq!(
            found.line,
            "cd tools && python -m pytest -s t/test_a.py::Adds::test_b"
        );
        assert_eq!(found.by.1, "pytest");
        let words = ["-m", "unittest", "-v", "t.test_a.Adds.test_b"];
        let found = line(TestTool::Unittest, &words);
        assert_eq!(
            found.line,
            "cd tools && python -m unittest -v t.test_a.Adds.test_b"
        );
    }

    #[test]
    fn a_go_test_s_line_is_one_that_a_person_could_type() {
        let words = ["test", "-json", "-run", "^TestAdd$", "./cart"];
        let mut row = Row::of_go_build("tools/x", words.map(str::to_owned).to_vec());
        let root = Path::new("/w");
        let line = |row: &Row| test_line((root, root), Path::new("/w/a_test.go"), row).unwrap();
        let found = line(&row);
        assert_eq!(found.line, "cd tools/x && go test -run '^TestAdd$' ./cart");
        assert_eq!(found.by, (Program::Named("go"), "go.mod"));
        assert_eq!(found.from, None);
        row.program = Program::Named("swift");
        let said = test_line((root, root), Path::new("/w/a.swift"), &row).unwrap_err();
        assert_eq!(said, ONLY_THESE);
    }
}
