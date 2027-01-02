//! What a load gives its buffer of its indentation: what EditorConfig gave the file, with the tab
//! width it is shown with (ADR 0115), and once the whole text is in, the reading of it (ADR 0392).
//!
//! Must not depend on: key presses or how a frame is drawn, or the disk: the loader read the files.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use crate::app::App;
use crate::loader::{self, LoadError, LoadUpdate};

/// What a load's update gives its buffer of its indentation (ADR 0115).
pub(super) enum Indentation {
    /// What EditorConfig gave the file, which is shown with its tab width now.
    Shown(loader::EditorConfigFound),
    /// A new file, with what EditorConfig gave where it will be, if it was read.
    NewFile(Option<loader::EditorConfigFound>),
}

/// Shows `id`, a new file with no text, with the tab width a visit builds its display map with,
/// EditorConfig's or its mode's configured one, and gives it what EditorConfig gave (ADR 0115).
/// An empty display map costs nothing to build.
pub(super) fn show_new_file(
    editor: &mut Editor,
    id: BufferId,
    found: Option<loader::EditorConfigFound>,
) {
    let Some(buffer) = editor.buffer(id) else {
        return;
    };
    let configured = editor.mode_indent(buffer.mode());
    let tab_width = found
        .as_ref()
        .map_or(configured.tab_width(), |found| found.tab_width(configured));
    if let Some(buffer) = editor.buffer_mut(id)
        && buffer.text().is_empty()
        && buffer.tab_width() != tab_width
    {
        buffer.apply_load(oso_core::load::decode_all(b"", tab_width));
        editor.loaded(id);
    }
    let applied = found.and_then(|found| found.applied);
    editor.set_editorconfig(id, applied);
}

impl App {
    /// What the update of the load at `index` gives its buffer of its indentation, if it shows
    /// the file with the tab width the display map was built with, or makes it a new file
    /// (ADR 0115); and whether its whole text is in then, and judged.
    pub(super) fn indentation_for(
        &mut self,
        index: usize,
        update: &LoadUpdate,
    ) -> (Option<Indentation>, bool) {
        let whole = match update {
            LoadUpdate::Snapshot(snapshot) => snapshot.done(),
            LoadUpdate::Judged => true,
            _ => false,
        };
        let given = match update {
            LoadUpdate::Snapshot(_) => self.loads[index]
                .editorconfig
                .take()
                .map(Indentation::Shown),
            LoadUpdate::Failed(LoadError::NotFound) => {
                Some(Indentation::NewFile(self.loads[index].editorconfig.take()))
            }
            _ => None,
        };
        (given, whole)
    }

    /// Gives `id` its indentation, once the update that shows it is in, and if its text is `whole`
    /// now has it read from that (ADR 0392).
    pub(super) fn give_indentation(
        &mut self,
        id: BufferId,
        (given, whole): (Option<Indentation>, bool),
    ) {
        match given {
            Some(Indentation::Shown(found)) => self.editor.set_editorconfig(id, found.applied),
            Some(Indentation::NewFile(found)) => show_new_file(&mut self.editor, id, found),
            None => {}
        }
        if whole {
            self.read_indent(id);
        }
    }
}
