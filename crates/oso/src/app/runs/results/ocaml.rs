//! What `dune test` wrote, of alcotest, OUnit2, inline tests and programs of the project's own (ADR 0361, step 10b).
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - **dune says nothing of what passes.** What is counted is what a library itself tells. Inline tests, a plain
//!   program and a compared output tell nothing where they pass, so a run may end well with no count ([`Results::quiet`]).
//! - **Above what a failed program wrote** dune names its rule, a place in a `dune` file, whose code has the program's name.
//!   A program that no library's failure explains is one failure by that name. Above a failed inline test and a
//!   changed output it names none, so what a program wrote ends there.
//! - alcotest tells each test on a line of its own, then shows each that failed in a box. One that never told its last
//!   line ended early, also where the program ended with 0. OUnit2 tells its counts, and inline tests theirs only where
//!   one failed. A changed output is a difference, one failure for a file.
//! - A place in `_build` is none, as OUnit2's log.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use regex::Regex;

use super::{Failure, Place, Results, add_line, cut};
use crate::app::runs::read::ocaml::{Changed, asserted};

/// `  [FAIL]        add          1   no place.`, also in its box, and with a `>` before the first that failed.
const TOLD: &str = r"^[>\s\u{2502}]*\[(OK|FAIL|SKIP)\] +(.*?) +([0-9]+)   (.*?)[\s\u{2502}]*$";

const PLACE: &str = concat!(
    r#"^\s*File "([^"<]+)", lines? ([0-9]{1,7})(?:-[0-9]{1,7})?,"#,
    r" characters? ([0-9]{1,7})(?:-([0-9]{1,7}))?:(.*)$",
);

/// The most lines of code shown below a compiler's place.
const MOST_WAITED: usize = 40;

#[derive(Debug)]
pub(in crate::app) struct Reader {
    told: Option<Regex>,
    place: Option<Regex>,
    program: Option<Program>,
    suite: Option<Suite>,
    /// A place with nothing after it, whose next line tells what it is.
    open: Option<(Place, String)>,
    /// How many more lines may tell whether a compiler's place is an error's or a warning's.
    waits: usize,
    block: Option<(Form, Failure)>,
    /// Whether the line before parts OUnit2's failures.
    parted: bool,
    /// How many tests OUnit2 ran.
    ran: Option<usize>,
    /// The one test that was asked for, if one was, whether alcotest began, and what it ran.
    one: Option<String>,
    began: bool,
    ran_alone: Option<String>,
    results: Results,
}

/// Whose failure is read.
#[derive(Debug)]
enum Form {
    Alcotest,
    OUnit,
    Inline,
    Changed(Changed),
}

/// A program that failed, whose rule dune named.
#[derive(Debug, Default)]
struct Program {
    /// Where its name is in the code that is shown next.
    columns: (usize, usize),
    name: Option<String>,
    failure: Failure,
    /// Whether a library told why.
    explained: bool,
}

/// One run of alcotest's.
#[derive(Debug, Default)]
struct Suite {
    name: String,
    /// The tests that failed and were shown in no box yet, each with its line.
    failed: Vec<(String, String)>,
    boxes: bool,
}

/// What a line that names a place says.
struct Said<'a> {
    place: Place,
    columns: (usize, usize),
    rest: &'a str,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            told: Regex::new(TOLD).ok(),
            place: Regex::new(PLACE).ok(),
            program: None,
            suite: None,
            open: None,
            waits: 0,
            block: None,
            parted: false,
            ran: None,
            one: None,
            began: false,
            ran_alone: None,
            results: Results {
                quiet: true,
                ..Results::default()
            },
        }
    }
}

