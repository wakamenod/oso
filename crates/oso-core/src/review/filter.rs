//! A review's filter (ADR 0122, "The views", steps 6b and 6c): the words a person typed after
//! `/`, each of which a file must match, by its path or by one of its comments' texts, and
//! those after a `!`, none of which it may; and the files the person hid by hand.
//!
//! Must not depend on: `editor`, `buffer` or anything outside the review, or I/O. The view
//! thread asks which files it shows, and the host what the title and the send echo say.
//!
//! - Words are separated by white space; every word must match the file (Q-C), and no word
//!   after a `!` may: `!test` leaves out the files it matches. A bare `!` is no word, and a
//!   `!` has no escape.
//! - Smart case: a word with an upper-case letter matches as typed; any other matches whatever
//!   the case, as isearch does.
//! - A path is matched as its bytes, a word as UTF-8: an invalid byte matches no word.
//! - Each word is a literal `regex` (ADR 0076's crate) built once, so matching folds and
//!   allocates nothing, in time linear in the path and the comments; at most [`MAX_WORDS`]
//!   words are kept.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use regex::bytes::{Regex, RegexBuilder};

/// The most bytes of text a filter keeps: a longer one is cut at a character's end.
const MAX_FILTER_BYTES: usize = 1024;

/// The most words a filter matches by: those after are left out, so that building one costs
/// at most this many small regexes.
const MAX_WORDS: usize = 32;

/// What a review shows of its files: those every word matches and no `!` word does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    text: Box<str>,
    /// Each word, as a literal matched as typed or whatever the case.
    words: Box<[Regex]>,
    /// Each word after a `!`, the same way.
    out: Box<[Regex]>,
}

/// Two filters are the same when their texts are: the words follow from the text.
impl PartialEq for Inner {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Inner {}

impl Filter {
    /// The filter `text` says, cut at [`MAX_FILTER_BYTES`], then trimmed; `None` when it holds
    /// no word, which shows every file.
    pub fn new(text: &str) -> Option<Filter> {
        let mut end = text.len().min(MAX_FILTER_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let text = text[..end].trim();
        let (mut words, mut out) = (Vec::new(), Vec::new());
        // A bare `!` is no word, and counts toward none.
        let typed = (text.split_whitespace()).filter(|word| *word != "!");
        for word in typed.take(MAX_WORDS) {
            let (kind, literal) = match word.strip_prefix('!') {
                Some(literal) => (&mut out, literal),
                None => (&mut words, word),
            };
            let folded = !literal.chars().any(char::is_uppercase);
            if let Ok(regex) = RegexBuilder::new(&regex::escape(literal))
                .case_insensitive(folded)
                .build()
            {
                kind.push(regex);
            }
        }
        (!(words.is_empty() && out.is_empty())).then(|| Filter {
            inner: Arc::new(Inner {
                text: text.into(),
                words: words.into(),
                out: out.into(),
            }),
        })
    }

    /// The text as typed, trimmed: what the prompt is filled with and the title quotes.
    pub fn text(&self) -> &str {
        &self.inner.text
    }

    /// Whether every word matches the file at `path`, by the path or by one of `comments`, and
    /// no word after a `!` does. Costs a pass over the path and the comments a word,
    /// allocating nothing.
    pub fn matches(&self, path: &[u8], comments: &[&str]) -> bool {
        let found = |word: &Regex| {
            word.is_match(path)
                || comments
                    .iter()
                    .any(|comment| word.is_match(comment.as_bytes()))
        };
        self.inner.words.iter().all(found) && !self.inner.out.iter().any(found)
    }

    /// Where the words a file must match are in `text`, in bytes, word after word: they may
    /// overlap. What a list draws as found.
    pub fn found<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        (self.inner.words.iter()).flat_map(|word| {
            (word.find_iter(text.as_bytes()))
                .filter(|found| !found.is_empty())
                .map(|found| found.range())
        })
    }
}

/// The most files a review hides by hand.
const MAX_HIDDEN: usize = 4096;

/// The most bytes of the paths of the files a review hides by hand.
const MAX_HIDDEN_BYTES: usize = 256 * 1024;

/// The files a person hid from a review by hand (step 6c), by path, at most [`MAX_HIDDEN`] of
/// them and [`MAX_HIDDEN_BYTES`] of their paths. A clone is O(1), and so is comparing two
/// clones: a change copies the paths once while a clone holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    paths: Arc<BTreeSet<Box<[u8]>>>,
    bytes: usize,
}

impl Hidden {
    /// The files `paths` names, each once, those past the limits left out.
    pub fn new(paths: impl IntoIterator<Item = Box<[u8]>>) -> Hidden {
        let mut hidden = Hidden::default();
        let set = Arc::make_mut(&mut hidden.paths);
        for path in paths {
            if set.len() == MAX_HIDDEN {
                break;
            }
            if !set.contains(&path) && hidden.bytes + path.len() <= MAX_HIDDEN_BYTES {
                hidden.bytes += path.len();
                set.insert(path);
            }
        }
        hidden
    }

    /// Whether the file at `path` is hidden. O(log n).
    pub fn contains(&self, path: &[u8]) -> bool {
        self.paths.contains(path)
    }

    /// Hides the file at `path`, or shows it again when it is hidden; whether it is hidden
    /// now, or `None` when hiding it would pass the limits, which changes nothing.
    pub fn toggle(&mut self, path: &[u8]) -> Option<bool> {
        if self.paths.contains(path) {
            Arc::make_mut(&mut self.paths).remove(path);
            self.bytes -= path.len();
            return Some(false);
        }
        if self.paths.len() == MAX_HIDDEN || self.bytes + path.len() > MAX_HIDDEN_BYTES {
            return None;
        }
        Arc::make_mut(&mut self.paths).insert(path.into());
        self.bytes += path.len();
        Some(true)
    }

    /// How many files are hidden.
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether no file is hidden.
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The hidden files' paths, in byte order.
    pub fn iter(&self) -> impl Iterator<Item = &[u8]> {
        self.paths.iter().map(|path| &**path)
    }
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod tests;
