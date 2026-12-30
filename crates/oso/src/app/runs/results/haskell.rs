//! What hspec, tasty and HUnit wrote (ADR 0361, step 7c), run by Cabal or by Stack.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - Which library a suite uses is seen by its lines: each tells its counts in a form of its own. Several
//!   suites add up. A suite that tells no counts is one test, as Cabal and Stack take it.
//! - **A path is from the package's directory,** which no line says. The package's name is told, by Cabal
//!   as it builds a suite and by Stack before each line, and `packages` has its directory.
//! - Stack runs packages at once and mixes their lines, each with `NAME> ` before it; with one suite, the
//!   suite's own have none.
//! - A suite that began to tell tests and never told its counts is one that ended early, also with 0.
//! - A test may write any of these lines itself, so all of it is a hint and no proof.

use std::path::Path;
use std::sync::Arc;

use super::{Failure, Results, add_line, count_of, cut, numbered, place_at};

/// The most packages whose lines are told apart; those past it are read as one.
const MAX_PACKAGES: usize = 64;

/// The most groups around a test of tasty's.
const MAX_GROUPS: usize = 32;

#[derive(Debug)]
pub(in crate::app) struct Reader {
    stack: bool,
    /// The project's packages by name, with their directories.
    packages: Vec<(String, Arc<str>)>,
    /// The packages whose lines came, and the one of the last.
    output: Vec<(String, Output)>,
    now: usize,
    results: Results,
}

/// What form the block of a failure has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Hspec,
    /// Its line is indented by so much.
    Tasty(usize),
    HUnit,
}

/// The output of one package.
#[derive(Debug, Default)]
struct Output {
    /// The directory its paths are from.
    at: Option<Arc<str>>,
    /// The suite that runs.
    suite: String,
    /// Whether it told a test, its counts, some that failed among them, and a failure itself.
    began: bool,
    counted: bool,
    counted_failed: bool,
    failed: bool,
    /// Whether hspec's failures come, and the place it told last, which is the next one's.
    failures: bool,
    place: Option<String>,
    /// The groups of tasty's that the line at hand is in, with their indentation.
    groups: Vec<(usize, String)>,
    /// HUnit's last counts: tried, errors and failures.
    cases: Option<[usize; 3]>,
    block: Option<(Form, Failure)>,
}

impl Reader {
    pub(super) fn new(stack: bool, packages: &[(String, String)]) -> Self {
        let packages = packages.iter();
        Self {
            stack,
            packages: packages
                .map(|(name, at)| (name.clone(), at.as_str().into()))
                .collect(),
            output: vec![(String::new(), Output::default())],
            now: 0,
            results: Results::default(),
        }
    }

    pub(super) fn line(&mut self, line: &str, show: &mut dyn FnMut(&str, Option<&Arc<str>>)) {
        let said = if self.stack {
            self.of_stack(line)
        } else {
            if let Some(package) = built(line) {
                self.output[0].1.at = self.directory(package);
            }
            line
        };
        let (_, output) = &mut self.output[self.now];
        output.line(said, &mut self.results);
        show(&format!("{line}\n"), output.at.as_ref());
    }

    fn directory(&self, package: &str) -> Option<Arc<str>> {
        let mut packages = self.packages.iter();
        let (_, at) = packages.find(|(name, _)| name == package)?;
        Some(at.clone())
    }

    /// What `line` says after the name of its package, whose turn it is then. A line with none goes on
    /// with the last.
    fn of_stack<'a>(&mut self, line: &'a str) -> &'a str {
        let Some((name, said)) = line.split_once('>') else {
            return line;
        };
        let name = name.trim_end();
        let said = said.strip_prefix(' ').unwrap_or(said);
        if name.is_empty() || name.contains(char::is_whitespace) {
            return line;
        }
        let known = self.output.iter().position(|(known, _)| known == name);
        let at = self.directory(name);
        // One that `packages` lacks, as its `.cabal` file is made only now, is known once a suite of it begins.
        if known.is_none() && at.is_none() && begins(said).is_none() {
            return line;
        }
        self.now = known.unwrap_or_else(|| {
            if self.output.len() <= MAX_PACKAGES {
                let output = Output {
                    at,
                    ..Output::default()
                };
                self.output.push((name.to_owned(), output));
            }
            self.output.len() - 1
        });
        said
    }

    pub(super) fn finish(mut self) -> Results {
        for (_, output) in &mut self.output {
            output.end_block(&mut self.results);
            output.count_cases(&mut self.results);
        }
        self.results
    }
}

/// The package that Cabal says it builds, as in `Building test suite 'spec' for my-app-0.1...`.
fn built(line: &str) -> Option<&str> {
    let of = ["Configuring ", "Preprocessing ", "Building "];
    if !of.iter().any(|word| line.starts_with(word)) {
        return None;
    }
    let (_, unit) = line.strip_suffix("...")?.rsplit_once(" for ")?;
    let (name, version) = unit.rsplit_once('-')?;
    let is_version = version.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    is_version.then_some(name)
}

