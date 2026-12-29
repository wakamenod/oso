//! The command that runs JavaScript's and TypeScript's tests, by Node's own runner, vitest or jest (ADR
//! 0361, step 5).
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so
//! it is called off the UI thread.
//!
//! - It runs where the nearest `package.json` is, no higher than the root, and only where the `test`
//!   script there is `node --test`, `vitest` or `jest` alone. The script is read, never run.
//! - `node` takes a path as a pattern: `[id]/a.test.js` runs `i/a.test.js`. The signs known to be safe
//!   once escaped are, and a path with another has no command.
//! - `node` gives the file to a second `node`, where one that begins with `-` is an option, though it
//!   came after `--` or as `./-r.js`. So such a path has no command either.

use std::path::Path;

use serde_json::Value;

use super::named::MAX_BYTES;
use super::offered::bytes_of;
use super::program::{Package, Program};
use super::python::above;
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below, is_plain};

/// Whether `file` is one of JavaScript's or TypeScript's.
pub(super) fn is_script(file: &Path) -> bool {
    let end = file.extension().and_then(|end| end.to_str());
    matches!(
        end,
        Some("js" | "cjs" | "mjs" | "jsx" | "ts" | "cts" | "mts" | "tsx")
    )
}

/// The nearest directory above `file`, no higher than `root`, with a `package.json`, whatever it is.
pub(super) fn project<'a>(root: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file).find(|directory| {
        let path = directory.join("package.json");
        path.symlink_metadata().is_ok()
    })
}

/// What a project's `test` script runs its tests by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Runner {
    /// Node's own; whether the script names files after it.
    Node {
        files: bool,
    },
    Vitest,
    Jest,
}

/// The command for `which` tests of `file` under `root`, whose real path is `real`, and what reads its
/// output.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
) -> Result<(TestCommand, TestTool), Not> {
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let directory = project(root, file).ok_or(Not::Package)?;
    let runner = runner(directory, real)?;
    let names: Option<Vec<&str>> = match which {
        Which::One(test) => {
            let names = test.modules.iter().chain([&test.name]);
            Some(names.map(String::as_str).collect())
        }
        Which::File(_) | Which::All => None,
    };
    let parts = match which {
        Which::All => None,
        Which::One(_) | Which::File(_) => Some(below(file, directory).ok_or(Not::Unclear)?),
    };
    let (names, parts) = (names.as_deref(), parts.as_deref());
    let own = |name| {
        let found = Package::of(root, directory, name).ok_or_else(|| {
            let why = format!("{name} is not in node_modules/.bin; install the project's packages");
            Not::Said(why)
        })?;
        // So that a bad one is told now. It is looked at again as it starts.
        found.executable(root).map_err(Not::Said)?;
        Ok(Program::Package(found))
    };
    let (program, words, tool) = match runner {
        Runner::Node { files } => {
            let only = parts.map(|parts| parts.join("/"));
            let tool = TestTool::Node { file: only };
            (Program::Named("node"), by_node(files, names, parts)?, tool)
        }
        Runner::Vitest => {
            let tool = TestTool::Vitest {
                one: parts.is_some(),
            };
            (own("vitest")?, by_vitest(names, parts)?, tool)
        }
        Runner::Jest => (own("jest")?, by_jest(names, parts)?, TestTool::Jest),
    };
    let command = TestCommand {
        program,
        words,
        directory: directory.to_path_buf(),
    };
    Ok((command, tool))
}

/// The words after `node` for the test whose names are `names`, in the file whose path is `parts`.
/// `files` says whether the script names files.
fn by_node(
    files: bool,
    names: Option<&[&str]>,
    parts: Option<&[&str]>,
) -> Result<Vec<String>, Not> {
    let mut words = ["--test", "--test-reporter=spec"]
        .map(str::to_owned)
        .to_vec();
    let Some(parts) = parts else {
        if files {
            let why = "the test script names its files; C-c c c runs a command";
            return Err(Not::Said(why.into()));
        }
        return Ok(words);
    };
    let end = parts.last().and_then(|name| name.rsplit('.').next());
    if matches!(end, Some("jsx" | "tsx")) {
        return Err(Not::Said("node itself runs no .jsx or .tsx file".into()));
    }
    if let Some(names) = names {
        // Node leaves out the blanks at both ends of a whole name.
        let whole = whole(names, " ")?;
        let whole = regex::escape(whole.trim_matches(' '));
        words.push(format!("--test-name-pattern=^{whole}$"));
    }
    words.push(escaped(parts).ok_or_else(|| {
        let why = "node would read this file's path as a pattern or an option";
        Not::Said(why.into())
    })?);
    Ok(words)
}

