//! The one command oso sends to no server, just-lsp's that runs a recipe (ADR 0349): which recipe
//! it names, read from the command's arguments.
//!
//! Must not depend on: `server`, threads or processes; this reads values, and the app judges the
//! file and what to do with it.
//!
//! - The rule goes by the command's name, whichever program gave it. The session never sends it.
//! - Its arguments are the recipe's name, its justfile's URI and whether it has a parameter that
//!   must be given, as just-lsp 0.13.1 writes them. Anything else is refused, not guessed at.
//! - A name is one that `just` allows, so none can read as an option.

use std::path::PathBuf;

use serde_json::Value;

use crate::limits::ACTION_TITLE_BYTES_MAX;
use crate::uri;

/// The command that runs a recipe, by the name just-lsp gives it.
pub const RUN_RECIPE: &str = "just-lsp.run_recipe";

/// The recipe a [`RUN_RECIPE`] command names: its name, its justfile, and whether it has a
/// parameter that must be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    pub file: PathBuf,
    pub needs_arguments: bool,
}

/// The recipe `command`, an action's `Command`, runs, or why it cannot be told; `None` for any
/// other command.
pub(super) fn recipe(command: &Value) -> Option<Result<Recipe, &'static str>> {
    let name = command.get("command").and_then(Value::as_str)?;
    (name == RUN_RECIPE).then(|| read(command.get("arguments")))
}

fn read(arguments: Option<&Value>) -> Result<Recipe, &'static str> {
    let Some(
        [
            Value::String(name),
            Value::String(file),
            Value::Bool(needs_arguments),
        ],
    ) = arguments.and_then(Value::as_array).map(Vec::as_slice)
    else {
        return Err("oso cannot read which recipe it runs");
    };
    if !is_name(name) {
        return Err("its recipe has a name that just does not allow");
    }
    Ok(Recipe {
        name: name.clone(),
        file: uri::to_path(file).ok_or("its justfile is no file here")?,
        needs_arguments: *needs_arguments,
    })
}

/// Whether `just` allows `name` for a recipe: a letter or `_`, then letters, digits, `_` and `-`.
fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= ACTION_TITLE_BYTES_MAX
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests;