/// The suite that a line of the tool's says begins.
fn begins(line: &str) -> Option<&str> {
    let cabal = || {
        line.strip_prefix("Test suite ")?
            .strip_suffix(": RUNNING...")
    };
    let stack = || {
        let rest = line.strip_prefix("test (suite: ")?;
        rest.split([',', ')']).next()
    };
    cabal().or_else(stack)
}

/// Whether `suite` passed, on the line that says it ended.
fn ended(line: &str, suite: &str) -> Option<bool> {
    let how = line.strip_prefix("Test suite ")?.strip_prefix(suite)?;
    match how {
        ": PASS" | " passed" => Some(true),
        ": FAIL" | " failed" => Some(false),
        _ => None,
    }
}

/// How a test of tasty's went, whose line is `adds two: OK (0.12s)`, and its name.
fn told(line: &str) -> Option<(&str, bool)> {
    let line = match line.rsplit_once(" (") {
        Some((before, time)) if time.ends_with("s)") => before,
        _ => line,
    };
    let (said, passed) = match line.strip_suffix("OK") {
        Some(said) => (said, true),
        None => (line.strip_suffix("FAIL")?, false),
    };
    let name = said.strip_suffix(' ')?.trim_end().strip_suffix(':')?;
    Some((name, passed))
}

/// How many of tasty's tests failed and passed, on the line that says so.
fn tasty_counts(line: &str) -> Option<[usize; 2]> {
    if let Some(all) = line.strip_prefix("All ") {
        let (count, _) = all.split_once(" tests passed (")?;
        return Some([0, count.parse().ok()?]);
    }
    let (failed, rest) = line.split_once(" out of ")?;
    let (all, _) = rest.split_once(" tests failed (")?;
    let (failed, all): (usize, usize) = (failed.parse().ok()?, all.parse().ok()?);
    Some([failed, all.checked_sub(failed)?])
}

/// hspec's failed, pending and passed on `9 examples, 3 failures, 2 pending`.
fn hspec_counts(line: &str) -> Option<[usize; 3]> {
    let mut counts = line.split(", ");
    let all = count_of(counts.next()?, "example")?;
    let failed = count_of(counts.next()?, "failure")?;
    let pending = match counts.next() {
        Some(pending) => pending.strip_suffix(" pending")?.parse().ok()?,
        None => 0,
    };
    let passed = all.checked_sub(failed)?.checked_sub(pending)?;
    counts.next().is_none().then_some([failed, pending, passed])
}

/// HUnit's tried, errors and failures, as the last `Cases: 3  Tried: 3  Errors: 1  Failures: 1` of `line`
/// tells them: it writes them over and over on one line.
fn hunit_counts(line: &str) -> Option<[usize; 3]> {
    let (_, last) = line.rsplit_once("Cases: ")?;
    let mut words = last.split_whitespace().skip(1);
    let mut count = |name: &str| {
        (words.next()? == name).then_some(())?;
        words.next()?.parse().ok()
    };
    Some([count("Tried:")?, count("Errors:")?, count("Failures:")?])
}

impl Output {
    fn line(&mut self, line: &str, results: &mut Results) {
        if let Some(suite) = begins(line) {
            self.end_block(results);
            self.count_cases(results);
            *self = Self {
                at: self.at.take(),
                suite: suite.to_owned(),
                ..Self::default()
            };
        } else if let Some(passed) = ended(line, &self.suite).filter(|_| !self.suite.is_empty()) {
            self.end(line, passed, results);
        } else if self.is_of_block(line) {
        } else if let Some([failed, pending, passed]) = hspec_counts(line) {
            self.end_block(results);
            self.failures = false;
            self.count(results, [failed, passed]);
            results.ignored += pending;
        } else if let Some(counts) = tasty_counts(line) {
            self.end_block(results);
            self.count(results, counts);
        } else {
            self.other(line, results);
        }
    }

    fn count(&mut self, results: &mut Results, [failed, passed]: [usize; 2]) {
        self.counted = true;
        self.counted_failed |= failed > 0;
        results.failed = results.failed.saturating_add(failed);
        results.passed = results.passed.saturating_add(passed);
    }

    /// Counts what HUnit told last.
    fn count_cases(&mut self, results: &mut Results) {
        if let Some([tried, errors, failures]) = self.cases.take() {
            let failed = errors.saturating_add(failures);
            self.count(results, [failed, tried.saturating_sub(failed)]);
        }
    }

