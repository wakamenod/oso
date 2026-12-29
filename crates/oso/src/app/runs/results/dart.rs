//! What `dart test --reporter=json` or `flutter test --machine` wrote (ADR 0361, step 6): an event a line.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - What is shown is the text in the events, never the events. It is cleaned here: a control character
//!   is escaped in the JSON, so the run's own cleaning did not see it.
//! - How a test ended tells whether it passed, not whether an error was told of it: one that is tried
//!   again may pass after one. One that ended in a way not known here failed.
//! - A run that ended before it said so ended early, as by a test that calls `exit(0)`.
//! - A failure's place is the first call in the test's own file, else where the test begins. The output
//!   tells that in a line of oso's own, so that both go to the same one.
//! - A failed widget test's error says only that the words are above it. They are what it printed before,
//!   from [`CAUGHT`] on, and its place is in them.
//! - An event that is not known is passed over. Both tools' events were seen from real runs (`dart*.jsonl`,
//!   `flutter*.jsonl`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use regex::Regex;
use serde_json::Value;

use super::super::read::{DART_CALL, DART_FRAME, file_of};
use super::{Failure, Place, Results, add_line, cut, place_at};
use crate::vcs::commit::{log_lines, log_rest};

/// The most tests and files kept; past them a test counts only if it failed, with no name.
const MAX_TESTS: usize = 50_000;

/// The most bytes of words kept at once, of all the tests that go on.
const MAX_WORDS: usize = 8 * 1024 * 1024;

/// The code that the tool ends with when no test ran.
const NONE_RAN: i32 = 79;

/// What a line has that begins the words of an error which Flutter caught, and what one begins with that
/// an error of `testWidgets` says of them.
const CAUGHT: &str = "\u{2561} EXCEPTION CAUGHT BY ";
const ABOVE: &str = "Test failed. See exception logs above.";

/// What a line of Flutter's own begins with, which tells of the program that runs the tests.
const OF_FLUTTER: &str = "[{\"event\":\"test.startedProcess\"";

/// What Flutter puts before the first error of a file that does not compile, up to the end of the path that
/// follows it.
const BROKEN: [&str; 2] = ["Compilation failed for testPath=", "_test.dart: "];

type Show<'a> = dyn FnMut(&str, Option<&Arc<str>>) + 'a;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    GoesOn,
    Passed,
    /// It failed, was skipped, or is no test of a person's.
    Told,
}

#[derive(Debug, Default)]
struct Test {
    name: String,
    /// The file it is in, from the package's directory.
    file: String,
    /// Where it begins.
    begins: Option<Place>,
    /// The first call in its own file that an error told, and that file as the output has it.
    call: Option<(Place, String)>,
    /// The first such call in what Flutter printed of an error it caught, and whether one was printed.
    caught: Option<(Place, String)>,
    is_caught: bool,
    /// What its errors say, then what it printed.
    errors: String,
    printed: String,
    /// Whether an error of it is in the output.
    shown: bool,
    state: State,
}

#[derive(Debug)]
pub(in crate::app) struct Reader {
    /// The package's directory, as [`slashes`] gives it.
    at: String,
    calls: [Option<Regex>; 2],
    files: HashMap<u64, String>,
    tests: HashMap<u64, Test>,
    kept: usize,
    /// Whether an event came, and what the last one said of the whole run.
    begun: bool,
    done: Option<bool>,
    ran: usize,
    last: String,
    results: Results,
}

/// `text`, which was escaped in JSON, as whole cleaned lines.
fn clean(text: &Value) -> String {
    let mut rest = Vec::new();
    let mut clean = log_lines(text.as_str().unwrap_or_default().as_bytes(), &mut rest);
    clean.push_str(&log_rest(&mut rest));
    clean
}

/// `words` of an error, with the first place in a file that does not compile at the beginning of a line, as
/// the others are: Flutter writes it after [`BROKEN`].
fn apart(words: &str) -> String {
    let [before, end] = BROKEN;
    let at = words.find(before).and_then(|from| {
        let line = words[from..].lines().next()?;
        Some(from + line.find(end)? + end.len())
    });
    at.map_or_else(
        || words.to_owned(),
        |at| format!("{}\n{}", words[..at].trim_end(), &words[at..]),
    )
}

/// `name` as one line.
fn one_line(name: &Value) -> String {
    let name = clean(name);
    let lines: Vec<&str> = name.lines().collect();
    cut(&lines.join(" ")).to_owned()
}

fn number(of: &Value) -> Option<usize> {
    usize::try_from(of.as_u64()?).ok().filter(|of| *of > 0)
}

