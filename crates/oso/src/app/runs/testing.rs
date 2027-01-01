//! Running tests (ADR 0361, step 4): from what is asked to a command, on a thread, and the prompt
//! that shows the command the first time in a project.
//!
//! Must not depend on: how a tool names its tests or what it writes (`runs/test_command.rs`,
//! `runs/results.rs`), or how a process starts.
//!
//! - The command is a [`Row`] as those that a project's files offer: a program and its words, with no
//!   shell, only in a trusted project, whose trust is looked at again just before the start.
//! - It is shown once for each project and tool, until oso ends, a restart of it aside: `RET` runs it as it is, and what is
//!   typed in its place is the person's own command.
//! - With no test at the cursor or above it, the test command that ran last runs again ([`at_point`]
//!   is where that is chosen), as while mending the code that it tests.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::complete::Candidate;
use oso_core::editor::{NamedTest, TestsAsked};
use oso_core::minibuffer::PromptId;
use oso_core::rope::Rope;

use super::debugged::{ONLY_THESE, TestLine, test_line};
use super::offered::{Row, bytes_of, inside};
use super::program::Program;
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, test_command};
use super::{App, Asked, NOT_TRUSTED, UserEvent};
use super::{cmake, dart, gradle, haskell, jvm, maven, node, ocaml, own, python, ruby, swift};
use crate::commands::runs::COMPILE;
use crate::config::{Flutter, OwnCommand, RunSettings};

/// A project, and the tool whose command was shown there and run, or the person's own command as `[run]`
/// has it.
pub(super) type Agreed = (PathBuf, Program, Option<OwnCommand>);

fn agreed(root: &Path, row: &Row) -> Agreed {
    (root.to_path_buf(), row.program.clone(), row.own.clone())
}

/// What the host keeps of tests.
#[derive(Debug, Default)]
pub(super) struct Testing {
    /// The projects and the tools whose command was shown and run.
    pub(super) agreed: HashSet<Agreed>,
    /// The test command that ran last, by its root.
    pub(super) last: HashMap<PathBuf, Row>,
    /// The roots where a test command ran in this instance: one that a restart handed over is not.
    pub(super) here: HashSet<PathBuf>,
    /// The builds of CMake's projects that the person took.
    pub(super) builds: cmake::Picks,
    /// The recipes and targets that ran, each by its root and its command. No restart hands them over.
    seen: HashSet<(PathBuf, String)>,
    /// The root and the commands that a prompt shows now.
    shown: Option<(PromptId, PathBuf, Vec<Row>)>,
}

impl Testing {
    /// Notes that `row` runs for `root`, as tests or as a file's command.
    pub(super) fn ran(&mut self, root: &Path, row: &Row) {
        if row.is_tests() {
            self.agreed.insert(agreed(root, row));
            self.last.insert(root.to_path_buf(), row.clone());
            self.here.insert(root.to_path_buf());
        } else {
            self.seen.insert((root.to_path_buf(), row.text.clone()));
        }
    }

    /// Whether the person took the first of `rows` for `root` before, so that it runs with no prompt: for
    /// tests the tool's command, and for a recipe or a target that one.
    fn took(&self, root: &Path, rows: &[Row]) -> bool {
        rows.first().is_some_and(|row| {
            if row.is_tests() {
                self.agreed.contains(&agreed(root, row)) && self.builds.hold(root, rows)
            } else {
                (self.seen).contains(&(root.to_path_buf(), row.text.clone()))
            }
        })
    }

    /// The command that the prompt just answered with `command` showed.
    pub(super) fn taken(&mut self, command: &str) -> Option<Row> {
        let (_, root, rows) = self.shown.take()?;
        self.take(&root, rows, command)
    }

    /// The one of `rows` that reads `command`, which the person took for `root`.
    fn take(&mut self, root: &Path, mut rows: Vec<Row>, command: &str) -> Option<Row> {
        let row = rows.iter().position(|row| row.text == command)?;
        let row = rows.swap_remove(row);
        self.builds.take(root, &row, !rows.is_empty());
        Some(row)
    }
}

/// The command for what was asked, from its thread.
#[derive(Debug)]
pub(crate) struct TestFound {
    root: PathBuf,
    buffer: BufferId,
    /// It shows, whether or not it was before.
    show: bool,
    /// The command, several where the person is to choose one, or why there is none.
    found: Result<Vec<Row>, String>,
    /// The line for the debugger, if the test is to be debugged and not run.
    debug: Option<TestLine>,
}

