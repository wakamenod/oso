//! `[debug]`: the person's own `lldb-dap`, `dlv` and `debugpy`, and what the programs of a project get under the debugger
//! (ADR 0371, step 4).
//!
//! Must not depend on: `app` or the file system; nothing is looked for on disk here.
//!
//! - A bad path of any is kept as one, so that no program starts by another adapter instead.
//! - Variables are only named here, never their values.

use toml::Spanned;
use toml::de::DeValue;

use super::paths::{user_path, user_path_of};
use super::problems::{Found, cut, quoted};
use super::sessions::env_names;
use super::{table, type_name, unknown};

/// The most projects `[debug.projects]` takes.
const MAX_PROJECTS: usize = 64;
/// The longest path, in bytes.
const MAX_PATH: usize = 4096;

/// `[debug]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugSettings {
    pub lldb_dap: OwnAdapter,
    /// Delve, for Go programs.
    pub dlv: OwnAdapter,
    /// `debugpy-adapter`, for Python programs.
    pub debugpy: OwnAdapter,
    /// `[debug.projects."ROOT"]`, in the order of the file.
    pub projects: Vec<DebugProject>,
}

/// Which adapter of a kind starts a program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum OwnAdapter {
    /// The one that oso finds.
    #[default]
    Found,
    /// The one at this path, absolute or `~/…`, as written.
    At(String),
    /// None, as the setting has a mistake.
    Mistake,
}

/// `[debug.projects."ROOT"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DebugProject {
    /// Absolute or `~/…`, as written.
    pub root: String,
    /// `env`: the variables of oso's that its programs get, by name.
    pub env: Vec<String>,
    /// `real-types`: whether LLDB looks for the real type of values.
    pub real_types: bool,
}

/// `[debug]`.
pub(super) fn debug(value: &Spanned<DeValue<'_>>, found: &mut Found) -> DebugSettings {
    const TABLE: &str = "[debug]";
    let mut debug = DebugSettings::default();
    for (name, value) in table(value, TABLE, found).into_iter().flatten() {
        match name.get_ref().as_ref() {
            "lldb-dap" => {
                let path = user_path(value, "[debug] lldb-dap", "lldb-dap's", MAX_PATH, found);
                debug.lldb_dap = path.map_or(OwnAdapter::Mistake, OwnAdapter::At);
            }
            "dlv" => {
                let path = user_path(value, "[debug] dlv", "dlv's", MAX_PATH, found);
                debug.dlv = path.map_or(OwnAdapter::Mistake, OwnAdapter::At);
            }
            "debugpy" => {
                let path = user_path(
                    value,
                    "[debug] debugpy",
                    "debugpy-adapter's",
                    MAX_PATH,
                    found,
                );
                debug.debugpy = path.map_or(OwnAdapter::Mistake, OwnAdapter::At);
            }
            "projects" => debug.projects = projects(value, found),
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    debug
}

fn projects(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<DebugProject> {
    const TABLE: &str = "[debug.projects]";
    let mut kept = Vec::new();
    for (name, value) in table(value, TABLE, found).into_iter().flatten() {
        let at = name.span().start;
        if kept.len() == MAX_PROJECTS {
            found.at(
                at,
                format_args!("{TABLE} takes at most {MAX_PROJECTS} projects"),
            );
            break;
        }
        if let Some(root) = user_path_of(name.get_ref(), at, TABLE, MAX_PATH, found) {
            kept.push(project(root, value, found));
        }
    }
    kept
}

fn project(root: String, value: &Spanned<DeValue<'_>>, found: &mut Found) -> DebugProject {
    let label = format!("[debug.projects.{}]", quoted(&cut(&root)));
    let mut project = DebugProject {
        root,
        env: Vec::new(),
        real_types: false,
    };
    for (name, value) in table(value, &label, found).into_iter().flatten() {
        match name.get_ref().as_ref() {
            "env" => project.env = env_names(value, &label, found),
            "real-types" => match value.get_ref() {
                DeValue::Boolean(real) => project.real_types = *real,
                other => found.at(
                    value.span().start,
                    format_args!(
                        "{label} real-types takes true or false, not {}",
                        type_name(other)
                    ),
                ),
            },
            other => unknown(found, name.span().start, other, &label),
        }
    }
    project
}
