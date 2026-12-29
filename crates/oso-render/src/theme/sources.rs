//! The built-in themes, each by its name, its kind and its palette, before its colours are
//! resolved (ADR 0089, ADR 0376).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::faces::faces;
use super::palettes::{
    Name, alucard, amber, catppuccin_mocha, cyberdream, dark, dracula, dusk, everforest_dark_hard,
    flexoki_light, gruvbox_dark_hard, kanagawa_dragon, light, moonfly, oxocarbon, rose_pine,
    tokyo_night, vague,
};
use super::{Color, Kind, TextGamma};
use crate::pane::Face;

/// What a theme is made of, before it is resolved into linear colours.
pub(crate) struct Source {
    pub(super) name: &'static str,
    pub(super) kind: Kind,
    pub(super) palette: fn(Name) -> Color,
    pub(super) faces: fn(Face) -> (Name, Name),
    pub(super) text: TextGamma,
}

/// `name`'s theme, with text gamma off until its strength is picked beside the OS's text.
const fn source(name: &'static str, kind: Kind, palette: fn(Name) -> Color) -> Source {
    Source {
        name,
        kind,
        palette,
        faces,
        text: TextGamma { strength: 0.0 },
    }
}

/// The built-in themes, the default first (ADR 0089).
pub(super) const SOURCES: [Source; 17] = [
    source("dark", Kind::Dark, dark),
    source("light", Kind::Light, light),
    source("dusk", Kind::Dark, dusk),
    source("amber", Kind::Dark, amber),
    source("dracula", Kind::Dark, dracula),
    source("alucard", Kind::Light, alucard),
    source("tokyo-night", Kind::Dark, tokyo_night),
    source("catppuccin-mocha", Kind::Dark, catppuccin_mocha),
    source("kanagawa-dragon", Kind::Dark, kanagawa_dragon),
    source("rose-pine", Kind::Dark, rose_pine),
    source("gruvbox-dark-hard", Kind::Dark, gruvbox_dark_hard),
    source("moonfly", Kind::Dark, moonfly),
    source("oxocarbon", Kind::Dark, oxocarbon),
    source("vague", Kind::Dark, vague),
    source("cyberdream", Kind::Dark, cyberdream),
    source("flexoki-light", Kind::Light, flexoki_light),
    source("everforest-dark-hard", Kind::Dark, everforest_dark_hard),
];