impl TestFound {
    /// The `rows` found for what was asked in `buffer`, none of them for the debugger.
    pub(super) fn of_rows(
        root: PathBuf,
        buffer: BufferId,
        show: bool,
        found: Result<Vec<Row>, String>,
    ) -> Self {
        Self {
            root,
            buffer,
            show,
            found,
            debug: None,
        }
    }
}

/// What a search knows of the person's settings, of the roots they trust and of the builds they took.
type Known<'a> = (
    &'a RunSettings,
    &'a Flutter,
    &'a [PathBuf],
    &'a HashMap<String, String>,
);

/// The tests asked for, as their thread takes them.
enum Wanted {
    /// This one, with the line that it starts on, from 1, and its number in its group where alcotest could run it alone.
    One(NamedTest, usize, Option<usize>),
    File(Vec<NamedTest>),
    All,
}

impl App {
    /// `run-test-at-point` and the others: finds the command for `which` tests from the file of
    /// `buffer`. With `debug` the one at the cursor is debugged in place of a run (ADR 0371).
    pub(in crate::app) fn find_tests(
        &mut self,
        buffer: BufferId,
        which: TestsAsked,
        (show, debug): (bool, bool),
    ) {
        let root = self.editor.run_root(buffer);
        let Some(trust) = self.run_trust(&root) else {
            return self.editor.echo(NOT_TRUSTED);
        };
        let path = (self.editor.buffer(buffer)).and_then(|of| of.path().map(Path::to_path_buf));
        let known = self.editor.named_tests(buffer);
        let has_tests = path.as_deref().is_some_and(has_tests);
        let end = path.as_deref().and_then(Path::extension);
        if debug && !end.is_some_and(|end| end == "rs" || end == "go") {
            return self.editor.echo(ONLY_THESE);
        }
        if which != TestsAsked::All && has_tests && known.is_none() {
            return self
                .editor
                .echo("This file's tests are not known yet; try again");
        }
        let mut tests = known.unwrap_or_default();
        let wanted = 'wanted: {
            match which {
                TestsAsked::All => Wanted::All,
                TestsAsked::File => Wanted::File(tests),
                TestsAsked::AtPoint => {
                    let cursor = self.editor.window().selections.primary().cursor;
                    let Some(at_hand) = self.editor.buffer(buffer) else {
                        return;
                    };
                    let (text, mode) = (at_hand.text(), at_hand.mode());
                    let Some(at) = at_point(&tests, past_indentation(text, mode, cursor)) else {
                        // A file of OCaml's may be one test as a whole, with none that a library names.
                        if !(path.as_deref()).is_some_and(ocaml::is_ocaml) {
                            return match debug {
                                true => self.debug_last_test(buffer, &root),
                                false => self.last_test_again(root),
                            };
                        }
                        break 'wanted Wanted::File(tests);
                    };
                    let number = (path.as_deref().filter(|path| ocaml::is_ocaml(path)))
                        .and_then(|_| ocaml::alone::number(&tests, at, text));
                    let test = tests.swap_remove(at);
                    let line = text.offset_to_point(test.range.start).row + 1;
                    Wanted::One(test, line, number)
                }
            }
        };
        // All of them can be asked for where no file shows.
        let file = path.unwrap_or_else(|| {
            let last = self.editor.run_command(&root).map(|(last, ..)| last);
            asked_from(&root, &self.editor.process_directory(buffer), last).join("-")
        });
        let picked = self.runs.testing.builds.of_root(&root);
        let trusted = self.trusted_roots();
        let flutter = self.configuration.flutter().clone();
        // The person's own command is for a run: the debugger needs the program that cargo names, or Go makes.
        let run = match debug {
            true => RunSettings::default(),
            false => self.configuration.run().clone(),
        };
        let mode = (self.editor.buffer(buffer)).map_or(Mode::Fundamental, Buffer::mode);
        self.look_on_thread(move |_, _| {
            let found = match trust.check() {
                Ok(()) => {
                    let of = (&run, &flutter, &trusted[..], &picked);
                    found(&root, (&file, mode), &wanted, of).map_err(why)
                }
                Err(_) => Err(NOT_TRUSTED.to_owned()),
            };
            let (found, debug) = match found {
                Ok(rows) if debug => match line(&root, &file, &rows) {
                    Ok(line) => (Ok(rows), Some(line)),
                    Err(why) => (Err(why), None),
                },
                found => (found, None),
            };
            UserEvent::RunTests(Box::new(TestFound {
                root,
                buffer,
                show,
                found,
                debug,
            }))
        });
    }

    /// The roots of the projects that the person trusts now.
    pub(in crate::app) fn trusted_roots(&self) -> Vec<PathBuf> {
        (self.editor.trust_list().into_iter())
            .flat_map(|list| list.roots().iter().map(|root| root.path.clone()))
            .collect()
    }

    /// Runs the test command that ran last for `root` again.
    fn last_test_again(&mut self, root: PathBuf) {
        match self.runs.testing.last.get(&root).cloned() {
            Some(row) => self.run_row(root, row),
            None => {
                (self.editor).echo("No test is at the cursor or above it, and none ran here yet")
            }
        }
    }

    fn run_row(&mut self, root: PathBuf, row: Row) {
        self.compile(Asked::of_row(root, row));
    }

    /// The command for tests was found: runs it, or shows it first.
    pub(in crate::app) fn tests_found(&mut self, found: TestFound) {
        let TestFound {
            root,
            buffer,
            show,
            found,
            debug,
        } = found;
        self.request_redraw();
        let mut rows = match found {
            Ok(rows) => rows,
            Err(why) => return self.editor.echo(why),
        };
        if rows.is_empty() {
            return;
        }
        let agreed = !show && self.runs.testing.took(&root, &rows);
        if let Some(line) = debug {
            return self.debug_test_found(buffer, line, agreed);
        }
        if agreed {
            return self.run_row(root, rows.swap_remove(0));
        }
        // The person went on: a prompt now would take keys meant for something else.
        if self.editor.window().buffer() != buffer || self.editor.prompt().is_some() {
            return self.editor.echo("Not run, as you went on; ask again");
        }
        let Some(prompt) = self.open_host_prompt(COMPILE) else {
            return;
        };
        if (self.editor).list_under_text(prompt, listed(&rows), true) {
            self.runs.testing.shown = Some((prompt, root, rows));
        }
    }

    /// Notes that the person agreed to the tests of `tool`, cargo or Go, for `root`, by debugging one.
    pub(in crate::app) fn agree_to_tests_of(&mut self, tool: &'static str, root: &Path) {
        let agreed = (root.to_owned(), Program::Named(tool), None);
        self.runs.testing.agreed.insert(agreed);
    }

    /// Whether the prompt `prompt` shows the command for tests, and lists nothing else.
    pub(super) fn shows_test_command(&self, prompt: PromptId) -> bool {
        (self.runs.testing.shown.as_ref()).is_some_and(|(shown, ..)| *shown == prompt)
    }

    /// Forgets the command that a prompt showed, once that prompt is closed.
    pub(super) fn drop_test_command(&mut self) {
        let closed = |(prompt, ..): &(PromptId, PathBuf, Vec<Row>)| !self.is_open(*prompt);
        if self.runs.testing.shown.as_ref().is_some_and(closed) {
            self.runs.testing.shown = None;
        }
    }
}

