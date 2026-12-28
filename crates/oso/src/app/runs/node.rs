//! The command that runs JavaScript's and TypeScript's tests by Node's own runner (ADR 0361, step 5).
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so
//! it is called off the UI thread.
//!
//! - It runs where the nearest `package.json` is, no higher than the root, and only where the `test`
//!   script there is `node --test`. The script is read, never run.
//! - `node` takes a path as a pattern: `[id]/a.test.js` runs `i/a.test.js`. The signs known to be safe
//!   once escaped are, and a path with another has no command.
//! - `node` gives the file to a second `node`, where one that begins with `-` is an option, though it
//!   came after `--` or as `./-r.js`. So such a path has no command either.

use std::path::Path;

use serde_json::Value;

use super::named::MAX_BYTES;
use super::offered::bytes_of;
use super::program::Program;
use super::python::above;
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, below, is_plain};

/// Whether `file` is one that Node runs by itself.
pub(super) fn is_script(file: &Path) -> bool {
    let end = file.extension().and_then(|end| end.to_str());
    matches!(end, Some("js" | "cjs" | "mjs" | "ts" | "cts" | "mts"))
}

/// The nearest directory above `file`, no higher than `root`, with a `package.json`, whatever it is.
pub(super) fn project<'a>(root: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file).find(|directory| {
        let path = directory.join("package.json");
        path.symlink_metadata().is_ok()
    })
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
    let files = script_s_files(directory, real)?;
    let mut words = ["--test", "--test-reporter=spec"]
        .map(str::to_owned)
        .to_vec();
    let mut only = None;
    match which {
        Which::All if files => {
            let why = "the test script names its files; C-c c c runs a command";
            return Err(Not::Said(why.into()));
        }
        Which::All => {}
        Which::One(_) | Which::File(_) => {
            if let Which::One(test) = which {
                let names = test.modules.iter().chain([&test.name]);
                let names: Vec<&str> = names.map(String::as_str).collect();
                words.push(format!("--test-name-pattern={}", pattern(&names)?));
            }
            let parts = below(file, directory).ok_or(Not::Unclear)?;
            words.push(escaped(&parts).ok_or_else(|| {
                let why = "node would read this file's path as a pattern or an option";
                Not::Said(why.into())
            })?);
            only = Some(parts.join("/"));
        }
    }
    let command = TestCommand {
        program: Program::Named("node"),
        words,
        directory: directory.to_path_buf(),
    };
    Ok((command, TestTool::Node { file: only }))
}

/// Whether the `test` script of `directory`, which is `node --test`, names files after that; or why no
/// test of the project is run by it.
fn script_s_files(directory: &Path, real: &Path) -> Result<bool, Not> {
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
    Ok(named)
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

/// The pattern of the whole name of the test in the last of `names`, those around it before it.
///
/// It begins with `^`, so a name in slashes is not read as a pattern with flags.
fn pattern(names: &[&str]) -> Result<String, Not> {
    // Node leaves out the blanks at both ends of a whole name.
    let whole = names.join(" ");
    let whole = whole.trim_matches(' ');
    if whole.is_empty() {
        return Err(Not::Unnamed);
    }
    if whole.chars().any(char::is_control) {
        let why = "this test's name has a line break or another control character";
        return Err(Not::Said(why.into()));
    }
    Ok(format!("^{}$", regex::escape(whole)))
}

#[cfg(all(test, unix))]
mod tests;
