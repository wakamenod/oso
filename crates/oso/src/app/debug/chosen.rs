//! What the person's `[debug]` says for the programs of a project (ADR 0371, step 4): the variables of
//! oso's that they get, and whether LLDB looks for the real type of values.
//!
//! Must not depend on: how the configuration is read, or the messages to an adapter.
//!
//! - It looks at the disk for a worktree's main repository, so it is asked off the UI thread.
//! - Variables are kept by name. Their values are read just before the start, go to the adapter in the
//!   message that starts the program, and are in no `Debug` output, no log and no words of oso's. A Python program
//!   gets them with its adapter's environment instead, and no message has them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use oso_dap::ask::Launch;

use super::find::Adapter;
use crate::app::runs::own_entry;
use crate::config::{DebugSettings, OwnAdapter};

/// The most bytes of a name that are said.
const MAX_NAME: usize = 256;
/// Said at each start of a program whose values' real types are looked for.
const REAL_TYPES: &str = "LLDB looks for the real type of values here ([debug.projects] real-types).\n\
     Opening another thread's variables can leave the program hanging.";

/// `[debug]`, and the roots that the person trusts now, to be looked at on a thread.
pub(super) struct Settings {
    pub debug: DebugSettings,
    pub trusted: Vec<PathBuf>,
}

/// What is chosen for a program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Chosen {
    /// Whether the person's own adapter starts it.
    pub own_adapter: bool,
    env: Vec<String>,
    real_types: bool,
}

impl Settings {
    /// What is chosen for the programs of the project at `root`: its own entry, or its main repository's.
    /// `by` is what debugs it.
    pub(super) fn of(&self, root: &Path, by: Adapter) -> Chosen {
        let projects = &self.debug.projects;
        let project = own_entry(projects, |project| &project.root, root, &self.trusted);
        Chosen {
            own_adapter: *by.own(&self.debug) != OwnAdapter::Found,
            env: project.map_or_else(Vec::new, |project| project.env.clone()),
            real_types: by == Adapter::Lldb && project.is_some_and(|project| project.real_types),
        }
    }
}

impl Chosen {
    /// What a start says of it, a line each, `of` being oso's variables. No value is said.
    pub(super) fn said(&self, of: impl Fn(&str) -> Option<OsString>) -> Vec<String> {
        let mut names: [Vec<String>; 3] = Default::default();
        for name in &self.env {
            let place = match of(name).map(OsString::into_string) {
                Some(Ok(_)) => 0,
                None => 1,
                Some(Err(_)) => 2,
            };
            names[place].push(oso_dap::limits::shown(name, MAX_NAME));
        }
        let [given, unset, no_text] = names.map(|names| names.join(", "));
        let mut said = vec![if given.is_empty() {
            "The variables of your shell are not passed to it.".to_owned()
        } else {
            format!("Of your shell's variables only these are passed to it: {given}")
        }];
        if !unset.is_empty() {
            said.push(format!("Not passed, as oso does not have them: {unset}"));
        }
        if !no_text.is_empty() {
            said.push(format!("Not passed, as they are not UTF-8: {no_text}"));
        }
        if self.real_types {
            said.push(REAL_TYPES.to_owned());
        }
        said
    }

    /// The names of those that a program gets with its adapter's environment, `of` being oso's variables.
    pub(super) fn inherited(&self, of: impl Fn(&str) -> Option<OsString>) -> Vec<String> {
        let is_text = |name: &&String| of(name).is_some_and(|value| value.to_str().is_some());
        self.env.iter().filter(is_text).cloned().collect()
    }

    /// `launch` as it is chosen, before any variable of oso's own is added: `of` are oso's variables, and
    /// `own` names one that oso sets itself.
    pub(super) fn applied(
        &self,
        launch: Launch,
        own: Option<&str>,
        of: impl Fn(&str) -> Option<OsString>,
    ) -> Launch {
        let launch = if self.real_types {
            launch.with_real_types()
        } else {
            launch
        };
        (self.env.iter())
            .filter(|name| own != Some(name))
            .filter_map(|name| Some((name, of(name)?.into_string().ok()?)))
            .fold(launch, |launch, (name, value)| {
                launch.with_variable(name, &value)
            })
    }
}

#[cfg(all(test, unix))]
mod tests;