/// The line that debugs the test that the first of `rows` runs.
fn line(root: &Path, file: &Path, rows: &[Row]) -> Result<TestLine, String> {
    let row = rows.first().ok_or("No command")?;
    let real = root.canonicalize().map_err(|error| error.to_string())?;
    test_line((root, &real), file, row)
}

/// Whether oso reads the tests of files as `path`.
fn has_tests(path: &Path) -> bool {
    let end = path.extension().and_then(|end| end.to_str());
    matches!(
        end,
        Some("rs" | "go" | "py" | "rb" | "dart" | "swift" | "hs" | "lhs" | "ml")
    ) || node::is_script(path)
        || jvm::is_jvm(path)
}

/// Where all tests of `root` are asked for from a buffer with no file that stands in `directory`. One of the
/// runs' stands in none of its own, only where oso started: that is where the `last` command of `root` ran.
fn asked_from(root: &Path, directory: &Path, last: Option<&Path>) -> PathBuf {
    let inside = [Some(directory), last];
    let found = (inside.into_iter().flatten()).find(|directory| directory.starts_with(root));
    found.unwrap_or(root).to_path_buf()
}

/// `cursor`, or where the text of its line begins if only blanks are before that: at the start of a
/// test's own line, that test is meant and not the one above it. In a literate file the text begins behind the `>`.
fn past_indentation(text: &Rope, mode: Mode, cursor: usize) -> usize {
    let row = text.offset_to_point(cursor).row;
    let blanks = |range| {
        let bytes = text.chunks_in_range(range).flat_map(str::bytes);
        bytes
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count()
    };
    let line = text.line_start(row);
    let first = text.chunks_in_range(line..text.line_end(row)).next();
    let marked = mode == Mode::LiterateHaskell && first.is_some_and(|text| text.starts_with('>'));
    let start = line + usize::from(marked);
    let cursor = cursor.max(start);
    if blanks(start..cursor) < cursor - start {
        return cursor;
    }
    cursor + blanks(cursor..text.line_end(row))
}

