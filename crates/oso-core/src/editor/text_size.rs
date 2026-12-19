//! The size of the frame's text (ADR 0324): the configured one, and the one the person zoomed
//! to, kept beside it so that `text-scale-reset` goes back. The host loads the fonts at the
//! size in force; nothing here measures a cell.
//!
//! Must not depend on: the configuration or fonts; the host gives the configured size.

use super::Editor;

/// The sizes text takes, in tenths of a point: 8 to 32 points.
pub const TEXT_SIZES: std::ops::RangeInclusive<u16> = 80..=320;

/// The size text has until the host gives a configured one, in tenths of a point.
pub const TEXT_SIZE: u16 = 130;

/// The configured size of the frame's text and the one zoomed to, in tenths of a point.
#[derive(Debug, Clone, Copy)]
pub(super) struct TextSize {
    configured: u16,
    zoomed: Option<u16>,
}

impl Default for TextSize {
    fn default() -> Self {
        Self {
            configured: TEXT_SIZE,
            zoomed: None,
        }
    }
}

/// `size` within [`TEXT_SIZES`].
fn within(size: u16) -> u16 {
    size.clamp(*TEXT_SIZES.start(), *TEXT_SIZES.end())
}

impl Editor {
    /// The size the frame's text has, in tenths of a point: as zoomed to, else as configured.
    pub fn text_size(&self) -> u16 {
        self.text_size.zoomed.unwrap_or(self.text_size.configured)
    }

    /// The size zoomed to, if it is not the configured one, for a restart to carry.
    pub fn zoomed_text_size(&self) -> Option<u16> {
        self.text_size.zoomed
    }

    /// Takes `size` as the configured one. A new one replaces what was zoomed to, so that an
    /// edit of the setting shows; the one there was changes nothing.
    pub fn configure_text_size(&mut self, size: u16) {
        let size = within(size);
        if size != self.text_size.configured {
            self.text_size = TextSize {
                configured: size,
                zoomed: None,
            };
        }
    }

    /// Zooms to `size`, held within [`TEXT_SIZES`], or back to the configured size with `None`.
    /// Returns whether the text's size changed.
    pub fn zoom_text_to(&mut self, size: Option<u16>) -> bool {
        let before = self.text_size();
        let size = size.map(within);
        self.text_size.zoomed = size.filter(|&size| size != self.text_size.configured);
        self.text_size() != before
    }

    /// Zooms by `points`, larger or, if negative, smaller, held within [`TEXT_SIZES`]. Returns
    /// whether the text's size changed.
    pub fn zoom_text_by(&mut self, points: isize) -> bool {
        // No zoom goes further than the whole range, so these fit.
        let tenths = points.clamp(-100, 100) as i32 * 10;
        let size = (i32::from(self.text_size()) + tenths).max(0);
        self.zoom_text_to(u16::try_from(size).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_goes_by_points_and_back_to_the_configured_size() {
        let mut editor = Editor::default();
        assert_eq!((editor.text_size(), editor.zoomed_text_size()), (130, None));
        assert!(editor.zoom_text_by(2));
        assert_eq!(editor.zoomed_text_size(), Some(150));
        assert!(editor.zoom_text_by(-2));
        assert_eq!(
            editor.zoomed_text_size(),
            None,
            "back at the configured size"
        );
        editor.zoom_text_by(-1);
        assert!(editor.zoom_text_to(None));
        assert_eq!(editor.text_size(), 130);
        assert!(!editor.zoom_text_to(None));
        assert!(!editor.zoom_text_by(0));
    }

    #[test]
    fn a_zoom_stops_at_each_end_and_comes_back_from_it_at_once() {
        let mut editor = Editor::default();
        for (far, end, back) in [(isize::MAX, 320, 310), (isize::MIN, 80, 90)] {
            assert!(editor.zoom_text_by(far));
            assert_eq!(editor.text_size(), end);
            assert!(!editor.zoom_text_by(far.signum()));
            editor.zoom_text_by(-far.signum());
            assert_eq!(editor.text_size(), back);
        }
    }

    #[test]
    fn a_new_configured_size_replaces_the_zoom_and_the_same_one_keeps_it() {
        let mut editor = Editor::default();
        editor.zoom_text_by(3);
        editor.configure_text_size(130);
        assert_eq!(editor.text_size(), 160);
        editor.configure_text_size(155);
        assert_eq!((editor.text_size(), editor.zoomed_text_size()), (155, None));
        editor.configure_text_size(5);
        assert_eq!(editor.text_size(), 80);
    }
}
