//! Which files a review shows (ADR 0122, steps 6b and 6c): those every word of its filter
//! matches, and no `!` word does, by the path, the path before a rename, or a comment's text,
//! and that the person did not hide by hand; and what the title then says of the files hidden.
//!
//! Must not depend on: `app`, the editor or the review's own thread; the view is told the
//! filter, and only lays out the files it shows.
//!
//! - A file's comments are matched only once its reading is known and not withheld: a file
//!   that may hold secrets, one not read yet and one gone are matched by their paths alone,
//!   so that whether one hides never tells of words the review does not show.
//! - Each file keeps its verdict, and what it was judged by: a text built judges again only
//!   the files whose comments, rename or reading changed, or all once the filter changed.
//! - Hidden files keep everything the view holds of them, and come back as the filter goes or
//!   the person shows them again.
//! - A file hidden by hand is left out of the review, and listed in the files pane, dimmed, so
//!   that it can be shown again; one the filter hides is left out of both.

use oso_core::review::{Comment, Filter, Hidden};

use super::State;
use super::cards::Cards;

/// The filter, how many times it changed, the files hidden by hand, and how many files each
/// hides in the text built last.
#[derive(Default)]
pub(super) struct Filtering {
    filter: Option<Filter>,
    generation: u64,
    /// The files the filter hides, those hidden by hand aside.
    hidden: usize,
    by_hand: Hidden,
    /// The files of the review hidden by hand.
    hand: usize,
}

impl Filtering {
    /// Whether the filter hides the file whose verdict is `judged`: the files pane leaves it
    /// out.
    pub(super) fn filters(&self, judged: &Judged) -> bool {
        self.filter.is_some() && judged.hidden
    }

    /// Whether the person hid the file at `path` by hand: the files pane dims its row.
    pub(super) fn by_hand(&self, path: &[u8]) -> bool {
        self.by_hand.contains(path)
    }

    /// Whether the review leaves out the file at `path`, whose verdict is `judged`: the filter
    /// hides it, or the person did. O(log of the files hidden by hand).
    pub(super) fn leaves_out(&self, path: &[u8], judged: &Judged) -> bool {
        self.filters(judged) || self.by_hand(path)
    }
}

/// A file's verdict under the filter, with what it was judged by.
#[derive(Default)]
pub(super) struct Judged {
    /// The filter's generation it was judged under; 0 for never.
    generation: u64,
    /// The comments it was judged by, held so that their texts are compared by address, which
    /// a held text keeps; none when they were not matched.
    comments: Vec<Comment>,
    by_comments: bool,
    old: Option<Box<[u8]>>,
    hidden: bool,
}

impl Judged {
    /// Whether this verdict was judged by what is the file's now. O(its comments), by address.
    fn holds(&self, generation: u64, old: Option<&[u8]>, by: Option<&[Comment]>) -> bool {
        let same_comments = match by {
            None => !self.by_comments,
            Some(comments) => {
                self.by_comments
                    && comments.len() == self.comments.len()
                    && (comments.iter().zip(&self.comments))
                        .all(|(now, then)| std::ptr::eq(now.text(), then.text()))
            }
        };
        self.generation == generation && self.old.as_deref() == old && same_comments
    }
}

/// Judges the file at `path` again unless its verdict holds; whether it is hidden.
fn judge(
    judged: &mut Judged,
    (filter, generation): (&Filter, u64),
    path: &[u8],
    old: Option<&[u8]>,
    by: Option<&Cards>,
) -> bool {
    let comments = by.map(|cards| cards.comments.as_slice());
    if judged.holds(generation, old, comments) {
        return judged.hidden;
    }
    let old_text = old.map(String::from_utf8_lossy);
    // The path before a rename is one more text each word may match.
    let texts: Vec<&str> = (old_text.as_deref().into_iter())
        .chain(comments.into_iter().flatten().map(Comment::text))
        .collect();
    *judged = Judged {
        generation,
        comments: comments.map(<[Comment]>::to_vec).unwrap_or_default(),
        by_comments: comments.is_some(),
        old: old.map(Box::from),
        hidden: !filter.matches(path, &texts),
    };
    judged.hidden
}

impl State {
    /// Shows only the files `filter` matches from the next text on, or every file with `None`.
    pub(super) fn filter(&mut self, filter: Option<Filter>) {
        if self.filtering.filter != filter {
            self.filtering.filter = filter;
            self.filtering.generation += 1;
            self.dirty = true;
        }
    }

    /// Hides the files `hidden` names from the next text on, besides what the filter hides,
    /// and shows every other file again.
    pub(super) fn hide(&mut self, hidden: Hidden) {
        if self.filtering.by_hand != hidden {
            self.filtering.by_hand = hidden;
            self.dirty = true;
        }
    }

    /// Judges which files the filter hides, before a text is built: again only those whose
    /// verdict no longer holds; and counts the files hidden by hand.
    pub(super) fn refilter(&mut self) {
        let filter = self.filtering.filter.clone();
        let by = filter
            .as_ref()
            .map(|filter| (filter, self.filtering.generation));
        let by_hand = &self.filtering.by_hand;
        let (mut hidden, mut hand) = (0, 0);
        for (path, file) in &mut self.files {
            let manual = by_hand.contains(path);
            hand += usize::from(manual);
            let Some(by) = by else {
                continue;
            };
            let read = file.reading.is_some() || file.pending.is_some();
            let cards = (read && !file.withheld()).then_some(&file.cards);
            let old = file.entry.old_path.as_deref();
            hidden += usize::from(judge(&mut file.judged, by, path, old, cards) && !manual);
        }
        for (path, gone) in &mut self.gone {
            let manual = by_hand.contains(path);
            hand += usize::from(manual);
            if let Some(by) = by {
                hidden += usize::from(judge(&mut gone.judged, by, path, None, None) && !manual);
            }
        }
        self.filtering.hidden = hidden;
        self.filtering.hand = hand;
    }

    /// What the title says of the files hidden: how many of them the filter hides, with its
    /// words, each once and one space apart, so that none stands out of sight, and how many
    /// the person hid by hand. Each file counts once, a file hidden by hand as such.
    pub(super) fn filter_note(&self) -> Option<String> {
        let all = self.order.len() + self.gone.len();
        let (hidden, hand) = (self.filtering.hidden, self.filtering.hand);
        let Some(filter) = self.filtering.filter.as_ref() else {
            return (hand > 0).then(|| {
                format!(
                    "{hand} of {all} files hidden by hand \u{b7} h in the files pane shows them"
                )
            });
        };
        let words: Vec<&str> = filter.text().split_whitespace().collect();
        let quoted = crate::review::one_line(&words.join(" "), MAX_QUOTED);
        Some(if hand == 0 {
            format!("{hidden} of {all} files hidden by \"{quoted}\" \u{b7} / to change")
        } else {
            format!(
                "{} of {all} files hidden: {hidden} by \"{quoted}\", {hand} by hand \u{b7} / to change",
                hidden + hand
            )
        })
    }

    /// What the files pane's title says: the filter's note while there is a filter, else how
    /// many files there are and, while any is, how many are hidden by hand.
    pub(super) fn files_title(&self) -> String {
        let all = self.order.len() + self.gone.len();
        match self.filtering.filter {
            Some(_) => self.filter_note().unwrap_or_default(),
            None if self.filtering.hand > 0 => format!(
                "{all} files \u{b7} {} hidden \u{b7} / to filter",
                self.filtering.hand
            ),
            None => format!("{all} files \u{b7} / to filter"),
        }
    }
}

/// The most characters of the filter's words the title quotes.
const MAX_QUOTED: usize = 40;
