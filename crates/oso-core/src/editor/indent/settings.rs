//! Each buffer's indentation setting (ADR 0115): its mode's, as the configuration gives it,
//! under what its file's own text says (ADR 0392) and what the EditorConfig files read for it give,
//! with where each property came from; and the files whose EditorConfig the host should read again after `C-x C-w`.
//!
//! Must not depend on: `command` or `keymap`; the host and the commands call this.

use super::super::{Editor, ProjectRequest};
use super::by_hand;
use super::from_text::Readings;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::editorconfig::{Applied, Properties};
use crate::indent::{self, Origin, Origins, Settings, Style};

/// Each mode's indentation, as the configuration gives it, and where each property came from.
pub(in crate::editor) type ModeIndents = [(Mode, Settings, Origins); 47];

/// What the editor keeps of how buffers are indented.
pub(in crate::editor) struct Indents {
    /// Each mode's, as the configuration gives it.
    modes: ModeIndents,
    /// The readings of files' own text under way (ADR 0392).
    pub(super) readings: Readings,
}

impl Default for Indents {
    fn default() -> Self {
        Self {
            modes: compiled_mode_indents(),
            readings: Readings::default(),
        }
    }
}

/// The modes with an indentation of their own, in the configuration's order.
#[cfg(test)]
pub(in crate::editor) fn compiled_modes() -> [Mode; 47] {
    compiled_mode_indents().map(|(mode, ..)| mode)
}

/// Each mode's compiled-in indentation, before the configuration gives one.
pub(in crate::editor) fn compiled_mode_indents() -> ModeIndents {
    [
        Mode::Rust,
        Mode::Markdown,
        Mode::Toml,
        Mode::Go,
        Mode::TypeScript,
        Mode::Tsx,
        Mode::JavaScript,
        Mode::Html,
        Mode::Xml,
        Mode::Vue,
        Mode::Php,
        Mode::Blade,
        Mode::Css,
        Mode::Json,
        Mode::Yaml,
        Mode::C,
        Mode::Cpp,
        Mode::Ruby,
        Mode::Bash,
        Mode::Dart,
        Mode::Python,
        Mode::Java,
        Mode::CSharp,
        Mode::Kotlin,
        Mode::Groovy,
        Mode::ObjectiveC,
        Mode::Haskell,
        Mode::LiterateHaskell,
        Mode::Ocaml,
        Mode::Cabal,
        Mode::Dune,
        Mode::Opam,
        Mode::Dotenv,
        Mode::Scss,
        Mode::Terraform,
        Mode::Graphql,
        Mode::Perl,
        Mode::Ocamllex,
        Mode::Menhir,
        Mode::Makefile,
        Mode::Dockerfile,
        Mode::Just,
        Mode::Sql,
        Mode::Csv,
        Mode::Latex,
        Mode::Swift,
        Mode::Fundamental,
    ]
    .map(|mode| (mode, mode.default_indent(), Origins::default()))
}

impl Editor {
    /// Sets each mode's indentation, as the configuration gives it, with where each property
    /// came from, and gives every buffer of the person's its mode's indent size and style under
    /// what EditorConfig gives it. A buffer's tab width stays the one it was visited with,
    /// which its display map is built with.
    pub fn set_mode_indents(&mut self, indents: [(Mode, Settings, Origins); 47]) {
        self.indents.modes = indents;
        let ids: Vec<BufferId> = self.buffers().map(|(id, _)| id).collect();
        for id in ids {
            self.give_mode_indent(id);
        }
    }

    /// The indentation of `mode`: the configuration's, or its default ([`Mode::default_indent`]).
    pub fn mode_indent(&self, mode: Mode) -> Settings {
        self.configured_indent(mode).0
    }

    /// The indentation of `mode`, with where each property came from.
    fn configured_indent(&self, mode: Mode) -> (Settings, Origins) {
        self.indents
            .modes
            .iter()
            .find(|(known, ..)| *known == mode)
            .map_or_else(
                || (mode.default_indent(), Origins::default()),
                |&(_, settings, origins)| (settings, origins),
            )
    }

