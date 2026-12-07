//! A search's match in a window's view of a PDF (ADR 0231, step 6b): where on its page a
//! search starts, the page a match is on shown, the least scroll that shows the match, the page
//! the window's picture is of, so that marks go only on that page, and the page it ended on
//! kept in the window's history.
//!
//! Must not depend on: the host, the viewer or the frame; the host's search says what it found.

use super::PdfView;

impl PdfView {
    /// Shows `page`, from 0, if another, from its top: a search found a match there. Its
    /// history is left as it is until the search ends.
    pub(in crate::app::images) fn show_found(&mut self, page: u32) {
        if page != self.page && self.pages.is_some_and(|pages| page < pages) {
            self.show_page(page);
            self.urgent = true;
        }
    }

    /// Scrolls its page the least that shows `area`, a part of the page as fractions of it
    /// before it is turned: left, top, right and bottom; where it is larger than the window,
    /// from its top left. Says whether it could: not before the page's size is read.
    pub(in crate::app::images) fn reveal(&mut self, area: [f32; 4]) -> bool {
        let (Some(_), Some((width, height))) = (self.size(self.page), self.bounds()) else {
            return false;
        };
        let [left, top, right, bottom] = turned_area(area, self.turns);
        let at = of;
        let (view_width, view_height) = self.area.0;
        let scrolled = self.scrolled();
        self.scroll = (
            least(scrolled.0, (at(left, width), at(right, width)), view_width),
            least(
                scrolled.1,
                (at(top, height), at(bottom, height)),
                view_height,
            ),
        );
        true
    }

    /// Where a search starts on its page: the point at its window's top left, or if `backward`
    /// its bottom right, as fractions of the page before it is turned.
    pub(in crate::app::images) fn corner(&self, backward: bool) -> (f32, f32) {
        let start = if backward { (1.0, 1.0) } else { (0.0, 0.0) };
        let Some((width, height)) = self.bounds().filter(|(w, h)| *w > 0 && *h > 0) else {
            return start;
        };
        let (x, y) = self.scrolled();
        let (x, y) = if backward {
            let (view_width, view_height) = self.area.0;
            (
                x.saturating_add(view_width).min(width),
                y.saturating_add(view_height).min(height),
            )
        } else {
            (x, y)
        };
        unturned((fraction(x, width), fraction(y, height)), self.turns)
    }

    /// The page its picture is of, from 0, once one is drawn.
    pub(in crate::app::images) fn picture_page(&self) -> Option<u32> {
        self.picture.as_ref()?;
        self.drawn.map(|(_, page)| page)
    }

    /// A search ended on the page it shows: that page goes in its history, after the one the
    /// search began on, so that `B` goes back there.
    pub(in crate::app::images) fn searched_to(&mut self) {
        self.history.push(self.page);
    }
}

/// `fraction` of `length`, within it, rounded.
fn of(fraction: f32, length: u32) -> u32 {
    let at = (f64::from(fraction.clamp(0.0, 1.0)) * f64::from(length)).round();
    // Within 0 and `length`, a `u32`, whole.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "within 0 and a u32, whole"
    )]
    let at = at as u32;
    at
}

/// `part` of `whole`, not 0, as a fraction.
fn fraction(part: u32, whole: u32) -> f32 {
    let fraction = f64::from(part) / f64::from(whole);
    // Within 0 and 1 for a part of a whole.
    #[expect(clippy::cast_possible_truncation, reason = "a fraction, within f32")]
    let fraction = fraction as f32;
    fraction
}

/// The point of a page shown turned `turns` quarters clockwise at `(x, y)`, as fractions, on
/// the page as it is before it is turned.
fn unturned((mut x, mut y): (f32, f32), turns: u8) -> (f32, f32) {
    // Each quarter turn, which took (u, v) to (1 - v, u), undone.
    for _ in 0..turns % 4 {
        (x, y) = (y, 1.0 - x);
    }
    (x, y)
}

/// The scroll along one side nearest `scroll` that shows `start..end` within `view`: from its
/// start where it is longer than the view.
fn least(scroll: u32, (start, end): (u32, u32), view: u32) -> u32 {
    if start < scroll || end.saturating_sub(start) > view {
        start
    } else if end > scroll.saturating_add(view) {
        end - view
    } else {
        scroll
    }
}

/// `area`, a part of a page as fractions of it, as it shows turned `turns` quarters clockwise.
fn turned_area([left, top, right, bottom]: [f32; 4], turns: u8) -> [f32; 4] {
    let turn = |(mut u, mut v): (f32, f32)| {
        // A quarter turn clockwise takes (u, v) to (1 - v, u), as the renderer turns a page.
        for _ in 0..turns % 4 {
            (u, v) = (1.0 - v, u);
        }
        (u, v)
    };
    let (a, b) = (turn((left, top)), turn((right, bottom)));
    [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
}

#[cfg(test)]
mod tests {
    use super::{least, turned_area, unturned};

    #[test]
    fn the_least_scroll_shows_the_match_from_its_start_where_it_is_longer() {
        // Shown already: no scroll.
        assert_eq!(least(100, (150, 180), 200), 100);
        // Before the view: from its start; past it: its end at the view's end.
        assert_eq!(least(100, (40, 60), 200), 40);
        assert_eq!(least(100, (350, 380), 200), 180);
        // Longer than the view: from its start.
        assert_eq!(least(0, (300, 900), 200), 300);
    }

    #[test]
    fn an_area_turns_as_the_page_does() {
        let area = [0.1, 0.2, 0.3, 0.5];
        assert_eq!(turned_area(area, 0), area);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(near(turned_area(area, 1), [0.5, 0.1, 0.8, 0.3]));
        assert!(near(turned_area(area, 2), [0.7, 0.5, 0.9, 0.8]));
        assert!(near(turned_area(area, 3), [0.2, 0.7, 0.5, 0.9]));
        assert!(near(turned_area(area, 4), area));
        // A point turned and back is where it was.
        for turns in 0..4 {
            let [x, y, ..] = turned_area([0.1, 0.2, 0.1, 0.2], turns);
            let (u, v) = unturned((x, y), turns);
            assert!((u - 0.1).abs() < 1e-6 && (v - 0.2).abs() < 1e-6, "{turns}");
        }
    }
}
