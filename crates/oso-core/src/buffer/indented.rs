//! How a buffer's lines are indented: its setting, where each property came from, and what its file's
//! EditorConfig (ADR 0115), its own text and the person (ADR 0392) gave it.
//!
//! Must not depend on: the editor, which decides the setting and gives it.

use super::Buffer;
use crate::editorconfig::Applied;
use crate::indent::{Origins, Settings};

impl Buffer {
    /// How its lines are indented, with the tab width it is shown with, which is the one
    /// tab width a buffer has (ADR 0115).
    pub fn indent_settings(&self) -> Settings {
        let (size, style) = (self.indent.indent_size(), self.indent.style());
        let width = self.tab_width().get();
        u32::try_from(size)
            .ok()
            .and_then(|size| Settings::new(size, style, width))
            .unwrap_or(self.indent)
    }

    /// Sets how deep a level of its indentation is and what it is made of. Its tab width
    /// stays the one it was loaded with, which the loader builds the display map with, so
    /// that no window's layout goes stale. The editor gives a buffer its setting with where
    /// each property came from (`Editor::set_mode_indents`); this leaves the origins as they
    /// were, for a test or a benchmark.
    pub fn set_indent_settings(&mut self, settings: Settings) {
        self.indent = settings;
    }

    /// Where each property of its indentation setting came from (ADR 0115).
    pub fn indent_origins(&self) -> Origins {
        self.indent_origins
    }

    pub(crate) fn set_indent_origins(&mut self, origins: Origins) {
        self.indent_origins = origins;
    }

    /// What the EditorConfig files read for its file give it, if any applied (ADR 0115).
    pub fn editorconfig(&self) -> Option<&Applied> {
        self.editorconfig.as_deref()
    }

    pub(crate) fn set_editorconfig(&mut self, applied: Option<Applied>) {
        self.editorconfig = applied.map(Box::new);
    }

    /// How it is indented by the person's word, if they set it (ADR 0392).
    pub(crate) fn indent_by_hand(&self) -> Option<Settings> {
        self.indent_by_hand
    }

    pub(crate) fn set_indent_by_hand(&mut self, given: Option<Settings>) {
        self.indent_by_hand = given;
    }

    /// How its file is written, as read from its text, if it was read and says (ADR 0392).
    pub(crate) fn indent_in_text(&self) -> Option<Settings> {
        self.indent_in_text
    }

    pub(crate) fn set_indent_in_text(&mut self, read: Option<Settings>) {
        self.indent_in_text = read;
    }
}