/// `path` with `/` alone between its names, by the rules of Windows (`windows`) or of Unix. The package's
/// directory, an address and the tool itself each write a path in another way on Windows.
pub(super) fn slashes(path: &str, windows: bool) -> String {
    if !windows {
        return path.to_owned();
    }
    (path.strip_prefix(r"\\?\").unwrap_or(path)).replace('\\', "/")
}

/// What `path` is from the directory `at`, both as [`slashes`] gives them, if it is below that.
pub(super) fn below<'a>(path: &'a str, at: &str, windows: bool) -> Option<&'a str> {
    let (before, rest) = path.split_at_checked(at.len())?;
    let same = before == at || windows && before.eq_ignore_ascii_case(at);
    rest.strip_prefix('/').filter(|_| same)
}

impl Reader {
    pub(super) fn new(at: &str) -> Self {
        Self {
            at: slashes(at, cfg!(windows)).trim_end_matches('/').to_owned(),
            calls: [DART_CALL, DART_FRAME].map(|call| Regex::new(call).ok()),
            files: HashMap::new(),
            tests: HashMap::new(),
            kept: 0,
            begun: false,
            done: None,
            ran: 0,
            last: String::new(),
            results: Results::default(),
        }
    }

    /// Reads `line`, and gives `show` what to show of it.
    pub(super) fn line(&mut self, line: &str, show: &mut Show<'_>) {
        let event: Option<Value> = (line.starts_with('{'))
            .then(|| serde_json::from_str(line).ok())
            .flatten();
        let Some(event) = event.filter(|event| event["type"].is_string()) else {
            if line.starts_with(OF_FLUTTER) {
                return;
            }
            // The tool's own words, or what a test wrote past it.
            return show(&format!("{line}\n"), None);
        };
        self.begun = true;
        let id = event["testID"].as_u64();
        match event["type"].as_str().unwrap_or_default() {
            "suite" => self.suite(&event["suite"]),
            "testStart" => self.start(&event["test"]),
            "print" => {
                let text = clean(&event["message"]);
                show(&text, None);
                self.keep(id, &text, false);
                self.caught(id, &text);
            }
            "error" => self.error(id, &event, show),
            "testDone" => self.ended(id, &event, show),
            "done" => self.done = event["success"].as_bool(),
            _ => {}
        }
    }

    fn suite(&mut self, suite: &Value) {
        if let (Some(id), Some(path)) = (suite["id"].as_u64(), suite["path"].as_str())
            && self.files.len() < MAX_TESTS
            && let Some(file) = self.file(path)
        {
            self.files.insert(id, file);
        }
    }

    /// The file that `named`, a path or an address, is, from the package's directory if it is below that.
    fn file(&self, named: &str) -> Option<String> {
        let elsewhere = ["package:", "dart:"];
        if elsewhere.iter().any(|of| named.starts_with(of)) {
            return None;
        }
        let path = file_of(named).filter(|path| !path.contains(char::is_control))?;
        let path = slashes(&path, cfg!(windows));
        let below = below(&path, &self.at, cfg!(windows));
        Some(cut(below.unwrap_or(&path)).to_owned())
    }

    fn start(&mut self, test: &Value) {
        let Some(id) = test["id"].as_u64().filter(|_| self.tests.len() < MAX_TESTS) else {
            return;
        };
        // One that a helper makes has its own place there, and the one in its file as the root's.
        let place = |url: &str, line: &str, column: &str| {
            let file = self.file(test[url].as_str()?)?;
            Some((file, number(&test[line])?, number(&test[column])))
        };
        let begins = place("root_url", "root_line", "root_column")
            .or_else(|| place("url", "line", "column"));
        let suite = test["suiteID"].as_u64();
        let suite = suite.and_then(|suite| self.files.get(&suite).cloned());
        let file = suite.or_else(|| begins.as_ref().map(|(file, ..)| file.clone()));
        let test = Test {
            name: one_line(&test["name"]),
            file: file.unwrap_or_default(),
            begins,
            ..Test::default()
        };
        self.tests.insert(id, test);
    }

    /// Keeps `text`, whole lines of the test `id`: an error's words, or what it printed.
    fn keep(&mut self, id: Option<u64>, text: &str, of_error: bool) {
        let test = id.and_then(|id| self.tests.get_mut(&id));
        let Some(test) = test.filter(|_| self.kept < MAX_WORDS) else {
            return;
        };
        let words = if of_error {
            &mut test.errors
        } else {
            &mut test.printed
        };
        let before = words.len();
        text.lines().for_each(|line| add_line(words, line));
        self.kept += words.len() - before;
    }

