//! The built-in themes, each by its name, its kind and its palette, before its colours are
//! resolved (ADR 0089, ADR 0376).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::faces::faces;
use super::fonts;
use super::palettes::{
    Name, alucard, amber, catppuccin_mocha, cyberdream, dark, dracula, dusk, everforest_dark_hard,
    flexoki_light, gruvbox_dark_hard, kanagawa_dragon, light, moonfly, oxocarbon, rose_pine,
    tokyo_night, vague,
};
use super::{Color, Kind, TERMINAL, TerminalPalette, TextGamma};
use crate::pane::Face;

/// A built-in theme as its constants say it, before its colours are resolved into linear ones:
/// what the host asks of a theme, which costs next to nothing.
pub struct Source {
    pub(super) name: &'static str,
    pub(super) kind: Kind,
    pub(super) palette: fn(Name) -> Color,
    pub(super) faces: fn(Face) -> (Name, Name),
    pub(super) text: TextGamma,
    pub(super) fonts: &'static [&'static str],
}

impl Source {
    /// What the theme is called, as `load-theme` offers it.
    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The font families it asks for its text, the first installed one to be used; none where
    /// it leaves the font to the settings (ADR 0376).
    pub fn fonts(&self) -> &'static [&'static str] {
        self.fonts
    }

    /// Its colours as a terminal's engine is given them (ADR 0120).
    pub fn terminal_palette(&self) -> TerminalPalette {
        let [foreground, background] = self.bytes(Face::Text);
        TerminalPalette {
            foreground,
            background,
            cursor: self.bytes(Face::Cursor)[1],
            ansi: TERMINAL.map(|face| self.bytes(face)[0]),
        }
    }

    /// A float's background, in sRGB bytes: what the list of pages' icons are measured against
    /// (ADR 0253, "Icons").
    pub fn float_background(&self) -> [u8; 3] {
        self.bytes(Face::Float)[1]
    }

    /// `face`'s foreground and background in sRGB bytes.
    fn bytes(&self, face: Face) -> [[u8; 3]; 2] {
        let (foreground, background) = (self.faces)(face);
        [foreground, background].map(|name| (self.palette)(name).bytes())
    }

    /// This theme, naming `fonts` for its text.
    const fn drawn_in(self, fonts: &'static [&'static str]) -> Self {
        Self { fonts, ..self }
    }
}

/// `name`'s theme, with text gamma off until its strength is picked beside the OS's text.
const fn source(name: &'static str, kind: Kind, palette: fn(Name) -> Color) -> Source {
    Source {
        name,
        kind,
        palette,
        faces,
        text: TextGamma { strength: 0.0 },
        fonts: &[],
    }
}

/// The built-in themes, the default first.
pub fn sources() -> &'static [Source] {
    &SOURCES
}

/// The built-in themes, the default first (ADR 0089).
const SOURCES: [Source; 17] = [
    source("dark", Kind::Dark, dark),
    source("light", Kind::Light, light),
    source("dusk", Kind::Dark, dusk),
    source("amber", Kind::Dark, amber).drawn_in(fonts::GO),
    source("dracula", Kind::Dark, dracula).drawn_in(fonts::JETBRAINS),
    source("alucard", Kind::Light, alucard).drawn_in(fonts::JETBRAINS),
    source("tokyo-night", Kind::Dark, tokyo_night).drawn_in(fonts::OPEN),
    source("catppuccin-mocha", Kind::Dark, catppuccin_mocha).drawn_in(fonts::JETBRAINS),
    source("kanagawa-dragon", Kind::Dark, kanagawa_dragon).drawn_in(fonts::GO),
    source("rose-pine", Kind::Dark, rose_pine).drawn_in(fonts::COMMIT),
    source("gruvbox-dark-hard", Kind::Dark, gruvbox_dark_hard).drawn_in(fonts::PENCIL),
    source("moonfly", Kind::Dark, moonfly).drawn_in(fonts::OPEN),
    source("oxocarbon", Kind::Dark, oxocarbon).drawn_in(fonts::OXO),
    source("vague", Kind::Dark, vague).drawn_in(fonts::OPEN),
    source("cyberdream", Kind::Dark, cyberdream).drawn_in(fonts::GEIST),
    source("flexoki-light", Kind::Light, flexoki_light).drawn_in(fonts::GO),
    source("everforest-dark-hard", Kind::Dark, everforest_dark_hard).drawn_in(fonts::BIZ),
];
