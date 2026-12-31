//! What `pytest` wrote (ADR 0361, step 5), in the form it has by itself.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The last line gives the counts: `== 5 failed, 2 passed, 1 error in 0.02s ==`, with `-q` in the
//!   project's settings without the `=`.
//! - A failure is a block that begins with `____ NAME ____`. Its words are the lines that begin with
//!   `E`, and its place the first that is told of a file of the project: the test's own, as the calls
//!   go from the test on.
//! - A run that collected tests and has no last line ended early, also with 0, as after `os._exit(0)`.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use super::{Failure, Results, add_line, cut, is_from_the_top, place_at};

/// What the lines are part of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Other,
    /// `FAILURES` or `ERRORS`.
    Blocks,
    /// What a test wrote, below its block.
    Captured,
}

#[derive(Debug, Default)]
pub(in crate::app) struct Reader {
    part: Part,
    /// The failure whose block it is, and how far its first word stands in.
    now: Option<(Failure, Option<usize>)>,
    /// The line that says how many tests there are.
    collected: Option<String>,
    ended: bool,
    results: Results,
}

impl Reader {
    pub(super) fn line(&mut self, line: &str) {
        if let Some(title) = between(line, '=') {
            self.end_block();
            self.part = match title {
                "FAILURES" | "ERRORS" => Part::Blocks,
                _ => Part::Other,
            };
            self.count(title);
        } else if self.part == Part::Other {
            if line.starts_with("collected ") {
                self.collected = Some(cut(line).to_owned());
            }
            self.count(line);
        } else if let Some(name) = between(line, '_') {
            self.end_block();
            self.part = Part::Blocks;
            let name = name.strip_prefix("ERROR collecting ").unwrap_or(name);
            let failure = Failure {
                name: cut(name).to_owned(),
                line: cut(name).to_owned(),
                ..Failure::default()
            };
            self.now = Some((failure, None));
        } else if between(line, '-').is_some_and(|title| title.starts_with("Captured ")) {
            self.part = Part::Captured;
        } else if self.part == Part::Blocks {
            self.block(line);
        }
    }

    fn block(&mut self, line: &str) {
        let Some((failure, indent)) = &mut self.now else {
            return;
        };
        if let Some(words) = line
            .strip_prefix('E')
            .filter(|of| of.is_empty() || of.starts_with(' '))
        {
            let depth = words.len() - words.trim_start_matches(' ').len();
            let indent = *indent.get_or_insert(depth);
            add_line(&mut failure.message, &words[indent.min(depth)..]);
        } else if let Some(place) = place_at(line).filter(|_| !line.starts_with(' ')) {
            // One of an installed package or of Python's own is told by its whole path.
            let told = failure.place.as_ref();
            if told.is_none_or(|(path, ..)| is_from_the_top(path) && !is_from_the_top(&place.0)) {
                failure.place = Some(place);
            }
        }
    }

    /// Reads the counts, if `text` is `5 failed, 2 passed, 1 error in 0.02s`.
    fn count(&mut self, text: &str) {
        let Some((counts, time)) = text.rsplit_once(" in ") else {
            return;
        };
        if self.ended || !time.starts_with(|c: char| c.is_ascii_digit()) {
            return;
        }
        let mut read = Results::default();
        if counts != "no tests ran" {
            for part in counts.split(", ") {
                let Some((Ok(count), what)) = part
                    .split_once(' ')
                    .map(|(count, what)| (count.parse::<usize>(), what))
                else {
                    return;
                };
                let sum = match what {
                    "failed" | "error" | "errors" => &mut read.failed,
                    "passed" | "xfailed" | "xpassed" => &mut read.passed,
                    "skipped" => &mut read.ignored,
                    "deselected" | "warning" | "warnings" | "rerun" => continue,
                    _ => return,
                };
                *sum = sum.saturating_add(count);
            }
        }
        self.ended = true;
        (
            self.results.failed,
            self.results.passed,
            self.results.ignored,
        ) = (read.failed, read.passed, read.ignored);
    }

    fn end_block(&mut self) {
        if let Some((mut failure, _)) = self.now.take() {
            failure.message.truncate(failure.message.trim_end().len());
            self.results.fail(failure);
        }
    }

    pub(super) fn finish(mut self) -> Results {
        self.end_block();
        if let Some(line) = self.collected.filter(|_| !self.ended) {
            self.results.early = 1;
            self.results.fail(Failure {
                name: "the test program".to_owned(),
                message: format!("it {line}, and told no result"),
                line,
                early: true,
                ..Failure::default()
            });
        }
        self.results
    }
}

/// The title that a line of `mark` holds, `==== FAILURES ====`.
fn between(line: &str, mark: char) -> Option<&str> {
    let title = line.trim_matches(mark);
    let ends = line.starts_with(mark) && line.ends_with(mark);
    title
        .strip_prefix(' ')?
        .strip_suffix(' ')
        .filter(|title| ends && !title.is_empty())
}