/// The words after `vitest`. It takes a file by a part of its path, so another whose path holds this one
/// runs too. Its reporter is named, as the project's settings may have another.
fn by_vitest(names: Option<&[&str]>, parts: Option<&[&str]>) -> Result<Vec<String>, Not> {
    let mut words = ["run", "--reporter=default"].map(str::to_owned).to_vec();
    words.extend(parts.map(path).transpose()?);
    if let Some(names) = names {
        // Between the names of a test, vitest 5 has ` > ` and an older one a blank.
        words.extend(["-t".to_owned(), pattern(names, "(?: >)? ")?]);
    }
    Ok(words)
}

/// The words after `jest`, which takes a path as it is with `--runTestsByPath`, else as a pattern.
fn by_jest(names: Option<&[&str]>, parts: Option<&[&str]>) -> Result<Vec<String>, Not> {
    let mut words = Vec::new();
    if let Some(parts) = parts {
        words.extend(["--runTestsByPath".to_owned(), path(parts)?]);
    }
    if let Some(names) = names {
        words.extend(["-t".to_owned(), pattern(names, " ")?]);
    }
    Ok(words)
}

/// What the `test` script of `directory` runs, if that is all it does; or why no test of the project is
/// run by it.
fn runner(directory: &Path, real: &Path) -> Result<Runner, Not> {
    let said = |why: &str| Err(Not::Said(why.to_owned()));
    let bytes = bytes_of(&directory.join("package.json"), real);
    let read = bytes
        .filter(|bytes| bytes.len() <= MAX_BYTES)
        .and_then(|bytes| {
            let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            serde_json::from_slice::<Value>(text).ok()
        });
    let Some(read) = read else {
        return said("package.json cannot be read, or is over 1 MiB");
    };
    let script = |name: &str| read.get("scripts")?.get(name)?.as_str();
    let Some(test) = script("test") else {
        return said("package.json has no test script; C-c c c runs a command");
    };
    if script("pretest").is_none() {
        // Without `run`, vitest would go on and watch the files where a terminal is.
        match test.trim_matches(' ') {
            "vitest" | "vitest run" | "vitest --run" => return Ok(Runner::Vitest),
            "jest" => return Ok(Runner::Jest),
            _ => {}
        }
    }
    let mut words = test.split_ascii_whitespace();
    let known = words.next() == Some("node") && words.next() == Some("--test");
    let mut files = words.peekable();
    let named = files.peek().is_some();
    // What a shell reads as more than the name of a file, and what node reads as an option.
    let more = test.contains(['\n', '\r'])
        || files.any(|word| {
            let bare = word.trim_start_matches(['"', '\'']);
            bare.starts_with('-') || word.contains(|c| "&|;<>$`()#\\".contains(c))
        });
    if !known || more || script("pretest").is_some() {
        return said("oso does not know this test script; C-c c c runs a command");
    }
    Ok(Runner::Node { files: named })
}

/// The path of `parts` as the pattern that is that path alone. `None` where a sign in it is not known
/// to be safe.
fn escaped(parts: &[&str]) -> Option<String> {
    if parts.first()?.starts_with('-') {
        return None;
    }
    let mut path = String::new();
    for (at, part) in parts.iter().enumerate() {
        if at > 0 {
            path.push('/');
        }
        for c in part.chars() {
            match c {
                '[' | ']' | '(' | ')' => path.extend(['[', c, ']']),
                '.' | '@' | '$' | ' ' => path.push(c),
                _ if is_plain(c.encode_utf8(&mut [0; 4])) => path.push(c),
                _ => return None,
            }
        }
    }
    Some(path)
}

/// The path of `parts` for vitest and jest, which take these signs as they are. Below `./`, one that
/// begins with `-` is no option.
fn path(parts: &[&str]) -> Result<String, Not> {
    let known = |c: char| "[](){},@$ !%&;='".contains(c) || is_plain(c.encode_utf8(&mut [0; 4]));
    if parts.is_empty() || !parts.iter().all(|part| part.chars().all(known)) {
        let why = "this file's path has a sign that the test runner may not take as it is";
        return Err(Not::Said(why.into()));
    }
    let path = parts.join("/");
    Ok(if path.starts_with(['-', '!', '@']) {
        format!("./{path}")
    } else {
        path
    })
}

/// The pattern of the whole name of the test in the last of `names`, those around it before it, with
/// `between` in between.
///
/// It begins with `^`, so it is no option.
pub(super) fn pattern(names: &[&str], between: &str) -> Result<String, Not> {
    whole(names, " ")?;
    let names: Vec<String> = names.iter().map(|name| regex::escape(name)).collect();
    Ok(format!("^{}$", names.join(between)))
}

/// `names` as one, with `between` in between, if a runner can be asked for it.
fn whole(names: &[&str], between: &str) -> Result<String, Not> {
    let whole = names.join(between);
    if whole.trim_matches(' ').is_empty() {
        return Err(Not::Unnamed);
    }
    if whole.chars().any(char::is_control) {
        let why = "this test's name has a line break or another control character";
        return Err(Not::Said(why.into()));
    }
    Ok(whole)
}

#[cfg(all(test, unix))]
mod tests;
