//! Graphs and annotations let go as their project's trust was taken back (ADR 0114, as amended):
//! what each showed, so that `g` in its buffer reads it again once the project is trusted again.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here runs git, or keeps a
//! root or a thread: until the person's `g`, what was let go does nothing, and that `g` needs a
//! new root of the project, which only a trusted one gives.

use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::editor::{BlameTarget, Editor};
use oso_core::project::ProjectId;

use super::super::App;
use super::graph::Shows;
use crate::commands::vcs::{blame, graph};

/// What was let go, each by its buffer, which still shows its last text.
#[derive(Default)]
pub(super) struct LetGo {
    graphs: Vec<(BufferId, ProjectId, Shows)>,
    blames: Vec<(BufferId, ProjectId, Annotated)>,
}

/// What an annotation showed.
pub(super) struct Annotated {
    /// The file, as its buffer visits it, and as git names it now.
    pub(super) path: PathBuf,
    pub(super) head: Vec<u8>,
    /// The file's name in the revision shown.
    pub(super) name: Vec<u8>,
    pub(super) source: BufferId,
    pub(super) target: BlameTarget,
    pub(super) columns: bool,
}

impl LetGo {
    pub(super) fn graph(&mut self, buffer: BufferId, project: ProjectId, shows: Shows) {
        self.graphs.push((buffer, project, shows));
    }

    pub(super) fn blame(&mut self, buffer: BufferId, project: ProjectId, shown: Annotated) {
        self.blames.push((buffer, project, shown));
    }

    /// The annotation of the file at `path`, if one was let go.
    pub(super) fn blame_of(&self, path: &Path) -> Option<BufferId> {
        (self.blames.iter())
            .find(|(_, _, shown)| shown.path == path)
            .map(|(buffer, ..)| *buffer)
    }

    /// The annotation in `buffer`, which is now read again.
    pub(super) fn take_blame(&mut self, buffer: BufferId) -> Option<Annotated> {
        let index = self.blames.iter().position(|(id, ..)| *id == buffer)?;
        Some(self.blames.swap_remove(index).2)
    }

    /// Forgets the graph in `buffer`, which is now read again.
    pub(super) fn forget_graph(&mut self, buffer: BufferId) {
        self.graphs.retain(|(id, ..)| *id != buffer);
    }

    /// Forgets those whose buffer was killed.
    pub(super) fn forget_killed(&mut self, editor: &Editor) {
        self.graphs
            .retain(|(id, ..)| editor.git_graph_of(*id).is_some());
        self.blames
            .retain(|(id, ..)| editor.git_blame_of(*id).is_some());
    }
}

impl App {
    /// `g` in the graph `buffer`, if it was let go: reads it again, or says that its project is
    /// not trusted.
    pub(super) fn graph_again(&mut self, buffer: BufferId) {
        let gone = (self.gits.let_go.graphs.iter()).find(|(id, ..)| *id == buffer);
        let Some((_, project, shows)) = gone else {
            return;
        };
        let (project, shows) = (*project, shows.clone());
        if !self.editor.project_trusted(project) {
            return self.editor.message(graph::RESTRICTED);
        }
        self.show_graph(project, shows);
    }

    /// `g` in the annotation `buffer`, if it was let go, as [`App::graph_again`].
    pub(super) fn blame_again(&mut self, buffer: BufferId) {
        let gone = (self.gits.let_go.blames.iter()).find(|(id, ..)| *id == buffer);
        let Some((_, project, _)) = gone else {
            return;
        };
        let project = *project;
        if !self.editor.project_trusted(project) {
            return self.editor.message(blame::RESTRICTED);
        }
        if let Some(shown) = self.gits.let_go.take_blame(buffer) {
            self.annotated_again(buffer, project, shown);
        }
    }
}
