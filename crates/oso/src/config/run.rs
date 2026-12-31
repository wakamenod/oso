//! `[run]`: the person's own commands for a project's tests and its build, and more variables that a
//! run gets (ADR 0361, step 8).
//!
//! Must not depend on: `app` or the file system; nothing is looked for on disk here.
//!
//! - A test command is a program and its words, with no shell. `{file}` and `{test}` in a word are read
//!   here, once, so that what they stand for is never read again. Another `{name}` is a mistake.
//! - `at-point` has a `{test}` and `file` a `{file}`: without it the command would run other tests than
//!   those asked for.
//! - A command with a mistake is left out whole, and oso's own runs in its place.

use oso_core::buffer::Mode;
use toml::Spanned;
use toml::de::DeValue;

use super::lsp::command;
use super::modes::{MODES, server_mode_names};
use super::paths::user_path_of;
use super::problems::{Found, cut, quoted};
use super::sessions::env_names;
use super::{table, type_name, unknown};

/// The most projects `[run.projects]` takes.
const MAX_PROJECTS: usize = 64;
/// The longest path of a project, in bytes.
const MAX_PATH: usize = 4096;
/// The longest `compile`, in bytes: the most that the prompt's list shows.
const MAX_COMPILE: usize = 1024;

/// `[run]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunSettings {
    /// `env`: more variables of oso's that every run gets, by name.
    pub env: Vec<String>,
    /// `[run.tests.LANGUAGE]`.
    pub tests: Vec<(Mode, OwnTests)>,
    /// `[run.projects."ROOT"]`, in the order of the file.
    pub projects: Vec<OwnProject>,
}

/// The person's commands for tests, each in place of oso's own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnTests {
    pub at_point: Option<OwnCommand>,
    pub file: Option<OwnCommand>,
    pub all: Option<OwnCommand>,
    /// `reads`: the tool whose output they write.
    pub reads: Option<Reads>,
}

impl OwnTests {
    fn is_empty(&self) -> bool {
        self.at_point.is_none() && self.file.is_none() && self.all.is_none()
    }
}

/// `[run.projects."ROOT"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnProject {
    /// Absolute or `~/…`, as written.
    pub root: String,
    /// `compile`: what the person would type at `compile`'s prompt.
    pub compile: Option<String>,
    pub tests: OwnTests,
}

/// A program, a name on `PATH` or an absolute path, and its words.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OwnCommand {
    pub program: String,
    pub words: Vec<Vec<Part>>,
}

/// A part of a word.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Part {
    Text(String),
    /// `{file}`
    File,
    /// `{test}`
    Test,
}

/// A tool whose output oso reads as it comes, with nothing asked of the tool for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    Cargo,
    Unittest,
    Pytest,
    Rspec,
    Minitest,
    Xcodebuild,
}

const READS: [(&str, Reads); 6] = [
    ("cargo", Reads::Cargo),
    ("unittest", Reads::Unittest),
    ("pytest", Reads::Pytest),
    ("rspec", Reads::Rspec),
    ("minitest", Reads::Minitest),
    ("xcodebuild", Reads::Xcodebuild),
];

