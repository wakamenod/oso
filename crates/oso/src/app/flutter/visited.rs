//! Whether a package was visited in a trusted project (ADR 0343, Keys): until then Flutter's
//! commands and menu are hidden. Looked for on a thread of its own, `oso-flutter-package`.
//!
//! Must not depend on: the menu or the keys; `configuration` hides by what is found here.
//!
//! - The selected buffer's directory is looked at, else its project's root, once each. When the
//!   window gains the focus they are forgotten, as another program may have made a package.
//! - Only metadata is read. Once a package is found, nothing is looked at again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::thread;

use super::near::in_package;
use crate::app::{App, UserEvent};

/// The most looks that run at once: one that a hung disk holds is not waited for.
const MAX_LOOKS: usize = 4;
/// The most directories remembered as looked at.
const MAX_LOOKED: usize = 1000;

#[derive(Default)]
pub(super) struct Visited {
    found: bool,
    looked: HashSet<PathBuf>,
    looking: usize,
}

impl App {
    /// Whether a package was visited, so that Flutter's commands show.
    pub(in crate::app) fn flutter_package_found(&self) -> bool {
        self.flutter.visited.found
    }

    /// Has the directories looked at before looked at again, as they are visited.
    pub(in crate::app) fn forget_flutter_looks(&mut self) {
        self.flutter.visited.looked.clear();
    }

    /// After an event: looks for a package where the selected buffer is, if its project is trusted.
    pub(super) fn look_for_flutter_package(&mut self) {
        let visited = &mut self.flutter.visited;
        if visited.found || visited.looking >= MAX_LOOKS {
            return;
        }
        let buffer = self.editor.current().1;
        let project = (buffer.project()).filter(|id| self.editor.project_trusted(*id));
        let Some(project) = project.and_then(|id| self.editor.project(id)) else {
            return;
        };
        let root = project.root();
        let from = buffer.path().and_then(Path::parent).unwrap_or(root);
        if visited.looked.contains(from) {
            return;
        }
        if visited.looked.len() >= MAX_LOOKED {
            visited.looked.clear();
        }
        let (from, root) = (from.to_owned(), root.to_owned());
        visited.looked.insert(from.clone());
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("oso-flutter-package".into())
            .spawn(move || {
                let done = super::Done::Visited(in_package(&from, &root));
                let _ = waker.send(UserEvent::Flutter(done));
            });
        if spawned.is_ok() {
            visited.looking += 1;
        }
    }

    /// A look ended, and says whether it found a package.
    pub(super) fn flutter_visited(&mut self, found: bool) {
        let visited = &mut self.flutter.visited;
        visited.looking = visited.looking.saturating_sub(1);
        if found && !std::mem::replace(&mut visited.found, true) {
            self.refresh_hidden();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn flutter_starts_hidden() {
        let editor = crate::app::starting_editor();
        for name in crate::commands::flutter::HIDDEN {
            assert!(editor.hidden_commands().contains(&name), "{name}");
        }
    }
}
