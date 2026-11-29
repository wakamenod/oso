//! The theme shown last as the app remembers it (ADR 0089, ADR 0108): its index among the
//! renderer's and the configuration's default theme then, handed to the theme file's writer
//! when either changes.
//!
//! Must not depend on: the GPU or the window; the writer's thread touches the file.

use super::{App, theme_file};

/// A theme shown, by its index among the renderer's, and the configuration's default theme
/// then (ADR 0108).
pub(super) struct ShownTheme {
    pub(super) index: usize,
    pub(super) default: String,
}

impl ShownTheme {
    /// The first theme, with `default` as the configured one.
    pub(super) fn first(default: &str) -> Self {
        Self {
            index: 0,
            default: default.to_owned(),
        }
    }
}

impl App {
    /// Hands the theme shown now, with the configuration's default theme, to the writer, if
    /// they are not those last remembered: a choice, or a theme the configuration set.
    pub(super) fn remember_theme(&mut self) {
        let index = self.editor.theme();
        let default = self.configuration.default_theme();
        let remembered = &self.remembered_theme;
        if (index, default) == (remembered.index, remembered.default.as_str()) {
            return;
        }
        self.remembered_theme = ShownTheme {
            index,
            default: default.to_owned(),
        };
        if let Some(name) = self.editor.theme_name() {
            self.theme_writer.remember(theme_file::Remembered {
                name: name.to_owned(),
                default: Some(default.to_owned()),
            });
        }
    }
}