/// `[run]`.
pub(super) fn run(value: &Spanned<DeValue<'_>>, found: &mut Found) -> RunSettings {
    const TABLE: &str = "[run]";
    let mut run = RunSettings::default();
    let Some(entries) = table(value, TABLE, found) else {
        return run;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "env" => run.env = env_names(value, TABLE, found),
            "tests" => run.tests = languages(value, found),
            "projects" => run.projects = projects(value, found),
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    run
}

fn languages(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<(Mode, OwnTests)> {
    let mut kept = Vec::new();
    for (name, value) in table(value, "[run.tests]", found).into_iter().flatten() {
        let name = (name.get_ref().as_ref(), name.span().start);
        let mode = (MODES.iter())
            .find(|(known, mode)| *known == name.0 && *mode != Mode::Fundamental)
            .map(|(_, mode)| *mode);
        let Some(mode) = mode else {
            found.at(
                name.1,
                format_args!(
                    "[run.tests] takes {}, not {}",
                    server_mode_names(),
                    quoted(&cut(name.0))
                ),
            );
            continue;
        };
        let label = format!("[run.tests.{}]", name.0);
        let (tests, _) = commands(value, &label, false, found);
        if !tests.is_empty() {
            kept.push((mode, tests));
        }
    }
    kept
}

fn projects(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<OwnProject> {
    let mut kept = Vec::new();
    for (name, value) in table(value, "[run.projects]", found).into_iter().flatten() {
        let at = name.span().start;
        if kept.len() == MAX_PROJECTS {
            found.at(
                at,
                format_args!("[run.projects] takes at most {MAX_PROJECTS} projects"),
            );
            break;
        }
        let Some(root) = user_path_of(name.get_ref(), at, "[run.projects]", MAX_PATH, found) else {
            continue;
        };
        let label = format!("[run.projects.{}]", quoted(&cut(&root)));
        let (tests, compile) = commands(value, &label, true, found);
        if compile.is_some() || !tests.is_empty() {
            kept.push(OwnProject {
                root,
                compile,
                tests,
            });
        }
    }
    kept
}

/// The commands of the table `label`, with `compile` if it is a project's.
fn commands(
    value: &Spanned<DeValue<'_>>,
    label: &str,
    project: bool,
    found: &mut Found,
) -> (OwnTests, Option<String>) {
    let (mut tests, mut compile) = (OwnTests::default(), None);
    for (name, value) in table(value, label, found).into_iter().flatten() {
        match name.get_ref().as_ref() {
            "at-point" => tests.at_point = own(value, label, "at-point", found),
            "file" => tests.file = own(value, label, "file", found),
            "all" => tests.all = own(value, label, "all", found),
            "reads" => tests.reads = reads(value, label, found),
            "compile" if project => compile = typed(value, label, found),
            other => unknown(found, name.span().start, other, label),
        }
    }
    let entries = || value.get_ref().as_table().into_iter().flatten();
    let is_command = |key: &str| matches!(key, "at-point" | "file" | "all");
    if let Some(reads) = entries().find(|(name, _)| name.get_ref() == "reads")
        && tests.reads.is_some()
        && !entries().any(|(name, _)| is_command(name.get_ref()))
    {
        found.at(
            reads.0.span().start,
            format_args!("{label} reads needs an at-point, file or all whose output it is"),
        );
    }
    (tests, compile)
}

/// The command `key` of the table `label`.
fn own(
    value: &Spanned<DeValue<'_>>,
    label: &str,
    key: &str,
    found: &mut Found,
) -> Option<OwnCommand> {
    let mut words = command(value, &format!("{label} {key}"), found)?.into_iter();
    let program = words.next()?;
    let words: Vec<String> = words.collect();
    let mut say = |why: &dyn std::fmt::Display| {
        found.at(value.span().start, format_args!("{label} {key} {why}"));
        None
    };
    if (words.iter().chain([&program])).any(|word| word.contains(char::is_control)) {
        return say(&"takes words with no line break or other control character");
    }
    let is_name = |part: &Part| !matches!(part, Part::Text(_));
    if program.is_empty() || !parts(&program).is_ok_and(|parts| !parts.iter().any(is_name)) {
        return say(&"takes a program that is written out, first");
    }
    let words = match (words.iter().map(|word| parts(word))).collect::<Result<Vec<_>, _>>() {
        Ok(words) => words,
        Err(name) => {
            let name = quoted(&cut(name)).to_string();
            return say(&format_args!("has {name}; it takes {{file}} and {{test}}"));
        }
    };
    let has = |part: &Part| words.iter().flatten().any(|of| of == part);
    let (file, test) = (has(&Part::File), has(&Part::Test));
    match key {
        "at-point" if !test => say(&"needs a {test}, or it would run other tests too"),
        "file" if !file => say(&"needs a {file}, or it would run other tests too"),
        "file" if test => say(&"takes {file} and no {test}"),
        "all" if file || test => say(&"takes no {file} and no {test}"),
        _ => Some(OwnCommand { program, words }),
    }
}

/// The parts of `word`, or the `{name}` in it that stands for nothing. Braces around anything but
/// small letters and hyphens are text.
fn parts(word: &str) -> Result<Vec<Part>, &str> {
    let (mut parts, mut text) = (Vec::new(), String::new());
    let mut rest = word;
    while let Some(open) = rest.find('{') {
        let name = rest[open + 1..].split_once('}').map(|(name, _)| name);
        let is_name = |name: &&str| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '-')
        };
        let Some(name) = name.filter(is_name) else {
            text.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        let end = open + name.len() + 2;
        let part = match name {
            "file" => Part::File,
            "test" => Part::Test,
            _ => return Err(&rest[open..end]),
        };
        text.push_str(&rest[..open]);
        if !text.is_empty() {
            parts.push(Part::Text(std::mem::take(&mut text)));
        }
        parts.push(part);
        rest = &rest[end..];
    }
    text.push_str(rest);
    if !text.is_empty() || parts.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(parts)
}

fn reads(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<Reads> {
    let given = match value.get_ref() {
        DeValue::String(name) => {
            if let Some((_, reads)) = READS.iter().find(|(known, _)| known == name) {
                return Some(*reads);
            }
            quoted(&cut(name)).to_string()
        }
        other => type_name(other).to_owned(),
    };
    let names = READS.map(|(name, _)| name).join(", ");
    found.at(
        value.span().start,
        format_args!("{label} reads takes one of {names}, not {given}"),
    );
    None
}

/// `compile`: one line that the person's shell runs.
fn typed(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<String> {
    if let DeValue::String(text) = value.get_ref() {
        let text = text.trim();
        if !text.is_empty() && text.len() <= MAX_COMPILE && !text.contains(char::is_control) {
            return Some(text.to_owned());
        }
    }
    found.at(
        value.span().start,
        format_args!("{label} compile takes a command as you type it, one line of at most {MAX_COMPILE} bytes"),
    );
    None
}