impl Reader {
    /// Reads a run of the test `name` alone, with its group's name before it.
    pub(super) fn of_one(name: &str) -> Self {
        Self {
            one: Some(name.to_owned()),
            ..Self::default()
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.end_suite(false);
        self.end_program();
        if let Some(one) = self.one.take().filter(|_| self.began) {
            let told = self.ran_alone.take();
            if !told.as_deref().is_some_and(|told| is_same(told, &one)) {
                return not_that_one(one, told);
            }
        }
        self.results
    }

    pub(super) fn line(&mut self, line: &str) {
        let parted = std::mem::take(&mut self.parted);
        if self.is_of_block(line) {
            return;
        }
        if let Some((place, said)) = self.open.take() {
            if Changed::begins(line) {
                self.end_program();
                self.count([1, 0, 0]);
                let failure = Failure {
                    name: cut(&place.0).to_owned(),
                    line: said,
                    place: Some(place),
                    ..Failure::default()
                };
                self.block = Some((Form::Changed(Changed::default()), failure));
                return;
            }
            // Code or a word below it: a compiler's, and so no test's.
            self.waits = MOST_WAITED;
        }
        if self.waits > 0 {
            self.is_told_how_bad(line);
            return;
        }
        if self.is_of_rule(line) {
            return;
        }
        if let Some(name) = line.strip_prefix("Testing `") {
            self.end_suite(false);
            if self.program.as_ref().is_some_and(|of| of.explained) {
                self.end_program();
            }
            let name = name.trim_end_matches(['.', '\'']);
            self.began = true;
            self.suite = Some(Suite {
                name: cut(name).to_owned(),
                ..Suite::default()
            });
        } else if self.is_alcotest_s(line) {
        } else if parted && line.starts_with("Error: ") {
            let name = line["Error: ".len()..].trim_end_matches('.');
            let failure = Failure {
                name: ounit_name(name),
                line: cut(line).to_owned(),
                ..Failure::default()
            };
            self.block = Some((Form::OUnit, failure));
        } else if is_rule_of(line, '=') {
            self.parted = true;
        } else if !self.is_ounit_s_count(line) && !self.is_inline_s_count(line) {
            self.other(line);
        }
    }

    /// Reads `line` below a compiler's place: an error means that something was not built, and a warning nothing.
    fn is_told_how_bad(&mut self, line: &str) {
        self.waits -= 1;
        if line.starts_with("Error") {
            self.results.unbuilt = 1;
        }
        if line.is_empty()
            || ["Error", "Warning", "Alert"]
                .iter()
                .any(|word| line.starts_with(word))
        {
            self.waits = 0;
        }
    }

    /// Reads `line` as one that names a place, or as one of a program's own.
    fn other(&mut self, line: &str) {
        let place = self.place.clone();
        let said = place.as_ref().and_then(|form| said(form, line));
        let Some(said) = said else {
            // An error of a whole file has a line and no characters.
            if line.starts_with("File \"") && line.ends_with(':') && self.program.is_none() {
                self.waits = MOST_WAITED;
            }
            if let Some(program) = &mut self.program {
                program.wrote(line);
            }
            return;
        };
        let file = said.place.0.rsplit(['/', '\\']).next();
        if said.rest.is_empty() && file == Some("dune") {
            self.end_program();
            self.program = Some(Program {
                columns: said.columns,
                failure: Failure {
                    line: cut(line).to_owned(),
                    ..Failure::default()
                },
                ..Program::default()
            });
        } else if said.rest.is_empty() {
            self.open = Some((said.place, cut(line).to_owned()));
        } else if let Some(name) = inline_name(said.rest) {
            self.end_program();
            let mut failure = Failure {
                name: cut(name).to_owned(),
                line: cut(line).to_owned(),
                place: Some(said.place),
                ..Failure::default()
            };
            add_line(&mut failure.message, said.rest);
            self.block = Some((Form::Inline, failure));
        } else if let Some(program) = &mut self.program {
            program.failure.place.get_or_insert(said.place);
            program.wrote(line);
        }
    }

    /// The failed program at hand is explained by what a library told.
    fn explain(&mut self) {
        if let Some(program) = &mut self.program {
            program.explained = true;
        }
    }

    /// Reads `line` as the code below a rule's place, if that comes next: the program's name is in it.
    fn is_of_rule(&mut self, line: &str) -> bool {
        let Some(program) = self.program.as_mut().filter(|of| of.name.is_none()) else {
            return false;
        };
        if line.starts_with("Error") {
            // The `dune` file's own error: no program ran.
            self.program = None;
            self.results.unbuilt = 1;
            return true;
        }
        let code = line.split_once(" | ").map_or("", |(_, code)| code);
        let (from, to) = program.columns;
        let name = code.get(from..to).unwrap_or_default();
        program.name = Some(name.to_owned());
        !code.is_empty()
    }

    fn end_program(&mut self) {
        let Some(mut program) = self.program.take().filter(|of| !of.explained) else {
            return;
        };
        self.count([1, 0, 0]);
        let name = program.name.unwrap_or_default();
        program.failure.name = if name.is_empty() {
            "a rule of dune's".to_owned()
        } else {
            cut(&name).to_owned()
        };
        self.results.fail(program.failure);
    }

    /// Reads `line` as one of alcotest's, in a run of it.
    fn is_alcotest_s(&mut self, line: &str) -> bool {
        let Some(suite) = &mut self.suite else {
            return false;
        };
        if line.starts_with('\u{250c}') || line.starts_with('\u{2514}') {
            suite.boxes = true;
            return true;
        }
        if line.starts_with("Test Successful in ")
            || line.contains(" failure! in ")
            || line.contains(" failures! in ")
        {
            self.end_suite(true);
            return true;
        }
        let Some(found) = self.told.as_ref().and_then(|told| told.captures(line)) else {
            return false;
        };
        let name = format!("{} {}", &found[2], found[4].trim_end_matches('.'));
        if suite.boxes {
            let failure = Failure {
                name: cut(&name).to_owned(),
                line: cut(line.trim_matches(['\u{2502}', ' '])).to_owned(),
                ..Failure::default()
            };
            suite.failed.retain(|(of, _)| *of != name);
            self.block = Some((Form::Alcotest, failure));
            return true;
        }
        if self.one.is_some() {
            // alcotest tells of each other test that it was skipped.
            if &found[1] == "SKIP" {
                return true;
            }
            self.ran_alone = Some(name.clone());
        }
        match &found[1] {
            "OK" => self.count([0, 0, 1]),
            "SKIP" => self.count([0, 1, 0]),
            _ => {
                suite.failed.push((name, line.trim().to_owned()));
                self.count([1, 0, 0]);
                self.explain();
            }
        }
        true
    }

    /// alcotest's run at hand is over: `whole` if it told its last line.
    fn end_suite(&mut self, whole: bool) {
        let Some(suite) = self.suite.take() else {
            return;
        };
        for (name, line) in suite.failed {
            self.results.fail(Failure {
                name: cut(&name).to_owned(),
                line: cut(&line).to_owned(),
                ..Failure::default()
            });
        }
        if !whole {
            self.explain();
            self.results.early += 1;
            self.results.fail(Failure {
                line: format!("Testing `{}", suite.name),
                name: suite.name,
                early: true,
                ..Failure::default()
            });
        }
    }

    /// Reads `line` as OUnit2's last ones: `Ran: 4 tests in: 0.23 seconds.`, then `OK`, or its counts.
    fn is_ounit_s_count(&mut self, line: &str) -> bool {
        if let Some(rest) = line.strip_prefix("Ran: ") {
            self.ran = rest.split(' ').next().and_then(|of| of.parse().ok());
            return true;
        }
        let Some(ran) = self.ran else {
            return false;
        };
        let count = |what: &str| -> usize {
            let after = line.split_once(what).map(|(_, rest)| rest.trim_start());
            let end = |rest: &str| {
                rest.find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len())
            };
            after
                .and_then(|rest| rest[..end(rest)].parse().ok())
                .unwrap_or(0)
        };
        let failed = if line == "OK" || line.starts_with("OK: Cases: ") {
            0
        } else if line.starts_with("FAILED: Cases: ") {
            let errors = count("Errors:").saturating_add(count("Failures:"));
            errors.saturating_add(count("Timeouts:"))
        } else {
            return false;
        };
        let ignored = count("Skip:").saturating_add(count("Todo:"));
        self.ran = None;
        let passed = ran.saturating_sub(failed.saturating_add(ignored));
        self.count([failed, ignored, passed]);
        if failed > 0 {
            self.explain();
        }
        true
    }