/// Which of `tests`, by where they start, runs for `cursor`: the one that it is in, else the last
/// above it.
fn at_point(tests: &[NamedTest], cursor: usize) -> Option<usize> {
    tests
        .partition_point(|test| test.range.start <= cursor)
        .checked_sub(1)
}

/// The command for `wanted` from `file`, of `mode`, under `root`, as rows, of which the person takes one: the person's
/// own of `run`, else oso's. `flutter` is `[flutter]`, and `picked` the builds of CMake's that were taken before.
fn found(
    root: &Path,
    (file, mode): (&Path, Mode),
    wanted: &Wanted,
    (run, flutter, trusted, picked): Known<'_>,
) -> Result<Vec<Row>, Not> {
    let real = root.canonicalize().map_err(|_| Not::Package)?;
    let which = match wanted {
        Wanted::One(test, ..) => Which::One(test),
        Wanted::File(tests) => Which::File(tests),
        Wanted::All => Which::All,
    };
    let there = |path: &Path| inside(path, &real).is_some_and(|path| path.is_file());
    let unnamed =
        |test: &NamedTest| test.name.is_empty() || test.modules.iter().any(String::is_empty);
    let no_name = matches!(wanted, Wanted::One(test, ..) if unnamed(test));
    // dune runs a test's whole file, whatever its name.
    if no_name && !ocaml::is_ocaml(file) {
        return Err(if has_tests(file) {
            Not::Unnamed
        } else {
            Not::Language
        });
    }
    if let Some(row) = own::row(run, (root, file, mode), which, trusted).filter(|_| !no_name) {
        let mut row = row?;
        row.one = one_of(wanted, row.tests.as_ref());
        return Ok(vec![row]);
    }
    let is_of = |end: &str| file.extension().is_some_and(|of| of == end);
    let (line, number) = match wanted {
        Wanted::One(_, line, number) => (*line, *number),
        Wanted::File(_) | Wanted::All => (0, None),
    };
    let of_python = || python::command(root, &real, file, which, trusted);
    let of_node = || node::command(root, &real, file, which);
    let of_ruby = || ruby::command(root, &real, file, which, line);
    let of_dart = || dart::command(root, &real, file, which, (flutter, trusted));
    let of_swift = || swift::command(root, &real, file, which);
    let of_java = || java(root, &real, file, which);
    let of_cmake = || cmake::rows(root, &real, file, which, picked);
    let is_java = || {
        gradle::project(root, &real, file).is_some() || maven::project(root, &real, file).is_some()
    };
    let is_cmake = || cmake::is_project(root, &real, file);
    let of_haskell = || haskell::command(root, &real, file, which);
    let of_ocaml = || ocaml::command(root, &real, file, (which, number));
    let (command, tests) = match test_command(root, file, which, &there) {
        _ if is_of("py") => of_python()?,
        _ if is_of("rb") => of_ruby()?,
        _ if node::is_script(file) => of_node()?,
        _ if dart::is_dart(file) => of_dart()?,
        _ if swift::is_swift(file) => of_swift()?,
        _ if jvm::is_jvm(file) => of_java()?,
        _ if cmake::is_c(mode) && is_cmake() => return of_cmake(),
        _ if is_of("hs") || is_of("lhs") => of_haskell()?,
        _ if ocaml::is_ocaml(file) => of_ocaml()?,
        // A file of no language's asks for all of the project's.
        Err(Not::Package) if python::is_project(root, &real, file) => of_python()?,
        Err(Not::Package) if ruby::project(root, &real, file).is_some() => of_ruby()?,
        Err(Not::Package) if node::project(root, file).is_some() => of_node()?,
        Err(Not::Package) if dart::project(root, file).is_some() => of_dart()?,
        Err(Not::Package) if swift::project(root, &real, file).is_some() => of_swift()?,
        Err(Not::Package) if is_java() => of_java()?,
        Err(Not::Package) if is_cmake() => return of_cmake(),
        Err(Not::Package) if haskell::project(root, &real, file).is_some() => of_haskell()?,
        Err(Not::Package) if ocaml::is_project(root, &real, file) => of_ocaml()?,
        Err(Not::Package) if swift::is_xcode(root, file) => return Err(swift::xcode()),
        command => {
            let command = command?;
            let tests = tool_of(&command, &real)?;
            (command, tests)
        }
    };
    let one = one_of(wanted, Some(&tests));
    let mut row = Row::of_tests(root, command, tests).ok_or(Not::Unclear)?;
    row.one = one;
    Ok(vec![row])
}

