//! A line that begins with `uv run` or `poetry run`, typed to debug a Python program (ADR 0371): what the tool is asked
//! first, so that it makes the environment ready and says its Python, and the program that this Python then runs.
//!
//! Must not depend on: the editor's state, the file system or a process.
//!
//! - **The tool never starts the program:** it would stand between the debugger and the program. It gets the person's own
//!   flags and a line of oso's in the program's place, so it does what it would do for the person.
//! - A file with its own list of packages has an environment of its own in uv, but only if uv is given the file itself.
//! - A flag that is not known is refused, never dropped: some name another program, file, place or server.
//! - A command of the project's, as in `uv run serve`, is refused: which module it is stands elsewhere.

use super::cargo::is_below;
use super::python::PythonRun;
use crate::app::flutter::split;

/// uv's flags that go on and take no value.
const ALONE: [&str; 8] = [
    "--locked",
    "--frozen",
    NO_SYNC,
    "--offline",
    "--no-dev",
    "--all-extras",
    "--all-groups",
    NO_DOWNLOADS,
];
/// Those that take a plain name.
const NAMED: [&str; 3] = ["--extra", "--group", "--package"];
/// Has uv leave the environment as it is.
const NO_SYNC: &str = "--no-sync";
/// Has uv fetch no Python.
const NO_DOWNLOADS: &str = "--no-python-downloads";
/// Has Python say where it is, by a program that reads nothing of the project's.
const SAYS: [&str; 4] = ["python", "-I", "-c", "import sys; print(sys.executable)"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Uv,
    Poetry,
}

/// What a line that begins with `uv run` or `poetry run` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ToolRun {
    tool: Tool,
    /// The tool's own words, each with its value.
    flags: Vec<String>,
    /// What the environment's Python runs.
    pub run: PythonRun,
    /// The file, if uv itself is given it, and not a Python.
    file: Option<String>,
}

/// What makes the environment ready: one command, or two of which the second runs if the first ended well. The last
/// line that is written is the path of its Python.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ready {
    pub tool: &'static str,
    pub words: Vec<String>,
    pub then: Option<Vec<String>>,
}

impl ToolRun {
    /// What `line` asks for, or `None` if it does not begin so.
    ///
    /// # Errors
    ///
    /// For a person, if it names no file or module of the project, or the tool would do something else for it.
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
        let (tool, words) = match words {
            [tool, run, rest @ ..] if tool == "uv" && run == "run" => (Tool::Uv, rest),
            [tool, run, rest @ ..] if tool == "poetry" && run == "run" => (Tool::Poetry, rest),
            _ => return Ok(None),
        };
        if !below.is_empty() && !is_below(&below) {
            return Err(format!(
                "{below} is not a directory below the project's root"
            ));
        }
        let (flags, words) = match tool {
            Tool::Uv => flags(words)?,
            Tool::Poetry => (Vec::new(), words),
        };
        let (python, file) = python_words(tool, words)?;
        Ok(Some(Self {
            tool,
            flags,
            run: PythonRun::of_words(below, &python)?,
            file,
        }))
    }

    /// What the tool is called.
    pub(super) const fn tool(&self) -> &'static str {
        match self.tool {
            Tool::Uv => "uv",
            Tool::Poetry => "poetry",
        }
    }

    /// What makes the environment ready. `listed` is whether the file that is run has its own list of packages.
    pub(super) fn ready(&self, listed: bool) -> Ready {
        let words = |first: &[&str], flags: &[String], last: &[&str]| -> Vec<String> {
            (first.iter().copied())
                .chain(flags.iter().map(String::as_str))
                .chain(last.iter().copied())
                .map(str::to_owned)
                .collect()
        };
        let tool = self.tool();
        let Some(file) = self.file.as_deref().filter(|_| listed) else {
            return Ready {
                tool,
                words: words(&["run"], &self.flags, &SAYS),
                then: None,
            };
        };
        // uv's two commands for such a file. The second fetches nothing, should the environment be gone by then.
        let find = words(
            &["python", "find", NO_DOWNLOADS, "--script", file],
            &[],
            &[],
        );
        if self.flags.iter().any(|flag| flag == NO_SYNC) {
            return Ready {
                tool,
                words: find,
                then: None,
            };
        }
        // As `uv run` does, packages that are there and not in the list stay.
        Ready {
            tool,
            words: words(&["sync", "--inexact"], &self.flags, &["--script", file]),
            then: Some(find),
        }
    }

    /// What to tell a person whose file has its own list of packages, which is not used.
    pub(super) fn list_unused(&self) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        let name = self.run.name();
        let way = match self.tool {
            Tool::Uv => format!("uv run {name} would use it"),
            Tool::Poetry => "poetry knows no such lists".to_owned(),
        };
        Some(format!("{name}'s own list of packages is not used: {way}."))
    }
}