    /// Reads `line` as the one that ends a library's inline tests where some failed: `FAILED 4 / 5 tests`.
    fn is_inline_s_count(&mut self, line: &str) -> bool {
        let counts = || -> Option<[usize; 2]> {
            let (failed, rest) = line.strip_prefix("FAILED ")?.split_once(" / ")?;
            let (all, _) = rest.split_once(" test")?;
            Some([failed.parse().ok()?, all.parse().ok()?])
        };
        let Some([failed, all]) = counts() else {
            return false;
        };
        self.count([failed, 0, all.saturating_sub(failed)]);
        true
    }

    fn count(&mut self, [failed, ignored, passed]: [usize; 3]) {
        let results = &mut self.results;
        results.failed = results.failed.saturating_add(failed);
        results.ignored = results.ignored.saturating_add(ignored);
        results.passed = results.passed.saturating_add(passed);
    }

    fn end_block(&mut self) {
        if let Some((form, mut failure)) = self.block.take() {
            let written = failure.message.trim_end().len();
            failure.message.truncate(written);
            if written > 0 {
                failure.message.push('\n');
            }
            if matches!(form, Form::Changed(_)) {
                let more = "`dune promote` takes the new output over";
                add_line(&mut failure.message, more);
            }
            self.results.fail(failure);
        }
    }

