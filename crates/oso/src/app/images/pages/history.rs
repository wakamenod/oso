//! A window's history of the pages its view of a PDF showed (ADR 0231, step 5c-2), as pdf-tools'
//! `pdf-history-minor-mode` keeps it: the page shown first, then each page shown after a change,
//! newest first, with no page twice in a row; `B` and `N` walk it, and a page shown after a walk
//! back drops the pages ahead of it. It keeps at most [`MAX_HISTORY`] pages.
//!
//! Must not depend on: the host, the viewer or the frame; a history is a list of page numbers.

/// The most pages a history keeps; past it the oldest go.
const MAX_HISTORY: usize = 100;

/// A window's history of pages, from 0, the newest first.
#[derive(Default)]
pub(super) struct History {
    pages: Vec<u32>,
    /// Where in `pages` the page shown is.
    at: usize,
}

impl History {
    /// Starts it again at `page`, as a view that counted its pages does.
    pub(super) fn start(&mut self, page: u32) {
        self.pages = vec![page];
        self.at = 0;
    }

    /// `page` showed after a change: it goes first, after dropping the pages ahead of the one it
    /// was at, unless it is that one.
    pub(super) fn push(&mut self, page: u32) {
        if self.pages.get(self.at) == Some(&page) {
            return;
        }
        self.pages.drain(..self.at.min(self.pages.len()));
        self.at = 0;
        self.pages.insert(0, page);
        self.pages.truncate(MAX_HISTORY);
    }

    /// The page `steps` back from the one it is at, forward if negative, within its ends, now
    /// the one it is at; or what pdf-tools says past the end it goes towards.
    pub(super) fn back(&mut self, steps: i64) -> Result<Option<u32>, &'static str> {
        let Some(last) = self.pages.len().checked_sub(1) else {
            return Ok(None);
        };
        if steps > 0 && self.at == last {
            return Err("End of history");
        }
        if steps < 0 && self.at == 0 {
            return Err("Beginning of history");
        }
        let at = i64::try_from(self.at)
            .unwrap_or(i64::MAX)
            .saturating_add(steps);
        let last_at = i64::try_from(last).unwrap_or(i64::MAX);
        self.at = usize::try_from(at.clamp(0, last_at)).unwrap_or(0);
        Ok(self.pages.get(self.at).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::{History, MAX_HISTORY};

    #[test]
    fn it_walks_back_and_forward_and_says_so_past_its_ends() {
        let mut history = History::default();
        history.start(0);
        history.push(4);
        history.push(4);
        history.push(9);
        assert_eq!(history.pages, [9, 4, 0], "no page twice in a row");
        assert_eq!(history.back(-1), Err("Beginning of history"));
        assert_eq!(history.back(1), Ok(Some(4)));
        assert_eq!(history.back(5), Ok(Some(0)), "within its ends");
        assert_eq!(history.back(1), Err("End of history"));
        assert_eq!(history.back(-2), Ok(Some(9)));
    }

    #[test]
    fn a_page_shown_after_a_walk_back_drops_the_pages_ahead() {
        let mut history = History::default();
        history.start(0);
        history.push(4);
        history.push(9);
        history.back(1).unwrap();
        // The walk's own page, shown again, changes nothing.
        history.push(4);
        assert_eq!(history.pages, [9, 4, 0]);
        history.push(2);
        assert_eq!(history.pages, [2, 4, 0]);
        assert_eq!(history.back(-1), Err("Beginning of history"));
    }

    #[test]
    fn it_keeps_the_newest_hundred_and_an_empty_one_goes_nowhere() {
        let mut history = History::default();
        assert_eq!(history.back(1), Ok(None));
        history.start(0);
        for page in 1..=200 {
            history.push(page);
        }
        assert_eq!(history.pages.len(), MAX_HISTORY);
        assert_eq!(history.pages.first(), Some(&200));
    }
}
