//! The build of a program that is debugged after it (ADR 0371): a run as any other, which its start waits
//! for.
//!
//! Must not depend on: the debugger's sessions.

use std::path::Path;

use super::offered::{Row, bytes_of};
use super::program::Program;
use super::results::{self, Results, TestTool};
use super::{App, Asked, ended};
use crate::app::shell_command::text::End;

/// Said of a test of another language's.
pub(super) const ONLY_RUST: &str = "oso debugs only Rust's tests so far";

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
}

/// The line that debugs one test, as a person could type it, and what oso knows beyond it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct TestLine {
    pub line: String,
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
/// For a person, if it is no test of cargo's.
pub(super) fn test_line(
    (root, real): (&Path, &Path),
    file: &Path,
    row: &Row,
) -> Result<TestLine, String> {
    if row.program != Program::Named("cargo") {
        return Err(ONLY_RUST.to_owned());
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
    Ok(TestLine { line, from, note })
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

/// Reads what a program of tests prints as it is debugged, for how they did.
#[derive(Debug)]
pub(in crate::app) struct Tested {
    reader: results::Reader,
    /// The line that has not ended.
    line: String,
    /// Whether a line of the harness's came.
    began: bool,
}

impl Default for Tested {
    fn default() -> Self {
        Self {
            reader: TestTool::Cargo.reader(),
            line: String::new(),
            began: false,
        }
    }
}

impl Tested {
    /// Reads `text`, cleaned, as it came.
    pub(in crate::app) fn read(&mut self, text: &str) {
        self.line.push_str(text);
        if let Some(end) = self.line.rfind('\n') {
            let rest = self.line.split_off(end + 1);
            let lines = std::mem::replace(&mut self.line, rest);
            self.began |= (lines.lines()).any(|line| line.starts_with("test result: "));
            self.reader.read(&lines, &mut |_, _| {});
        } else if self.line.len() > MAX_LINE {
            // None that tells of tests is as long.
            self.line.clear();
        }
    }

    /// How they did, for a person, once the program ended with `code`; `name` is what was debugged. `None`
    /// where its words do not tell, as of a harness of the project's own.
    pub(in crate::app) fn end(mut self, code: i64, name: &str) -> Option<String> {
        self.read("\n");
        let (results, _) = self.reader.finish();
        if results == Results::default() && !self.began {
            return None;
        }
        // What a test prints stands between its name and how it did, so its name may not be read.
        let results = results.of_one(Some(name));
        ended::tested(&results, &End::Code(i32::try_from(code).ok()?))
    }
}

impl App {
    /// Runs the build `asked` of a program to be debugged (ADR 0371), as [`Self::compile`] does.
    pub(in crate::app) fn compile_for_debugger(&mut self, asked: Asked) {
        self.compile(asked);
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
    use super::{Tested, declares, module};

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
        let mut tested = Tested::default();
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
}