/// The command of the tool that builds the nearest project of Java's or Kotlin's around `file`: Gradle, where
/// both do.
fn java(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
) -> Result<(TestCommand, TestTool), Not> {
    let of_gradle = gradle::project(root, real, file);
    let of_maven = maven::project(root, real, file);
    // The longer path is the nearer one, and `None` comes before any.
    if of_maven > of_gradle {
        maven::command(root, real, file, which)
    } else {
        gradle::command(root, real, file, which)
    }
}

/// The one test that `wanted` is, as `tool` says it.
fn one_of(wanted: &Wanted, tool: Option<&TestTool>) -> Option<String> {
    match wanted {
        Wanted::One(test, ..) => {
            let alone = tool.filter(|tool| **tool != TestTool::Dune);
            alone.map(|tool| named(test, tool))
        }
        Wanted::File(_) | Wanted::All => None,
    }
}

/// `test`, with what is around it, as `tool` or a person would say it.
fn named(test: &NamedTest, tool: &TestTool) -> String {
    let between = match tool {
        TestTool::Pytest => "::",
        TestTool::Minitest if !test.call => "#",
        TestTool::Swift { .. } | TestTool::Xcodebuild => "/",
        TestTool::Gradle | TestTool::Maven => ".",
        _ => " ",
    };
    let names: Vec<&str> = (test.modules.iter().chain([&test.name]))
        .map(String::as_str)
        .collect();
    names.join(between)
}

/// What reads the output of `command`.
fn tool_of(command: &TestCommand, real: &Path) -> Result<TestTool, Not> {
    if command.program != Program::Named("go") {
        return Ok(TestTool::Cargo);
    }
    let bytes = bytes_of(&command.directory.join("go.mod"), real).ok_or(Not::Package)?;
    let text = String::from_utf8_lossy(&bytes);
    let module = (text.lines())
        .find_map(|line| {
            line.trim()
                .strip_prefix("module")?
                .split_whitespace()
                .next()
        })
        .ok_or(Not::Package)?;
    Ok(TestTool::Go {
        at: command.directory.display().to_string(),
        module: module.trim_matches(['"', '`']).to_owned(),
    })
}

/// What the echo area says of tests for which there is no command.
fn why(not: Not) -> String {
    let why = match not {
        Not::Language => {
            "oso runs the tests of Rust, Go, Python, Ruby, JavaScript, Dart, Swift, Haskell, OCaml, Java and Kotlin files, and CMake's by C-c c a"
        }
        Not::Package => {
            "No Cargo.toml, go.mod, package.json, pubspec.yaml, Package.swift, build.gradle, pom.xml, CMakeLists.txt, stack.yaml, .cabal file, dune-project, or file of a Python or Ruby project is above this file"
        }
        Not::Tests => "This file has no tests",
        Not::Unclear => {
            "This file's path does not tell which program its tests are in; C-c c c runs a command"
        }
        Not::Unnamed => "This test's name is made as it runs; C-c c f runs the file",
        Not::Function => {
            "unittest runs only tests in a class, and this one is in none; pytest is not in a .venv here"
        }
        Not::Said(why) => return format!("No test ran: {why}"),
    };
    why.to_owned()
}

/// The list of the first prompt: each command, and what is said of it, such as that it may download. The person
/// agrees to both, so those of the selected row show whole.
fn listed(rows: &[Row]) -> Arc<[Candidate]> {
    (rows.iter())
        .map(|row| Candidate::new(row.text.as_str(), "", &*row.file).whole_when_selected())
        .collect()
}

#[cfg(all(test, unix))]
mod tests;
