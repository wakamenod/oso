//! What `cargo test` wrote (ADR 0361, step 4): the text of cargo and of Rust's test harness, whose
//! JSON the stable toolchain refuses.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The counts are the sums of the `test result:` lines, one for each test program.
//! - A failure is a block that begins with `---- NAME stdout ----`. Its words are what follows the
//!   panic's own line, or all of the block where the test did not panic, as one that gave an `Err`.
//! - A program that said `running 2 tests` and has no `test result:` before the next one, or the end,
//!   ended early, also where cargo takes it as passed, as after `exit(0)` in a test. A harness of the
//!   project's own is not judged, unless it writes such a line. A test may write any of these lines
//!   itself, so all of it is a hint and no proof.
//! - How such a program ended is what cargo says of it below, before the next one.
//! - Within the blocks nothing else is read, until the list of names that ends them.

use super::{Failure, Results, add_line, cut, place_at};

/// What the lines are part of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    /// cargo's own lines, and each test as it ends.
    #[default]
    Running,
    /// What the tests that failed wrote.
    Blocks,
    /// Their names again.
    Names,
}

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    part: Part,
    /// The program whose tests run, as cargo names it.
    program: String,
    /// Whether that program is a crate's documentation.
    documented: bool,
    /// Whether it said how many tests it runs, and not yet how they did.
    awaited: bool,
    /// How many tests it was to run, and how many told how they did.
    asked: usize,
    told: usize,
    /// The line that named it, and how it ended, if cargo said so before its tests told.
    named: String,
    reason: String,
    /// The failure whose block it is, and whether the test's own panic was told in it.
    now: Option<(Failure, bool)>,
    /// How many tests ended with a line of their own, and the last of them.
    ended: usize,
    last: String,
    results: Results,
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        let block = (line.strip_prefix("---- ")).and_then(|of| of.strip_suffix(" stdout ----"));
        match (self.part, block) {
            (Part::Blocks | Part::Names, Some(name)) => {
                self.end_block();
                self.part = Part::Blocks;
                let failure = Failure {
                    of: self.program.clone(),
                    name: cut(name).to_owned(),
                    line: format!("---- {} ", cut(name)),
                    ..Failure::default()
                };
                self.now = Some((failure, false));
            }
            (Part::Blocks, None) if line == "failures:" => {
                self.end_block();
                self.part = Part::Names;
            }
            (Part::Blocks, None) => self.block(line),
            _ => self.outside(line),
        }
    }

    /// Reads a line of no block.
    fn outside(&mut self, line: &str) {
        if line == "failures:" {
            self.part = Part::Blocks;
        } else if let Some(result) = line.strip_prefix("test result: ") {
            self.part = Part::Running;
            self.awaited = false;
            self.count(result);
        } else if let Some(count) = started(line) {
            self.awaited = true;
            (self.asked, self.told) = (count, 0);
        } else if let Some(end) = line.strip_prefix(NOT_WELL) {
            // `PROGRAM` (signal: 6, SIGABRT: process abort signal)
            let reason = end
                .rsplit_once("` (")
                .and_then(|(_, of)| of.strip_suffix(')'));
            if self.awaited {
                cut(reason.unwrap_or_default()).clone_into(&mut self.reason);
            }
        } else if let Some(test) = line.strip_prefix("test ") {
            self.told = (self.told).saturating_add(usize::from(test.contains(" ... ")));
            if let Some((name, "ok" | "FAILED")) = test.rsplit_once(" ... ") {
                self.ended = self.ended.saturating_add(1);
                // Said of a test, not in its name.
                cut(name.trim_end_matches(" - should panic")).clone_into(&mut self.last);
            }
        } else if let Some(program) = line.strip_prefix("     Running ") {
            self.end_program();
            self.documented = false;
            cut(line.trim_start()).clone_into(&mut self.named);
            self.program = program_of(program);
        } else if let Some(tested) = line.strip_prefix("   Doc-tests ") {
            self.end_program();
            self.documented = true;
            cut(line.trim_start()).clone_into(&mut self.named);
            cut(tested).clone_into(&mut self.program);
        }
    }

    /// Adds the counts of one program: `ok. 2 passed; 3 failed; 1 ignored; …`.
    fn count(&mut self, result: &str) {
        let words = result.split([' ', ';']).filter(|word| !word.is_empty());
        let mut before = "";
        for word in words.take(12) {
            let sum = match word {
                "passed" => &mut self.results.passed,
                "failed" => &mut self.results.failed,
                "ignored" => &mut self.results.ignored,
                _ => {
                    before = word;
                    continue;
                }
            };
            *sum = sum.saturating_add(before.parse().unwrap_or(0));
        }
    }

    /// Reads a line of what a test that failed wrote.
    fn block(&mut self, line: &str) {
        let Some((failure, told)) = &mut self.now else {
            return;
        };
        // `thread 'NAME' (ID) panicked at PATH:LINE:COLUMN:`
        let panicked =
            (line.strip_prefix("thread '")).and_then(|thread| thread.split_once(" panicked at "));
        if let Some((thread, place)) = panicked {
            let after = thread.strip_prefix(&*failure.name);
            if after.is_some_and(|rest| rest.starts_with('\'')) && !*told {
                *told = true;
                failure.place = place_at(place);
                failure.message.clear();
                return;
            }
            // Another thread's, whose panic may be all that is told.
            failure.place = failure.place.take().or_else(|| place_at(place));
        } else if let Some(place) = line.strip_prefix("note: test did not panic as expected at ") {
            failure.place = place_at(place);
            add_line(&mut failure.message, "test did not panic as expected");
            return;
        } else if line.starts_with("note: run with `RUST_BACKTRACE=1`") {
            return;
        }
        if !(line.is_empty() && failure.message.is_empty()) {
            add_line(&mut failure.message, line);
        }
    }

    fn end_block(&mut self) {
        if let Some((mut failure, _)) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    /// The program's output is over: it ended early if its tests are awaited still.
    fn end_program(&mut self) {
        if !std::mem::take(&mut self.awaited) {
            return;
        }
        self.results.early = self.results.early.saturating_add(1);
        let name = match (self.documented, self.program.as_str()) {
            (_, "") => "a test program".to_owned(),
            (true, of) => format!("the doc tests of {of}"),
            (false, program) => program.to_owned(),
        };
        let mut message = String::new();
        if !self.reason.is_empty() {
            add_line(&mut message, &std::mem::take(&mut self.reason));
        }
        let (asked, told) = (self.asked, self.told);
        let tests = if asked == 1 {
            "1 test was"
        } else {
            &format!("{asked} tests were")
        };
        message += &format!("{tests} to run, {told} told a result");
        self.results.fail(Failure {
            name,
            message,
            line: self.named.clone(),
            early: true,
            ..Failure::default()
        });
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        self.end_program();
        if self.ended == 1 {
            self.results.only = Some(self.last);
        }
        self.results
    }
}

/// What a line of cargo's holds before the program that ended otherwise than with 0, and how it did.
const NOT_WELL: &str = "  process didn't exit successfully: `";

/// The program that `named` tells, `unittests src/lib.rs (target/debug/deps/shop-1a2b)`, as it is
/// said: `src/lib.rs (shop)`, as each crate of a workspace has a file of that name.
fn program_of(named: &str) -> String {
    let (file, binary) = named.rsplit_once(" (").unwrap_or((named, ""));
    let Some(file) = file.strip_prefix("unittests ") else {
        return cut(file).to_owned();
    };
    let binary = binary.trim_end_matches(')');
    let binary = binary.rsplit(['/', '\\']).next().unwrap_or(binary);
    match binary.rsplit_once('-') {
        Some((of, _)) if !of.is_empty() => format!("{} ({})", cut(file), cut(of)),
        _ => cut(file).to_owned(),
    }
}

/// How many tests the harness says it runs, if `line` is its `running 2 tests`.
fn started(line: &str) -> Option<usize> {
    let count = (line.strip_prefix("running ")).and_then(|of| {
        of.strip_suffix(" tests")
            .or_else(|| of.strip_suffix(" test"))
    });
    count?.parse().ok()
}