    /// The suite ended, as `line` says.
    fn end(&mut self, line: &str, passed: bool, results: &mut Results) {
        self.end_block(results);
        self.count_cases(results);
        let early =
            (self.began && !self.counted) || (self.counted && !self.counted_failed && !passed);
        if early {
            results.early += 1;
        } else if !self.counted {
            self.count(results, [usize::from(!passed), usize::from(passed)]);
        }
        if !passed && !self.failed {
            results.fail(Failure {
                name: self.suite.clone(),
                line: cut(line).to_owned(),
                early,
                ..Failure::default()
            });
        }
        self.suite.clear();
    }

    /// Reads `line` as one of the failure at hand, if it is.
    fn is_of_block(&mut self, line: &str) -> bool {
        let Some((form, failure)) = &mut self.block else {
            return false;
        };
        let indent = line.len() - line.trim_start().len();
        let blank = line.trim().is_empty();
        let deep = match *form {
            Form::Hspec if line.starts_with("  To rerun use: ") => return true,
            Form::Hspec => 7,
            Form::Tasty(own) => own + 2,
            Form::HUnit => 0,
        };
        let ends = match form {
            Form::HUnit => line.contains("Cases: ") || line.contains("### "),
            _ => !blank && indent < deep,
        };
        if ends {
            return false;
        }
        let said = line.get(deep..).unwrap_or_default();
        if said.starts_with("Use -p '") && said.ends_with("' to rerun this test only.") {
            return true;
        }
        // tasty's and HUnit's place is a line of its own; an exception's is in the calls that led to it.
        let alone = said.ends_with(|c: char| c == ':' || c.is_ascii_digit());
        let own = |said: &str| place_at(said).filter(|_| alone);
        if failure.place.is_none() && *form != Form::Hspec {
            let called = || said.split_once("called at ").map(|(_, at)| at);
            failure.place = own(said).or_else(|| called().and_then(place_at));
            if failure.place.is_some() && called().is_none() {
                return true;
            }
        }
        if !(blank && failure.message.is_empty()) {
            add_line(&mut failure.message, said);
        }
        true
    }

    fn other(&mut self, line: &str, results: &mut Results) {
        if let Some(counts) = hunit_counts(line) {
            self.end_block(results);
            self.cases = Some(counts);
        }
        let words = line.trim_start();
        let indent = line.len() - words.len();
        if let Some((_, name)) =
            (line.split_once("### Failure in: ")).or_else(|| line.split_once("### Error in: "))
        {
            // Each test's number in its list, and its name if it has one.
            let name = name.trim();
            let named = name.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':');
            let name = if named.is_empty() { name } else { named };
            self.begin(Form::HUnit, name.to_owned(), line, results);
        } else if line == "Failures:" {
            self.end_block(results);
            self.failures = true;
        } else if let Some(name) = numbered(line).filter(|_| self.failures) {
            let place = self.place.take();
            self.begin(Form::Hspec, name.to_owned(), line, results);
            if let Some((_, failure)) = &mut self.block {
                failure.place = place.as_deref().and_then(place_at);
            }
        } else if self.failures && indent == 2 && place_at(words).is_some() {
            self.end_block(results);
            self.place = Some(words.to_owned());
        } else if let Some((name, passed)) = told(words) {
            self.end_block(results);
            self.began = true;
            self.groups.retain(|(around, _)| *around < indent);
            if !passed {
                let around = self.groups.iter().map(|(_, name)| name.as_str());
                let names: Vec<&str> = around.chain([name]).collect();
                self.begin(Form::Tasty(indent), names.join(" "), line, results);
            }
        } else if !words.is_empty() {
            self.end_block(results);
            self.began |= ["[\u{2714}]", "[\u{2718}]"]
                .iter()
                .any(|of| words.ends_with(of));
            self.groups.retain(|(around, _)| *around < indent);
            if self.groups.len() < MAX_GROUPS {
                self.groups.push((indent, cut(words).to_owned()));
            }
        }
    }

    fn begin(&mut self, form: Form, name: String, line: &str, results: &mut Results) {
        self.end_block(results);
        let failure = Failure {
            name: cut(&name).to_owned(),
            line: cut(line.trim_start()).to_owned(),
            ..Failure::default()
        };
        self.block = Some((form, failure));
    }

    fn end_block(&mut self, results: &mut Results) {
        let Some((_, mut failure)) = self.block.take() else {
            return;
        };
        self.failed = true;
        failure.message.truncate(failure.message.trim_end().len());
        // As the package's directory tells it, which the place alone does not.
        if let (Some((path, ..)), Some(at)) = (&mut failure.place, &self.at)
            && Path::new(path.as_str()).is_relative()
        {
            let whole = Path::new(at.as_ref()).join(path.as_str());
            failure.written = Some(std::mem::replace(path, whole.display().to_string()));
        }
        results.fail(failure);
    }
}