    /// Reads `line` as one of the failure at hand, if it is.
    fn is_of_block(&mut self, line: &str) -> bool {
        let Some((form, failure)) = &mut self.block else {
            return false;
        };
        let place = || {
            let said = self.place.as_ref().and_then(|form| said(form, line))?;
            let built = said.place.0.split(['/', '\\']).any(|part| part == "_build");
            Some((said.place, built))
        };
        match form {
            Form::Alcotest => {
                if line.starts_with(" \u{2500}") {
                    self.end_block();
                    return true;
                }
                if line.starts_with('\u{2514}') {
                    return true;
                }
                if let Some((place, _)) = place().filter(|_| failure.place.is_none()) {
                    failure.place = Some(place);
                    return true;
                }
                let own = ["Raised ", "Called ", "Re-raised "];
                let of_alcotest = own.iter().any(|of| line.trim_start().starts_with(of))
                    && line.contains("lcotest");
                if of_alcotest || line.starts_with("Logs saved to ") {
                    return true;
                }
            }
            Form::OUnit => {
                if is_rule_of(line, '-') {
                    self.end_block();
                    return true;
                }
                // The place in its log, or in the code, each with the test's name again below it.
                if let Some((place, built)) = place() {
                    if !built {
                        failure.place.get_or_insert(place);
                    }
                    return true;
                }
                if line.starts_with("Error: ") || line.contains(" in file \"src/lib/ounit2/") {
                    return true;
                }
            }
            Form::Inline => {
                let ends = line.trim().is_empty() || !line.starts_with(' ');
                if ends {
                    self.end_block();
                    return line.trim().is_empty();
                }
                if let Some((_, group)) = (line.trim_start().strip_prefix("in TEST_MODULE at "))
                    .and_then(|rest| rest.rsplit_once(": "))
                {
                    failure.name = cut(&format!("{group} {}", failure.name)).to_owned();
                    return true;
                }
            }
            Form::Changed(changed) => {
                if let Some((row, place)) = changed.line(line).zip(failure.place.as_mut()) {
                    (place.1, place.2) = (row, None);
                }
                // The names of the two texts say nothing of the project's.
                if failure.message.is_empty()
                    && ["index ", "--- ", "+++ "]
                        .iter()
                        .any(|of| line.starts_with(of))
                {
                    return true;
                }
                let of_it = [' ', '+', '-', '@', '\\'];
                if !(line.starts_with(of_it) || line.starts_with("index ")) {
                    self.end_block();
                    return line.is_empty();
                }
            }
        }
        if !(line.trim().is_empty() && failure.message.is_empty()) {
            add_line(&mut failure.message, line);
        }
        true
    }
}

/// Whether alcotest's `told` is the test `asked`: it cuts a long name, and ends each with a dot.
fn is_same(told: &str, asked: &str) -> bool {
    let asked = asked.trim_end_matches('.');
    // One of its lines has 120 columns: a shorter name is whole.
    told == asked || (told.len() >= 60 && asked.starts_with(told))
}

/// What is told where alcotest ran `told`, or nothing, and not the test `asked`: it is no result of that one's.
fn not_that_one(asked: String, told: Option<String>) -> Results {
    let ran = told.as_deref().unwrap_or("none");
    let message = format!(
        "alcotest ran {ran} in its place: the program's list of tests is not as this file reads\nC-c c f runs the whole file\n"
    );
    Results {
        failed: 1,
        no_good: true,
        instead: Some(told.unwrap_or_else(|| "none".to_owned())),
        failures: vec![Failure {
            name: cut(&asked).to_owned(),
            message,
            line: "Testing `".to_owned(),
            ..Failure::default()
        }],
        ..Results::default()
    }
}

impl Program {
    /// Keeps `line`, which the program wrote, and the place of an `assert` that failed.
    fn wrote(&mut self, line: &str) {
        let marks = line.trim_start().bytes().all(|b| b == b'^');
        if marks && self.failure.message.is_empty() {
            return;
        }
        if self.failure.place.is_none() {
            let place = asserted(line);
            self.failure.place =
                place.map(|(path, [row, column], _)| (path.to_owned(), row, Some(column)));
        }
        add_line(&mut self.failure.message, line);
    }
}

fn said<'a>(form: &Regex, line: &'a str) -> Option<Said<'a>> {
    let found = form.captures(line)?;
    let number = |at: usize| {
        found
            .get(at)
            .and_then(|of| of.as_str().parse::<usize>().ok())
    };
    let (row, column) = (number(2).filter(|row| *row > 0)?, number(3)?);
    Some(Said {
        place: (found[1].to_owned(), row, Some(column.saturating_add(1))),
        columns: (column, number(4).unwrap_or(column)),
        rest: found.get(5)?.as_str().trim(),
    })
}

/// The name of an inline test that failed, as `adds is false.` or `adds threw (Failure "no").` says it.
fn inline_name(rest: &str) -> Option<&str> {
    let named = rest.strip_suffix(" is false.");
    named.or_else(|| rest.split_once(" threw ").map(|(name, _)| name))
}

/// OUnit2's `all:0:group:1:fails` without the numbers.
fn ounit_name(path: &str) -> String {
    let number = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let names: Vec<&str> = path.split(':').filter(|part| !number(part)).collect();
    cut(&names.join(" ")).to_owned()
}

/// Whether `line` is a line of `sign`, as OUnit2 draws one across.
fn is_rule_of(line: &str, sign: char) -> bool {
    line.len() >= 20 && line.chars().all(|c| c == sign)
}
