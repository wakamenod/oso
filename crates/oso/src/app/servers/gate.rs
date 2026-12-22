//! What a language server starts with, and the gate its thread runs before each start (ADR
//! 0138, Which servers; ADR 0192): the trust, the program, the programs it runs itself and the
//! files it takes its flags from, with what each project has been told once.
//!
//! Must not depend on: the window system, and the editor only to say what a gate starts from; the
//! gate runs on the server's thread and looks at files only through `find`, `flutter::find` and
//! project detection.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_lsp::server::{Found, Gate, Start};
use oso_platform::privacy;

use super::find;
use crate::app::flutter;
use crate::config::{InSdk, LspEntry};
use crate::git::TrustedRoot;

/// What the server of `entry` for `root` starts with.
pub(super) fn start_of(root: &std::path::Path, entry: &LspEntry, number: usize) -> Start {
    Start {
        name: entry.name.clone(),
        number,
        root: root.to_owned(),
        inherit: entry.env.clone(),
        section: entry.section.clone(),
        options: entry.options.clone(),
    }
}

/// What a server's start knows of the buffer that asked for it, for a program found by the file's
/// package (ADR 0343).
#[derive(Debug, Clone, Default)]
pub(super) struct Near {
    /// The file's directory.
    from: Option<PathBuf>,
    /// The roots the record of trusted projects holds: the main repository of a worktree counts
    /// only when it is one.
    trusted: Vec<PathBuf>,
}

impl Near {
    pub(super) fn of(editor: &Editor, id: BufferId) -> Self {
        let path = editor.buffer(id).and_then(|buffer| buffer.path());
        Self {
            from: path.and_then(Path::parent).map(Path::to_owned),
            trusted: (editor.trust_list().into_iter())
                .flat_map(|list| list.roots().iter().map(|root| root.path.clone()))
                .collect(),
        }
    }

    /// The main repository of the worktree at `root`, if it is trusted and records the worktree
    /// back, both read afresh.
    fn main(&self, root: &Path, home: Option<&Path>) -> Option<PathBuf> {
        let found = crate::project::detect_root(root, home, &self.trusted)?;
        found.checked_main.map(|main| main.path)
    }

    /// The Dart program for the project at `root` (ADR 0343), with `passed` as
    /// [`find::program`]'s.
    fn dart(
        &self,
        in_sdk: &InSdk,
        root: &Path,
        passed: &mut Vec<String>,
    ) -> Result<flutter::find::Dart, String> {
        let real = |path: &Path| std::fs::canonicalize(path).ok();
        let home = privacy::home();
        let main = self.main(root, home.as_deref().and_then(real).as_deref());
        // The root is where its path leads, so the file's directory is too.
        let from = self.from.as_deref().and_then(real);
        flutter::find::dart(
            &flutter::find::Places {
                sdk: in_sdk.sdk.as_deref(),
                from: from.as_deref(),
                root,
                main: main.as_deref(),
                home,
                cache: std::env::var_os("FVM_CACHE_PATH"),
                on_path: &|name| find::on_path_any(name, root),
            },
            passed,
        )
    }
}

/// The gate the server's thread runs before each start: the trust, then the program, then the
/// programs it runs itself and the files it takes its flags from, each missing one said once a
/// project in `said` (ADR 0192).
pub(super) fn gate(
    trust: &TrustedRoot,
    entry: &LspEntry,
    (root, near): (&Path, &Near),
    said: &Said,
) -> Gate {
    let trust = trust.clone();
    let (helpers, flags_from, options) = (entry.helpers, entry.flags_from, entry.options.clone());
    let said = said.clone();
    let how = find::Where {
        in_project: entry.in_project.clone(),
        when_there: entry.when_there.clone(),
        command: entry.command.clone(),
        also_in: entry.also_in,
    };
    let in_sdk = entry.in_sdk.clone();
    let near = near.clone();
    let root = root.to_owned();
    Box::new(move || {
        trust.check()?;
        let mut notes = Vec::new();
        let mut sdk_said = None;
        // With no choice left, why each program inside the project was passed over goes with
        // the reason, so that it reaches `*LSP*` too.
        let found = match &in_sdk {
            Some(in_sdk) => near.dart(in_sdk, &root, &mut notes).map(|dart| {
                sdk_said = dart.said;
                let args = how.command.iter().skip(1).map(Into::into).collect();
                (dart.executable, args)
            }),
            None => find::program(&how, &root, &mut notes),
        };
        let (executable, args) = found.map_err(|why| {
            std::iter::once(why)
                .chain(notes.iter().cloned())
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        let (options, mut missing) =
            find::helpers(helpers, options.as_ref(), |name| find::on_path(name, &root));
        missing.extend(find::no_flags(flags_from, &root));
        missing.extend(sdk_said);
        missing.retain(|line| said.first(&root, line));
        Ok(Found {
            executable,
            args,
            notes,
            options,
            said: missing,
        })
    })
}

/// The lines each project has been told, shared by the gates of every server, so that a line
/// is said once a project, not at each start.
#[derive(Debug, Clone, Default)]
pub(super) struct Said(Arc<Mutex<HashSet<(PathBuf, String)>>>);

impl Said {
    /// Whether `line` is new to the project at `root`, which it is no longer.
    fn first(&self, root: &Path, line: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((root.to_owned(), line.to_owned()))
    }
}

#[cfg(test)]
mod tests;
