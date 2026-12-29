//! What a project's settings of cargo hold that a program under the debugger does not get (ADR 0371): a
//! runner, and variables for the program.
//!
//! Must not depend on: the editor's state or a process.
//!
//! - It reads the disk, so it is called off the UI thread: the files under the root alone, links followed,
//!   from where cargo runs up to the root. The person's own settings are not read, and nothing is said of them.
//! - A file can nest deep enough to need a large stack: a caller's thread has [`crate::config::STACK`].
//! - It says what a file holds, not what cargo would do: a runner may be another target's. No name or value
//!   of a variable is said.

use std::path::Path;

use toml::de::{DeTable, DeValue};

use crate::app::runs::bytes_of;
use crate::config::tear_down;

/// The most directories looked in.
const MAX_ABOVE: usize = 32;
/// The most bytes read of a file; of a larger one nothing is said.
const MAX_BYTES: usize = 256 * 1024;

/// What is not used of the settings for `directory` in the project at `root`, a line each.
pub(super) fn unused(root: &Path, directory: &Path) -> Vec<String> {
    let (Ok(real), Ok(directory)) = (root.canonicalize(), directory.canonicalize()) else {
        return Vec::new();
    };
    let above = (directory.ancestors().take(MAX_ABOVE)).take_while(|at| at.starts_with(&real));
    above.flat_map(|at| in_directory(at, &real)).collect()
}

fn in_directory(at: &Path, real: &Path) -> Vec<String> {
    // Cargo takes the first alone where both are there.
    let found = ["config", "config.toml"].into_iter().find_map(|name| {
        let path = at.join(".cargo").join(name);
        Some((bytes_of(&path, real)?, path))
    });
    let Some((bytes, path)) = found.filter(|(bytes, _)| bytes.len() <= MAX_BYTES) else {
        return Vec::new();
    };
    let settings = (str::from_utf8(&bytes).ok()).and_then(|text| DeTable::parse(text).ok());
    let Some(settings) = settings else {
        return Vec::new();
    };
    let (runner, variables) = holds(settings.get_ref());
    tear_down(settings.into_inner());
    let path = path.strip_prefix(real).unwrap_or(&path);
    let path = oso_dap::limits::shown(&path.display().to_string(), 1024);
    let mut said = Vec::new();
    if runner {
        said.push(format!("Not used: the runner in {path}"));
    }
    if variables {
        said.push(format!("Not given to the program: [env] in {path}"));
    }
    said
}

/// Whether `settings` have a runner for a target, and variables.
fn holds(settings: &DeTable<'_>) -> (bool, bool) {
    let table = |value: &DeValue<'_>, has: &dyn Fn(&DeTable<'_>) -> bool| match value {
        DeValue::Table(table) => has(table),
        _ => false,
    };
    let of = |name: &str, has: &dyn Fn(&DeTable<'_>) -> bool| {
        (settings.get(name)).is_some_and(|value| table(value.get_ref(), has))
    };
    let runs = |target: &DeTable<'_>| target.contains_key("runner");
    let runner = of("target", &|targets| {
        (targets.values()).any(|target| table(target.get_ref(), &runs))
    });
    (runner, of("env", &|variables| !variables.is_empty()))
}

#[cfg(all(test, unix))]
mod tests;
