//! Where each property of a buffer's indentation setting comes from (ADR 0115): the
//! EditorConfig files that apply to its file, over the file's own text (ADR 0392), over the
//! configuration's `[modes.<mode>]`, over the compiled-in default.
//!
//! Must not depend on: `buffer` or `editor`; the editor keeps what each buffer was given.

use super::{Settings, Style};
use crate::display_map::TabWidth;
use crate::editorconfig::{IndentSize, IndentStyle, Properties};

/// Where a property of an indentation setting came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The person, for this buffer (`set-indentation`, ADR 0392).
    Hand,
    /// An `.editorconfig` that applies to the file.
    EditorConfig,
    /// The file's own text (ADR 0392).
    Text,
    /// The configuration's `[modes.<mode>]`.
    Configuration,
    /// The compiled-in default.
    #[default]
    Default,
    /// The tab width the file was visited with, which a configuration or a name changed since
    /// would set otherwise: it applies at the next visit.
    Visited,
}

/// Where each property of an indentation setting came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Origins {
    pub indent_size: Origin,
    pub style: Origin,
    pub tab_width: Origin,
}

/// The setting `read` from a file's own text gives over `configured`, whose properties came from
/// `given`, under what EditorConfig's `properties` say: nothing where they give a size, or another
/// style than the text's, as its size goes with its style (ADR 0392).
pub(crate) fn with_text(
    configured: Settings,
    given: Origins,
    read: Option<Settings>,
    properties: &Properties,
) -> (Settings, Origins) {
    let agrees = |read: &Settings| {
        properties.indent_size().is_none()
            && properties.indent_style().is_none_or(|(style, _)| {
                matches!(
                    (style, read.style()),
                    (IndentStyle::Space, Style::Spaces) | (IndentStyle::Tab, Style::Tabs)
                )
            })
    };
    match read.filter(agrees) {
        Some(read) => (
            Settings {
                tab_width: configured.tab_width(),
                ..read
            },
            Origins {
                indent_size: Origin::Text,
                style: Origin::Text,
                ..given
            },
        ),
        None => (configured, given),
    }
}

/// The setting `properties`, from EditorConfig, give over `configured`, whose properties came
/// from `given`, for a buffer shown with tabs `shown` wide, with where each property came from.
/// The tab width is the one shown: one that EditorConfig or the configuration asks for
/// otherwise applies at the next visit, and is [`Origin::Visited`] until then. A level of
/// `indent_size = tab` is a tab as it is shown.
pub fn with_editorconfig(
    configured: Settings,
    given: Origins,
    properties: &Properties,
    shown: TabWidth,
) -> (Settings, Origins) {
    let mut origins = given;
    let style = match properties.indent_style() {
        Some((style, _)) => {
            origins.style = Origin::EditorConfig;
            match style {
                IndentStyle::Space => Style::Spaces,
                IndentStyle::Tab => Style::Tabs,
            }
        }
        None => configured.style(),
    };
    let wanted = match properties.tab_width() {
        Some((width, _)) => {
            origins.tab_width = Origin::EditorConfig;
            TabWidth::new(u32::from(width))
        }
        None => configured.tab_width(),
    };
    if wanted != shown {
        origins.tab_width = Origin::Visited;
    }
    let indent_size = match properties.indent_size() {
        Some((size, _)) => {
            origins.indent_size = Origin::EditorConfig;
            match size {
                IndentSize::Columns(columns) => u32::from(columns),
                IndentSize::Tab => shown.get(),
            }
        }
        None => u32::try_from(configured.indent_size()).unwrap_or(4),
    };
    // Every width here is from 1 to `Settings::MAX`; one shown wider keeps the configured
    // setting, as it must have been shown so.
    match Settings::new(indent_size, style, shown.get()) {
        Some(settings) => (settings, origins),
        None => (configured, given),
    }
}

#[cfg(test)]
mod tests;
