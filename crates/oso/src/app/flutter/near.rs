//! What a program of an SDK, and a buffer's package, are looked for from (ADR 0343): the directory
//! of the buffer's file, and the projects trusted.
//!
//! Must not depend on: the window system, and the editor only to say what a look starts from;
//! the looks follow links and read metadata, on the thread that asks.

use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_platform::privacy;
use oso_platform::process::Executable;

use super::daemon::Place;
use super::find::{self, Places, Program};
use super::kept::Package;
use crate::git::printable;

/// The most characters of a package's name said.
const MAX_NAME: usize = 100;

/// What is known of the buffer that a look is for.
#[derive(Debug, Clone, Default)]
pub(in crate::app) struct Near {
    /// The file's directory.
    from: Option<PathBuf>,
    /// The roots the record of trusted projects holds: the main repository of a worktree counts
    /// only when it is one.
    trusted: Vec<PathBuf>,
}

impl Near {
    pub(in crate::app) fn of(editor: &Editor, id: BufferId) -> Self {
        let path = editor.buffer(id).and_then(|buffer| buffer.path());
        Self {
            from: path.and_then(Path::parent).map(Path::to_owned),
            trusted: (editor.trust_list().into_iter())
                .flat_map(|list| list.roots().iter().map(|root| root.path.clone()))
                .collect(),
        }
    }

    /// What is known of the directory `from`, `trusted` being the roots that the person trusts.
    pub(in crate::app) fn at(from: &Path, trusted: &[PathBuf]) -> Self {
        Self {
            from: Some(from.to_owned()),
            trusted: trusted.to_vec(),
        }
    }

    /// The file's directory, its links followed, or `root` when it has none.
    pub(in crate::app) fn directory(&self, root: &Path) -> PathBuf {
        let from = self.from.as_deref().and_then(real);
        from.unwrap_or_else(|| root.to_owned())
    }

    /// The main repository of the worktree at `root`, if it is trusted and records the worktree
    /// back, both read afresh.
    fn main(&self, root: &Path, home: Option<&Path>) -> Option<PathBuf> {
        let found = crate::project::detect_root(root, home, &self.trusted)?;
        found.checked_main.map(|main| main.path)
    }

    /// The main repository of the worktree at `root`, if it was trusted as this was made and
    /// records the worktree back, which is read afresh.
    pub(in crate::app) fn main_repository(&self, root: &Path) -> Option<PathBuf> {
        self.main(root, privacy::home().as_deref().and_then(real).as_deref())
    }

    /// The program that `wanted` finds of the SDK of the project at `root`, `sdk` being
    /// `[flutter] sdk`; what was passed over on the way says why in `passed`.
    pub(in crate::app) fn sdk(
        &self,
        sdk: Option<&str>,
        root: &Path,
        passed: &mut Vec<String>,
        wanted: fn(&Places<'_>, &mut Vec<String>) -> Result<Program, String>,
    ) -> Result<Program, String> {
        let home = privacy::home();
        let main = self.main(root, home.as_deref().and_then(real).as_deref());
        // The root is where its path leads, so the file's directory is too.
        let from = self.from.as_deref().and_then(real);
        wanted(
            &Places {
                sdk,
                from: from.as_deref(),
                root,
                main: main.as_deref(),
                home,
                cache: std::env::var_os("FVM_CACHE_PATH"),
                on_path: &|name| on_path(name, root),
            },
            passed,
        )
    }

    /// The package the buffer is in, under `root`, as it is kept: by the main repository for a
    /// worktree, so that a repository's worktrees share it.
    pub(super) fn place(&self, root: &Path) -> Result<Place, String> {
        let from = self.from.as_deref().and_then(real);
        let from = from.as_deref().unwrap_or(root);
        let path = find::package(from, root)
            .ok_or_else(|| "No pubspec.yaml here or above, up to the project's root".to_owned())?;
        let home = privacy::home().as_deref().and_then(real);
        let main = self.main(root, home.as_deref());
        let kept_root = main.as_deref().unwrap_or(root);
        let (Some(root_text), Some(path_text)) = (kept_root.to_str(), path.to_str()) else {
            return Err("The package's path is not text".into());
        };
        let name = (path.file_name().or_else(|| kept_root.file_name())).unwrap_or_default();
        Ok(Place {
            name: printable(&name.to_string_lossy(), MAX_NAME),
            package: Package {
                root: root_text.to_owned(),
                path: path_text.to_owned(),
            },
        })
    }
}

/// Whether `from`, a directory of the project at `root`, is in a package. It follows links and reads
/// metadata.
pub(super) fn in_package(from: &Path, root: &Path) -> bool {
    real(from).is_some_and(|from| find::package(&from, root).is_some())
}

fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// A program on `PATH`, the project and the current directory left out, only looked at, of any
/// kind on Windows.
fn on_path(name: &str, root: &Path) -> Option<PathBuf> {
    let found = Executable::from_path(name, Some(root)).ok()?;
    Some(found.path().to_owned())
}

#[cfg(test)]
mod tests;