/// What a Python is given for `words`, which stand where `tool` takes a program; and the file, if uv is given it itself.
fn python_words(tool: Tool, words: &[String]) -> Result<(Vec<String>, Option<String>), String> {
    let given = |first: &[&str], rest: &[String]| -> Vec<String> {
        (first.iter().map(|word| (*word).to_owned()))
            .chain(rest.iter().cloned())
            .collect()
    };
    let of_uv = tool == Tool::Uv;
    match words {
        [python, rest @ ..] if python == "python" || python == "python3" => {
            Ok((rest.to_vec(), None))
        }
        [pytest, rest @ ..] if pytest == "pytest" => Ok((given(&["-m", "pytest"], rest), None)),
        [m, rest @ ..] if of_uv && (m == "-m" || m == "--module") => {
            Ok((given(&["-m"], rest), None))
        }
        [file, ..] if of_uv && file.ends_with(".py") && !file.contains("://") => {
            Ok((words.to_vec(), Some(file.clone())))
        }
        [word, ..] => Err(format!(
            "{word} is not understood here: name python and a file, or a module after python -m"
        )),
        [] if of_uv => Err("Name the program after uv run, as in: uv run main.py".to_owned()),
        [] => Err("Name the program after poetry run, as in: poetry run python main.py".to_owned()),
    }
}

/// uv's flags that `words` begin with, and the rest. `-m` is no flag here: a module's name follows it.
fn flags(mut words: &[String]) -> Result<(Vec<String>, &[String]), String> {
    let mut flags: Vec<String> = Vec::new();
    while let [word, rest @ ..] = words
        && word.starts_with('-')
        && word != "-m"
        && word != "--module"
    {
        words = rest;
        if ALONE.contains(&word.as_str()) {
            // uv takes each once.
            if !flags.contains(word) {
                flags.push(word.clone());
            }
            continue;
        }
        let (name, joined) = match word.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (word.as_str(), None),
        };
        if !NAMED.contains(&name) {
            return Err(format!(
                "{word} is not understood here: make the environment ready in a terminal, and type python"
            ));
        }
        let value = match (joined, words) {
            (Some(value), _) => value,
            (None, [value, rest @ ..]) => {
                words = rest;
                value
            }
            (None, []) => "",
        };
        if !is_name(value) {
            return Err(format!("{name} does not take {value:?} here"));
        }
        flags.push(format!("{name}={value}"));
    }
    Ok((flags, words))
}

/// Whether `name` is one of a package, a group or an extra.
fn is_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.chars().all(plain)
}

/// How much of a file is looked at for a list of packages.
pub(super) const LIST_BYTES: usize = 64 * 1024;

/// Whether `text`, a Python file's first bytes, has its own list of packages, as uv sees one: a line `# /// script`.
pub(super) fn is_listed(text: &[u8]) -> bool {
    text.split(|byte| *byte == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == b"# /// script")
}

#[cfg(test)]
mod tests;
