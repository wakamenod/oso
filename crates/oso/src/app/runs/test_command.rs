//! The command that runs a test, a file's tests or all of them, from the file's place in its
//! package (ADR 0361, step 4). Rust's and Go's.
//!
//! Must not depend on: the editor, threads or processes. What is on the disk is asked of `there`,
//! which the caller answers off the UI thread, for regular files under the root alone.
//!
//! - No tool is asked and nothing is guessed: where the path does not tell which program a file is
//!   in, or a name is none that the language allows, there is a reason ([`Not`]) and no command.
//! - A command is a program and its words, each a word of its own, with no shell. What comes from a
//!   path or a file never stands where an option could: it follows `--`, `--test` or `-run`, or
//!   starts with `./`.
//! - A file's command may run more than its tests, never fewer: tests that a macro makes are not
//!   known here, so it does not list those that are. Rust's `a::` takes `ba::x` too.

use std::path::{Component, Path, PathBuf};

use oso_core::editor::NamedTest;

use super::program::Program;

/// The most directories looked in above a file.
const MAX_ABOVE: usize = 32;

/// The most names of Go's tests in one command; a file with more runs its whole package.
const MAX_NAMES: usize = 200;

/// What runs all of Cargo's: every member of the workspace, and on after a program that fails.
const ALL_OF_CARGO: [&str; 2] = ["--workspace", "--no-fail-fast"];

/// Which tests to run.
#[derive(Clone, Copy, Debug)]
pub(super) enum Which<'a> {
    /// This one, of the file.
    One(&'a NamedTest),
    /// The file's, which are these.
    File(&'a [NamedTest]),
    /// All that the file's package is with: Cargo's workspace, or Go's module.
    All,
}

/// A program to run in a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TestCommand {
    pub(super) program: Program,
    pub(super) words: Vec<String>,
    pub(super) directory: PathBuf,
}

/// Why there is no command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Not {
    /// The file's language is none whose tests oso runs.
    Language,
    /// No `Cargo.toml` or `go.mod` from the file's directory up to the root.
    Package,
    /// The file has no tests.
    Tests,
    /// The path does not tell which program or package the file is in.
    Unclear,
    /// The test's name, or one around it, is made as it runs.
    Unnamed,
    /// The test is a function in no class, which `unittest` does not run.
    Function,
    /// Another reason, in words for a person.
    Said(String),
}

/// The command for `which` tests of `file`, under `root`; `there` says whether a file is.
pub(super) fn test_command(
    root: &Path,
    file: &Path,
    which: Which<'_>,
    there: &dyn Fn(&Path) -> bool,
) -> Result<TestCommand, Not> {
    let all = matches!(which, Which::All);
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let nearest = |name: &str| {
        let above = file.parent()?.ancestors().take(MAX_ABOVE);
        (above.take_while(|directory| directory.starts_with(root)))
            .find(|directory| there(&directory.join(name)))
    };
    let end = file.extension().and_then(|end| end.to_str());
    // All of them can be asked for from any file: the nearest package says of which language.
    let end = match end {
        Some("rs" | "go") => end,
        _ if !all => None,
        _ => match (nearest("Cargo.toml"), nearest("go.mod")) {
            (Some(cargo), Some(go)) if go.starts_with(cargo) && go != cargo => Some("go"),
            (Some(_), _) => Some("rs"),
            (None, Some(_)) => Some("go"),
            (None, None) => return Err(Not::Package),
        },
    };
    match end {
        Some("rs") => {
            let package = nearest("Cargo.toml").ok_or(Not::Package)?;
            let words = cargo(package, file, which, there)?;
            Ok(command("cargo", words, package))
        }
        Some("go") => {
            let module = nearest("go.mod").ok_or(Not::Package)?;
            Ok(command("go", go(module, file, which)?, module))
        }
        _ => Err(Not::Language),
    }
}

fn command(program: &'static str, words: Vec<String>, directory: &Path) -> TestCommand {
    TestCommand {
        program: Program::Named(program),
        words: [vec!["test".to_owned()], words].concat(),
        directory: directory.to_path_buf(),
    }
}

