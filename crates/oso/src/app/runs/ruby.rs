//! The command that runs Ruby's tests (ADR 0361, step 5): by `rspec`, or by `ruby` and `rake` for
//! minitest and test-unit.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so
//! it is called off the UI thread.
//!
//! - It runs in the nearest directory with a file that begins a Ruby project, else in the root; with a
//!   `Gemfile.lock` there, by `bundle exec`.
//! - An example of rspec is picked by its line, a method by its class and name, and another test by a
//!   pattern of its whole name: one of the same name beside it in the file runs too.
//! - No name or path stands where an option could.

use std::path::Path;

use super::offered::bytes_of;
use super::program::Program;
use super::python::{above, is_file, parts};
use super::results::TestTool;
use super::test_command::{Not, TestCommand, Which, is_identifier};

/// The files that begin a Ruby project.
const PROJECTS: [&str; 5] = ["Gemfile", "gems.rb", ".rspec", "Rakefile", "rakefile"];

/// What a file of tests is of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Rspec,
    Minitest,
}

/// The nearest directory above `file` with a file that begins a Ruby project.
pub(super) fn project<'a>(root: &Path, real: &Path, file: &'a Path) -> Option<&'a Path> {
    above(root, file)
        .find(|directory| (PROJECTS.iter()).any(|name| is_file(&directory.join(name), real)))
}

/// The command for `which` tests of `file`, a file of Ruby's or of its project, under `root`, whose
/// real path is `real`, and what reads its output. `line` is where the one test starts, from 1.
pub(super) fn command(
    root: &Path,
    real: &Path,
    file: &Path,
    which: Which<'_>,
    line: usize,
) -> Result<(TestCommand, TestTool), Not> {
    if matches!(which, Which::File([])) {
        return Err(Not::Tests);
    }
    let directory = project(root, real, file).unwrap_or(root);
    let lock = directory.join("Gemfile.lock");
    let bundled = is_file(&lock, real);
    let kind = kind(directory, real, file, bundled.then_some(&*lock))?;
    let all = matches!(which, Which::All);
    let (program, words) = match kind {
        Kind::Rspec if all => ("rspec", Vec::new()),
        Kind::Rspec => ("rspec", vec![by_line(directory, file, which, line)?]),
        Kind::Minitest if all => {
            if !["Rakefile", "rakefile"]
                .iter()
                .any(|name| is_file(&directory.join(name), real))
            {
                let why = "there is no Rakefile, whose test task runs them all";
                return Err(Not::Said(why.into()));
            }
            ("rake", vec!["test".to_owned()])
        }
        Kind::Minitest => ("ruby", by_name(directory, file, which)?),
    };
    let (program, words) = if bundled {
        let before = ["exec", program].map(str::to_owned).to_vec();
        ("bundle", [before, words].concat())
    } else {
        (program, words)
    };
    let command = TestCommand {
        program: Program::Named(program),
        words,
        directory: directory.to_path_buf(),
    };
    let tool = match kind {
        Kind::Rspec => TestTool::Rspec,
        Kind::Minitest => TestTool::Minitest,
    };
    Ok((command, tool))
}

/// What runs `file`, by its name, or all of the project of `directory` where that says nothing.
fn kind(directory: &Path, real: &Path, file: &Path, lock: Option<&Path>) -> Result<Kind, Not> {
    // minitest has files of this name too. The lock file tells, and with none rspec is meant.
    let of_specs = || {
        let locked = lock.and_then(|lock| bytes_of(lock, real));
        match locked {
            Some(text) if !String::from_utf8_lossy(&text).contains(" rspec-core ") => {
                Kind::Minitest
            }
            _ => Kind::Rspec,
        }
    };
    let name = file
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let ruby = file.extension().is_some_and(|end| end == "rb");
    if ruby && name.ends_with("_spec") {
        return Ok(of_specs());
    }
    if ruby && (name.ends_with("_test") || name.starts_with("test_")) {
        return Ok(Kind::Minitest);
    }
    let has = |name: &str| {
        super::offered::inside(&directory.join(name), real).is_some_and(|at| at.is_dir())
    };
    match (has("spec"), has("test")) {
        (true, _) => Ok(of_specs()),
        (_, true) => Ok(Kind::Minitest),
        _ => Err(Not::Tests),
    }
}

fn by_line(directory: &Path, file: &Path, which: Which<'_>, line: usize) -> Result<String, Not> {
    let path = parts(directory, file)?.join("/");
    match which {
        Which::One(test) if !test.call => Err(Not::Unclear),
        Which::One(_) => Ok(format!("{path}:{line}")),
        _ => Ok(path),
    }
}

fn by_name(directory: &Path, file: &Path, which: Which<'_>) -> Result<Vec<String>, Not> {
    let mut words = vec!["-Ilib".to_owned(), "-Itest".to_owned()];
    words.push(parts(directory, file)?.join("/"));
    if let Which::One(test) = which {
        words.push("-n".to_owned());
        words.push(if test.call {
            pattern(&test.name)?
        } else {
            let mut names = test.modules.iter().flat_map(|name| name.split("::"));
            let bare = test.name.trim_end_matches(['?', '!']);
            if test.modules.is_empty() || !is_identifier(bare) || !names.all(is_identifier) {
                return Err(Not::Unclear);
            }
            format!("{}#{}", test.modules.join("::"), test.name)
        });
    }
    Ok(words)
}

/// The pattern of the methods that `it "NAME"` and `test "NAME"` make.
fn pattern(name: &str) -> Result<String, Not> {
    if name.chars().any(char::is_control) {
        return Err(Not::Unclear);
    }
    let joined: Vec<&str> = name.split(' ').filter(|word| !word.is_empty()).collect();
    let (whole, joined) = (regex::escape(name), regex::escape(&joined.join("_")));
    Ok(format!("/^test_(\\d+_{whole}|{joined})$/"))
}

#[cfg(all(test, unix))]
mod tests;