    /// Sets what the EditorConfig files read for `id`'s file give it, and gives it its mode's
    /// indentation under that (ADR 0115).
    pub fn set_editorconfig(&mut self, id: BufferId, applied: Option<Applied>) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_editorconfig(applied);
        }
        self.give_mode_indent(id);
    }

    /// Gives the buffer `id` its mode's indent size and style, under what EditorConfig gives
    /// it, unless it is internal: as a visit, a mode command, a new name that changes its mode
    /// and a configuration's change do. Its tab width stays the one it is shown with; one
    /// that differs applies at the next visit.
    pub(crate) fn give_mode_indent(&mut self, id: BufferId) {
        let Some(buffer) = self.buffer(id).filter(|b| !b.is_internal()) else {
            return;
        };
        let (mut settings, mut origins) = self.indent_of(buffer, buffer.indent_in_text());
        // The person's word goes over all of it, but for the tab width, which it does not name, and
        // in a mode set since that cannot have it.
        if let Some(given) = by_hand::allowed(buffer) {
            settings = given;
            origins.indent_size = Origin::Hand;
            origins.style = Origin::Hand;
        }
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_indent_settings(settings);
            buffer.set_indent_origins(origins);
        }
    }

    /// The indentation of `buffer`, with where each property came from, if its text says `read` and
    /// the person nothing.
    pub(super) fn indent_of(&self, buffer: &Buffer, read: Option<Settings>) -> (Settings, Origins) {
        let (configured, given) = self.configured_indent(buffer.mode());
        let none = Properties::default();
        let properties = buffer.editorconfig().map_or(&none, Applied::properties);
        let (configured, given) = indent::with_text(configured, given, read, properties);
        let (mut settings, mut origins) =
            indent::with_editorconfig(configured, given, properties, buffer.tab_width());
        // YAML is indented with spaces whatever the setting says (ADR 0164): the style is the
        // mode's own then, not what asked for tabs.
        if buffer.mode().spaces_only() && settings.style() == Style::Tabs {
            let size = u32::try_from(settings.indent_size()).unwrap_or(2);
            settings =
                Settings::new(size, Style::Spaces, settings.tab_width().get()).unwrap_or(settings);
            origins.style = Origin::Default;
        }
        // A buffer that visits no file is shown with the default.
        if origins.tab_width == Origin::Visited && buffer.path().is_none() {
            origins.tab_width = Origin::Default;
        }
        (settings, origins)
    }

    /// Sets the mode of the buffer `id`, and gives it the mode's indentation under what
    /// EditorConfig gave it; Org mode folds it as Org opens a buffer, as Emacs's `org-mode`
    /// does (ADR 0228). Returns false if its mode cannot change, as an internal buffer's.
    pub fn set_buffer_mode(&mut self, id: BufferId, mode: Mode) -> bool {
        let set = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.set_mode(mode));
        if set {
            self.indent_by_new_mode(id);
            self.org_opened(id);
        }
        set
    }

    /// Gives `id`, whose mode changed, that mode's indentation, and has its text read again by its
    /// rules: what the ones before found in it does not hold.
    pub(in crate::editor) fn indent_by_new_mode(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_indent_in_text(None);
        }
        self.give_mode_indent(id);
        self.read_indent(id);
    }

    /// Gives `id`, if it is still Fundamental or has its name's mode, the mode its file gives it by its text
    /// ([`Buffer::file_mode`]), with that mode's indentation, as a load's end and a write under
    /// a new name do (ADR 0192). The tab width stays the one it is shown with, as when a mode is
    /// set by hand. Returns whether the mode changed.
    pub(crate) fn take_file_mode(&mut self, id: BufferId) -> bool {
        let Some(buffer) = self.buffer(id) else {
            return false;
        };
        let mode = buffer.file_mode();
        // Its name's mode is no choice of the person's: the text of a `.m` may say another.
        let by_name = buffer.path().map(Mode::for_path);
        (buffer.mode() == Mode::Fundamental || by_name == Some(buffer.mode()))
            && mode != buffer.mode()
            && self.set_buffer_mode(id, mode)
    }

    /// Asks the host to read the EditorConfig of `id`'s file again, as `C-x C-w` named it, or
    /// as a buffer carried over a dev restart needs, once where its path leads is known.
    pub fn request_editorconfig(&mut self, id: BufferId) {
        let internal = self.buffer(id).is_none_or(Buffer::is_internal);
        if let Some(request) = self.file_request(id).filter(|_| !internal) {
            super::super::projects::ask(&mut self.editorconfig_requests, request);
        }
    }

    /// The files whose EditorConfig the host should read again, the oldest first. What it
    /// reads comes back through [`Editor::editorconfig_read`].
    pub fn take_editorconfig_requests(&mut self) -> Vec<ProjectRequest> {
        std::mem::take(&mut self.editorconfig_requests)
    }

    /// The host read `applied` for `request`'s file. It applies only if the buffer's path still
    /// leads where it did when asked, as a project's answer does. Returns whether it applied.
    pub fn editorconfig_read(
        &mut self,
        request: &ProjectRequest,
        applied: Option<Applied>,
    ) -> bool {
        let current = self
            .buffer(request.buffer)
            .and_then(Buffer::baseline)
            .is_some_and(|baseline| baseline.location == request.location);
        if current {
            self.set_editorconfig(request.buffer, applied);
            self.read_indent_unless_read(request.buffer);
        }
        current
    }
}

#[cfg(test)]
mod tests;
