//! The themes the renderer has drawn in, each made once, when it is set (ADR 0089).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::{Theme, sources};

/// The theme drawn in, and every theme made so far. The renderer keeps it: there is no global
/// state (ADR 0038).
pub(crate) struct Made {
    drawn: Theme,
    kept: Vec<Theme>,
}

impl Made {
    /// The default theme, drawn in. No other is made.
    pub(crate) fn first() -> Self {
        let drawn = Theme::resolve(&sources()[0]);
        Self {
            drawn,
            kept: vec![drawn],
        }
    }

    /// The theme drawn in.
    pub(crate) fn drawn(&self) -> &Theme {
        &self.drawn
    }

    /// Makes the theme called `name` and keeps it, unless it was made before. `None` if there is
    /// no theme of that name.
    pub(crate) fn make(&mut self, name: &str) -> Option<Theme> {
        if let Some(kept) = self.kept.iter().find(|theme| theme.name() == name) {
            return Some(*kept);
        }
        let source = sources().iter().find(|source| source.name() == name)?;
        let theme = Theme::resolve(source);
        self.kept.push(theme);
        Some(theme)
    }

    /// Draws in the theme called `name`: whether that is another than the one drawn in. The host
    /// has it made before the frame. One that was not is made here, so that a frame never draws in
    /// another theme's colours. `None` if there is no theme of that name, and nothing changes.
    pub(crate) fn draw_in(&mut self, name: &str) -> Option<bool> {
        if self.drawn.name() == name {
            return Some(false);
        }
        self.drawn = self.make(name)?;
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::themes;
    use super::*;

    fn kept(made: &Made) -> Vec<&'static str> {
        made.kept.iter().map(Theme::name).collect()
    }

    #[test]
    fn a_theme_is_made_when_it_is_first_wanted_and_only_once() {
        let mut made = Made::first();
        assert_eq!(kept(&made), ["dark"]);
        assert_eq!(made.make("dusk").map(|theme| theme.name()), Some("dusk"));
        assert_eq!(made.drawn().name(), "dark", "made, not drawn in");
        assert_eq!(made.draw_in("dusk"), Some(true));
        assert_eq!(made.draw_in("dusk"), Some(false));
        assert_eq!(made.draw_in("dark"), Some(true));
        assert_eq!(kept(&made), ["dark", "dusk"]);
    }

    #[test]
    fn an_unknown_theme_changes_nothing() {
        let mut made = Made::first();
        assert!(made.make("no such theme").is_none());
        assert_eq!(made.draw_in("no such theme"), None);
        assert_eq!(made.drawn().name(), "dark");
        assert_eq!(kept(&made), ["dark"]);
    }

    #[test]
    fn a_theme_that_was_not_made_before_is_made_when_it_is_drawn_in() {
        let mut made = Made::first();
        for theme in themes() {
            assert!(made.draw_in(theme.name()).is_some());
            assert_eq!(*made.drawn(), theme);
        }
    }
}