/// `path` below `above`, each part as text.
pub(super) fn below<'a>(path: &'a Path, above: &Path) -> Option<Vec<&'a str>> {
    (path.strip_prefix(above).ok()?.components())
        .map(|part| match part {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect()
}

fn cargo(
    package: &Path,
    file: &Path,
    which: Which<'_>,
    there: &dyn Fn(&Path) -> bool,
) -> Result<Vec<String>, Not> {
    if matches!(which, Which::All) {
        return Ok(ALL_OF_CARGO.map(str::to_owned).to_vec());
    }
    let parts = below(file, package).ok_or(Not::Unclear)?;
    let (mut words, modules) = target(package, &parts, there).ok_or(Not::Unclear)?;
    match which {
        Which::One(test) => {
            let inner = test.modules.iter().chain([&test.name]);
            if !inner.clone().all(|name| is_identifier(name)) {
                return Err(Not::Unclear);
            }
            let name: Vec<String> = modules.into_iter().chain(inner.cloned()).collect();
            words.extend(["--".to_owned(), name.join("::"), "--exact".to_owned()]);
        }
        // Those of a program's own file are all of the program's, as far as its path tells.
        _ if modules.is_empty() => {}
        _ => words.extend(["--".to_owned(), modules.join("::") + "::"]),
    }
    Ok(words)
}

/// The options for the program that the file `parts` of `package` is in, and its module there.
fn target(
    package: &Path,
    parts: &[&str],
    there: &dyn Fn(&Path) -> bool,
) -> Option<(Vec<String>, Vec<String>)> {
    let one = |option: &str, rest: &[&str], within: &str| {
        let (name, inner) = match rest {
            [file] => (file.strip_suffix(".rs")?, &[][..]),
            // A directory is a program's only with a `main.rs`: else several may take the file in.
            [name, inner @ ..] => {
                let main = package.join(within).join(name).join("main.rs");
                (there(&main).then_some(*name)?, inner)
            }
            [] => return None,
        };
        let inner = if inner == ["main.rs"] { &[][..] } else { inner };
        let words = vec![option.to_owned(), name.to_owned()];
        is_target(name).then_some((words, modules(inner)?))
    };
    match parts {
        ["src", "bin", rest @ ..] => one("--bin", rest, "src/bin"),
        ["tests", rest @ ..] => one("--test", rest, "tests"),
        ["examples", rest @ ..] => one("--example", rest, "examples"),
        ["benches", rest @ ..] => one("--bench", rest, "benches"),
        ["src", "lib.rs"] => Some((vec!["--lib".to_owned()], Vec::new())),
        ["src", "main.rs"] => Some((vec!["--bins".to_owned()], Vec::new())),
        ["src", rest @ ..] => {
            // Either may take a module's file in, so both run it. `--lib` alone fails with no library.
            let words: Vec<String> = [("lib.rs", "--lib"), ("main.rs", "--bins")]
                .into_iter()
                .filter(|(file, _)| there(&package.join("src").join(file)))
                .map(|(_, option)| option.to_owned())
                .collect();
            (!words.is_empty()).then_some((words, modules(rest)?))
        }
        _ => None,
    }
}

/// The modules that the file `parts` below a program's own file is, by Rust's rule for paths.
fn modules(parts: &[&str]) -> Option<Vec<String>> {
    let Some((file, directories)) = parts.split_last() else {
        return Some(Vec::new());
    };
    let own = file.strip_suffix(".rs")?;
    let own = if own == "mod" && !directories.is_empty() {
        None
    } else {
        Some(own)
    };
    (directories.iter().copied().chain(own))
        .map(|name| {
            // A file of a keyword's name is a module with a raw one, which the harness shows.
            let raw = KEYWORDS.contains(&name);
            let name = if raw {
                format!("r#{name}")
            } else {
                name.to_owned()
            };
            is_identifier(&name).then_some(name)
        })
        .collect()
}

/// Rust's keywords that a raw identifier can be.
const KEYWORDS: [&str; 49] = [
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return",
    "static", "struct", "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use",
    "virtual", "where", "while", "yield", "_",
];

/// Whether `name` is an identifier of Rust, Go or Python, a raw one of Rust's too.
pub(super) fn is_identifier(name: &str) -> bool {
    let name = name.strip_prefix("r#").unwrap_or(name);
    let word = |c: char| c == '_' || c.is_alphanumeric();
    name != "_" && !name.starts_with(char::is_numeric) && !name.is_empty() && name.chars().all(word)
}

/// Whether `name` can be a cargo target's, and no option.
fn is_target(name: &str) -> bool {
    let word = |c: char| c == '_' || c == '-' || c.is_alphanumeric();
    !name.starts_with('-') && !name.is_empty() && name.chars().all(word)
}

/// Whether `part` of a path is only that to a tool: `...` stands for any package in Go's own patterns,
/// and a blank is in no import path.
pub(super) fn is_plain(part: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || "_-.~+".contains(c);
    !part.contains("...") && part.chars().all(word)
}

fn go(module: &Path, file: &Path, which: Which<'_>) -> Result<Vec<String>, Not> {
    let words = |more: &[&str]| {
        let all = [&["-json"], more].concat();
        all.into_iter().map(str::to_owned).collect()
    };
    let tests = match which {
        Which::All => return Ok(words(&["./..."])),
        Which::One(test) => std::slice::from_ref(test),
        Which::File(tests) => tests,
    };
    let mut parts = below(file, module).ok_or(Not::Unclear)?;
    if !(parts.pop()).is_some_and(|name| name.ends_with("_test.go")) {
        return Err(Not::Tests);
    }
    if !parts.iter().all(|part| is_plain(part)) {
        return Err(Not::Unclear);
    }
    let package = if parts.is_empty() {
        ".".to_owned()
    } else {
        format!("./{}", parts.join("/"))
    };
    if !tests.iter().all(|test| is_identifier(&test.name)) {
        return Err(Not::Unclear);
    }
    let names: Vec<String> = tests.iter().map(|test| regex::escape(&test.name)).collect();
    Ok(match &names[..] {
        [name] => words(&["-run", &format!("^{name}$"), &package]),
        names if names.len() > MAX_NAMES => words(&[&package]),
        names => words(&["-run", &format!("^({})$", names.join("|")), &package]),
    })
}

#[cfg(test)]
mod tests;
