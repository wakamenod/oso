//! A line that begins with `python`, typed to debug a Python program (ADR 0371): the words of Python's own, the file
//! or the module, and the program's arguments.
//!
//! Must not depend on: the editor's state, the file system or a process.
//!
//! - No shell reads the line. `cd DIRECTORY &&` before it is read as words, as for cargo.
//! - Python's own order holds: flags, then a file or `-m MODULE`, then the program's arguments, which are never read.
//! - A flag that is not known is refused, never dropped: `-c` holds a program of its own, and `-i` waits for keys.
//! - Which Python runs it is the project's to say, not the line's, so a path or a version there is refused.

use super::cargo::is_below;
use super::program::Named;
use crate::app::flutter::split;
use crate::app::runs::TestsOf;

/// Python's flags that go on and take no value.
const ALONE: [&str; 5] = ["-B", "-O", "-OO", "-u", "-b"];

/// What a line that begins with `python` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PythonRun {
    /// Where it runs, from the root; empty for the root itself.
    pub below: String,
    /// Python's own words, each with its value.
    pub flags: Vec<String>,
    pub target: Target,
    /// The program's arguments.
    pub args: Vec<String>,
}

/// What Python runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A file, from where it runs.
    File(String),
    /// A module by its dotted name.
    Module(String),
}

impl PythonRun {
    /// What `line` asks for, or `None` if it does not begin so.
    ///
    /// # Errors
    ///
    /// For a person, if it names no file or module of the project, or Python would do something else for it.
    pub(super) fn of(line: &str) -> Result<Option<Self>, String> {
        // One that cannot be split is refused as a program's line is.
        let Ok(words) = split(line) else {
            return Ok(None);
        };
        let mut words = words.as_slice();
        let mut below = String::new();
        if let [cd, directory, and, rest @ ..] = words
            && cd == "cd"
            && and == "&&"
        {
            directory.clone_into(&mut below);
            words = rest;
        }
        let [python, rest @ ..] = words else {
            return Ok(None);
        };
        if python != "python" && python != "python3" {
            return Ok(None);
        }
        if !below.is_empty() && !is_below(&below) {
            return Err(format!(
                "{below} is not a directory below the project's root"
            ));
        }
        Self::of_words(below, rest).map(Some)
    }

    /// What `words`, after `python`, ask for, run `below` the root.
    ///
    /// # Errors
    ///
    /// As [`Self::of`].
    pub(super) fn of_words(below: String, words: &[String]) -> Result<Self, String> {
        let (flags, words) = flags(words)?;
        let (target, args) = match words {
            [m, module, args @ ..] if m == "-m" => {
                if !is_module(module) {
                    return Err(format!("{module} is not the name of a module"));
                }
                (Target::Module(module.clone()), args)
            }
            [m] if m == "-m" => return Err("-m needs the name of a module".to_owned()),
            [file, args @ ..] => {
                if !file.ends_with(".py") || !is_below(file) {
                    return Err(format!("{file} is no .py file below the project's root"));
                }
                (Target::File(file.clone()), args)
            }
            [] => {
                return Err(
                    "Name the program after python, as in: python main.py, or python -m shop"
                        .to_owned(),
                );
            }
        };
        Ok(Self {
            below,
            flags,
            target,
            args: args.to_vec(),
        })
    }

    /// Whose tests it runs, if it does.
    pub(super) fn tests(&self) -> Option<TestsOf> {
        match &self.target {
            Target::Module(name) if name == "pytest" => Some(TestsOf::Pytest),
            Target::Module(name) if name == "unittest" => Some(TestsOf::Unittest),
            _ => None,
        }
    }

    /// The one test that it runs, if it is one by its whole name, `Adds::test_b` or `t.test_a.Adds.test_b`.
    pub(super) fn one(&self) -> Option<&str> {
        let mut named = self.args.iter().filter(|word| !word.starts_with('-'));
        let (Some(only), None) = (named.next(), named.next()) else {
            return None;
        };
        let (name, last) = match self.tests()? {
            TestsOf::Pytest => {
                let (_, name) = only.split_once("::")?;
                (name, name.rsplit("::").next()?)
            }
            _ => {
                // A module of tests may be named as a test is, so a class is to stand before it.
                let (class, last) = only.rsplit_once('.')?;
                let class = class.rsplit('.').next()?;
                class.starts_with(char::is_uppercase).then_some(())?;
                (only.as_str(), last)
            }
        };
        last.starts_with("test").then_some(name)
    }

    /// The program, as a start takes it.
    pub(super) fn named(&self) -> Named {
        Named {
            program: self.name().to_owned(),
            args: self.args.clone(),
            below: self.below.clone(),
            tests: (self.tests()).map(|_| self.one().unwrap_or_else(|| self.name()).to_owned()),
            package: None,
            called: None,
        }
    }

    /// What the program is called.
    pub(super) fn name(&self) -> &str {
        match &self.target {
            Target::File(name) | Target::Module(name) => name,
        }
    }
}

/// Python's flags that `words` begin with, up to the file or `-m`, and the rest.
fn flags(mut words: &[String]) -> Result<(Vec<String>, &[String]), String> {
    let mut flags = Vec::new();
    while let [word, rest @ ..] = words
        && word.starts_with('-')
        && word != "-m"
    {
        words = rest;
        if ALONE.contains(&word.as_str()) {
            flags.push(word.clone());
            continue;
        }
        // The value stands in the word or after it.
        let (name, joined) = word.split_at(word.len().min(2));
        if name != "-X" && name != "-W" {
            return Err(format!(
                "{word} is not understood here: name a file, or a module after -m"
            ));
        }
        let value = match (joined, words) {
            ("", [value, rest @ ..]) => {
                words = rest;
                value.as_str()
            }
            (joined, _) => joined,
        };
        let good = if name == "-X" {
            value == "dev"
        } else {
            is_filter(value)
        };
        if !good {
            return Err(format!("{name} does not take {value:?} here"));
        }
        flags.extend([name.to_owned(), value.to_owned()]);
    }
    Ok((flags, words))
}

/// Whether `value` is a filter of warnings, such as `error::DeprecationWarning`.
fn is_filter(value: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':');
    !value.is_empty() && value.chars().all(plain)
}

/// Whether `name` is a dotted name of Python's.
fn is_module(name: &str) -> bool {
    let is_part = |part: &str| {
        let begins = part
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_');
        begins && part.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    name.split('.').all(is_part)
}

#[cfg(test)]
mod tests;
