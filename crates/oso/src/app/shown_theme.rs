//! The theme shown last as the app remembers it (ADR 0089, ADR 0108): its index among the
//! renderer's and the configuration's default theme then, handed to the theme file's writer
//! when either changes, and the theme the file remembered, drawn in once its read is done.
//!
//! Must not depend on: the GPU or the window; the writer's thread touches the file.

use oso_core::editor::Editor;
use oso_render::theme::{Kind, themes};

use super::{App, ThemeRead, theme_file};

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

/// Whether the theme `editor` is drawn in now is a dark one (ADR 0329).
pub(super) fn is_dark(editor: &Editor) -> bool {
    let themes = themes();
    let drawn = themes.get(editor.drawn_theme());
    drawn.is_none_or(|theme| theme.kind() == Kind::Dark)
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

    /// Draws in the theme remembered from before, if its read is done and nothing has been
    /// chosen since, and takes the configuration's default theme then as the one in force, for
    /// the file's to be compared with (ADR 0108). A name this build has no theme of leaves the
    /// default.
    pub(super) fn take_remembered_theme(&mut self) {
        let Some(remembered) = self.theme_read.take().and_then(ThemeRead::take) else {
            return;
        };
        if self.editor.theme() != self.remembered_theme.index {
            return;
        }
        let name = &remembered.name;
        match self.themes.iter().position(|&(theme, _)| theme == name) {
            Some(index) => {
                self.editor.set_themes(self.themes.clone(), index);
                // A file of one line was written before the configuration set the theme.
                if let Some(default) = remembered.default {
                    self.configuration.set_default_theme(default);
                }
                let default = self.configuration.default_theme().to_owned();
                self.remembered_theme = ShownTheme { index, default };
            }
            None => log::warn!("no theme named {name}, as remembered; drawing the default"),
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;

    use super::*;

    #[test]
    fn a_theme_is_dark_by_its_kind_not_its_name() {
        let names = super::super::configuration::theme_names(&themes());
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        let drawn: Vec<_> = (0..names.len())
            .map(|index| {
                editor.set_themes(names.clone(), index);
                (names[index].0, is_dark(&editor))
            })
            .collect();
        assert_eq!(
            drawn[..3],
            [("dark", true), ("light", false), ("dusk", true)]
        );
        assert!(drawn.contains(&("alucard", false)));
    }
}