    /// Looks in `text`, which the test `id` printed, for the place of an error that Flutter caught.
    fn caught(&mut self, id: Option<u64>, text: &str) {
        let Some(test) = id.and_then(|id| self.tests.get(&id)) else {
            return;
        };
        let from = if test.is_caught {
            Some(0)
        } else {
            text.find(CAUGHT)
        };
        let Some(from) = from.filter(|_| test.caught.is_none()) else {
            return;
        };
        let call = self.call(&text[from..], &test.file);
        if let Some(test) = id.and_then(|id| self.tests.get_mut(&id)) {
            (test.is_caught, test.caught) = (true, call);
        }
    }

    /// `line` of a trace. Dart's `test` widens the first blank in it to set the calls below each other, and
    /// in a file's name that has one that is another file: the name of `file` is put right.
    fn mended<'a>(&self, line: &'a str, file: &str) -> Cow<'a, str> {
        let call = self.calls[0].as_ref().and_then(|call| call.captures(line));
        let Some(path) = call.and_then(|call| call.get(1)) else {
            return line.into();
        };
        let narrow = |path: &str| path.split_whitespace().collect::<Vec<_>>().join(" ");
        let named = slashes(path.as_str(), cfg!(windows));
        if !file.contains(' ') || named == file || narrow(&named) != narrow(file) {
            return line.into();
        }
        format!("{}{file}{}", &line[..path.start()], &line[path.end()..]).into()
    }

    /// The first call in `trace` whose file is `file`, and that file as the trace has it.
    fn call(&self, trace: &str, file: &str) -> Option<(Place, String)> {
        trace.lines().find_map(|line| {
            let call = (self.calls.iter().flatten()).find_map(|call| call.captures(line))?;
            let written = file_of(&call[1])?;
            let own = self.file(&call[1]).filter(|own| own == file)?;
            let place = (own, call[2].parse().ok()?, call[3].parse().ok());
            Some((place, written))
        })
    }

    fn error(&mut self, id: Option<u64>, event: &Value, show: &mut Show<'_>) {
        let (words, trace) = (apart(&clean(&event["error"])), clean(&event["stackTrace"]));
        self.keep(id, &words, true);
        let known = id.and_then(|id| self.tests.get(&id));
        let file = known.map_or("", |test| &test.file);
        let trace: Vec<_> = (trace.trim_end().lines())
            .map(|line| self.mended(line, file))
            .collect();
        let trace = trace.join("\n");
        let name = known.map_or("a test", |test| &test.name);
        let mut text = format!("error in {name}\n");
        let mut add = |line: &str| {
            text.push_str(if line.is_empty() { "" } else { "  " });
            text.push_str(line);
            text.push('\n');
        };
        words.lines().for_each(&mut add);
        let call = known.and_then(|test| {
            let file = Some(test.file.as_str()).filter(|file| !file.is_empty())?;
            // A file that does not compile has no call: its errors name their places.
            let above = || test.caught.clone().filter(|_| words.starts_with(ABOVE));
            self.call(&trace, file).or_else(above).or_else(|| {
                words.lines().find_map(|line| {
                    let place = place_at(line.trim_start())?;
                    let own = self.file(&place.0).filter(|own| own == file)?;
                    Some(((own, place.1, place.2), place.0))
                })
            })
        });
        if let (None, Some(begins)) = (&call, known.and_then(|test| test.begins.as_ref())) {
            add(&begins_at(begins));
        }
        trace.lines().for_each(&mut add);
        show(&text, None);
        let Some((id, test)) = id.and_then(|id| Some((id, self.tests.get_mut(&id)?))) else {
            return;
        };
        test.shown = true;
        if test.call.is_none() {
            test.call = call;
        }
        // One that went on after its test had ended well: the test did not pass after all.
        if test.state == State::Passed {
            self.results.passed -= 1;
            self.fail(id);
        }
    }

    fn ended(&mut self, id: Option<u64>, event: &Value, show: &mut Show<'_>) {
        let went_well = event["result"] == "success";
        let test = id.and_then(|id| Some((id, self.tests.get_mut(&id)?)));
        let Some((id, test)) = test else {
            // Past the most that are kept, or its beginning never came.
            if !went_well {
                self.results.failed += 1;
            }
            return;
        };
        if test.state != State::GoesOn {
            return;
        }
        if went_well {
            self.kept -= test.errors.len() + test.printed.len();
            (test.errors, test.printed) = (String::new(), String::new());
            test.state = State::Told;
            if event["skipped"] == true {
                self.results.ignored += 1;
            } else if event["hidden"] != true {
                test.state = State::Passed;
                self.results.passed += 1;
                self.ran += 1;
                self.last.clone_from(&test.name);
            }
            return;
        }
        if !test.shown {
            let begins = test.begins.as_ref();
            let begins = begins.map_or_else(String::new, |at| format!("  {}\n", begins_at(at)));
            show(&format!("error in {}\n{begins}", test.name), None);
        }
        self.ran += 1;
        self.last.clone_from(&test.name);
        self.fail(id);
    }

    /// The test `id` failed.
    fn fail(&mut self, id: u64) {
        self.results.failed += 1;
        let Some(test) = self.tests.get_mut(&id) else {
            return;
        };
        test.state = State::Told;
        let errors = std::mem::take(&mut test.errors);
        let printed = std::mem::take(&mut test.printed);
        self.kept -= errors.len() + printed.len();
        // They only say that the words are in what it printed.
        let above = test.is_caught && errors.starts_with(ABOVE);
        let mut message = if above { String::new() } else { errors };
        printed
            .lines()
            .for_each(|line| add_line(&mut message, line));
        let (place, written) = match test.call.take() {
            Some((place, written)) => (Some(place), Some(written)),
            None => (test.begins.clone(), None),
        };
        self.results.fail(Failure {
            of: test.file.clone(),
            name: test.name.clone(),
            message: message.trim_end().to_owned(),
            place,
            written,
            line: format!("error in {}", test.name),
            early: false,
        });
    }

    pub(super) fn finish(mut self) -> (Results, String) {
        self.results.none = Some(NONE_RAN);
        self.results.no_good = self.done == Some(false);
        if self.ran == 1 {
            self.results.only = Some(std::mem::take(&mut self.last));
        }
        // A run told as a failed one with none that failed is no good one either.
        let early = match self.done {
            None => self.begun,
            Some(well) => !well && self.results.passed > 0,
        };
        if !early || self.results.failed > 0 {
            return (self.results, String::new());
        }
        // The first that goes on, one of a person's before one that loads a file.
        let on = self
            .tests
            .iter()
            .filter(|(_, test)| test.state == State::GoesOn);
        let on = on.min_by_key(|(id, test)| (test.begins.is_none(), **id));
        let (name, begins) = on.map_or(("dart test", None), |(_, test)| {
            (test.name.as_str(), test.begins.clone())
        });
        let line = format!("ended early: {name}");
        let rest = begins
            .as_ref()
            .map_or_else(String::new, |at| format!("  {}\n", begins_at(at)));
        let rest = format!("{line}\n{rest}");
        self.results.early = 1;
        self.results.failures.push(Failure {
            name: name.to_owned(),
            place: begins,
            line,
            early: true,
            ..Failure::default()
        });
        (self.results, rest)
    }
}

/// Where a test begins, as a line in the form of the tool's calls ([`DART_CALL`]).
fn begins_at((file, line, column): &Place) -> String {
    format!("{file} {line}:{}  (the test)", column.unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::{below, slashes};

    /// Each system's rules, on every system.
    #[test]
    fn a_file_is_known_from_the_package_s_directory() {
        let from = |path: &str, at: &str, windows| {
            let (path, at) = (slashes(path, windows), slashes(at, windows));
            below(&path, at.trim_end_matches('/'), windows).map(str::to_owned)
        };
        let own = Some("test/a b_test.dart".to_owned());
        for at in [r"\\?\C:\w", r"C:\w", "c:/W/"] {
            for path in [r"C:\w\test\a b_test.dart", "C:/w/test/a b_test.dart"] {
                assert_eq!(from(path, at, true), own, "{path} {at}");
            }
            for path in [
                r"C:\w2\a.dart",
                r"D:\w\a.dart",
                r"test\a.dart",
                r"C:\w",
                "é",
            ] {
                assert_eq!(from(path, at, true), None, "{path} {at}");
            }
        }
        assert_eq!(
            from(r"C:\a.dart", r"\\?\C:\", true).as_deref(),
            Some("a.dart")
        );
        assert_eq!(slashes(r"test\a.dart", true), "test/a.dart");
        assert_eq!(from("/w/test/a b_test.dart", "/w", false), own);
        assert_eq!(from("/a.dart", "/", false).as_deref(), Some("a.dart"));
        for path in ["/W/a.dart", "/w2/a.dart", r"/w\a.dart", "test/a.dart"] {
            assert_eq!(from(path, "/w", false), None, "{path}");
        }
        assert_eq!(slashes(r"a\b.dart", false), r"a\b.dart");
    }
}
