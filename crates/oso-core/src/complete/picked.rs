//! What a row that picks a file or a buffer says beside its name (ADR 0330): its place or what it
//! is, and a word after that, such as `not open`.
//!
//! Must not depend on: `editor` or `minibuffer`; a candidate is strings alone.
//!
//! A candidate's text stays what is matched, kept in the history and given as the answer. Where
//! that text is a path, only its drawing is split, into the file's name and the place before it.

use std::ops::Range;

use super::{Candidate, Query};

/// What goes between a fact and the word after it, and between two words.
pub const WORD_GAP: &str = " · ";

/// What the fact beside a name is.
#[derive(Clone)]
enum Fact {
    /// Its own text.
    Said(Box<str>),
    /// The part of the candidate's text, a path, from this byte to its last `/`; the name drawn
    /// is what follows.
    Place(usize),
}

/// What a candidate's row says beside its name.
#[derive(Clone)]
pub struct Picked {
    fact: Fact,
    state: &'static str,
    word: Box<str>,
    /// The word goes where a narrow row would cut the fact for it.
    gives_way: bool,
}

impl Picked {
    /// A row whose candidate's text is the name, and which says `fact`.
    pub fn fact(fact: impl Into<Box<str>>) -> Self {
        Self::of(Fact::Said(fact.into()))
    }

    /// A row whose candidate's text is a path: it shows the file's name, then its place from the
    /// byte `from` of the path on, which is the whole of it where 0.
    pub fn place(from: usize) -> Self {
        Self::of(Fact::Place(from))
    }

    fn of(fact: Fact) -> Self {
        Self {
            fact,
            state: "",
            word: "".into(),
            gives_way: false,
        }
    }

    /// The same, with `state` right after the name, such as a modified buffer's `●`, which no
    /// row is too narrow for.
    #[must_use]
    pub fn with_state(self, state: &'static str) -> Self {
        Self { state, ..self }
    }

    /// The same, with `word` after the fact, which stays on a narrow row.
    #[must_use]
    pub fn with_word(self, word: impl Into<Box<str>>) -> Self {
        Self {
            word: word.into(),
            gives_way: false,
            ..self
        }
    }

    /// The same, with `word` after the fact, which goes first on a narrow row.
    #[must_use]
    pub fn with_word_giving_way(self, word: impl Into<Box<str>>) -> Self {
        Self {
            word: word.into(),
            gives_way: true,
            ..self
        }
    }
}

/// `said` and `word` after it, as the annotation that `&` matches.
fn matched(said: &str, word: &str) -> String {
    let gap = if said.is_empty() || word.is_empty() {
        ""
    } else {
        WORD_GAP
    };
    format!("{said}{gap}{word}")
}

impl Candidate {
    /// A candidate that reads `text`, whose row says `picked` beside it. An `&` matches `said`
    /// and the word of `picked`, and while one is typed, the row says `said` for its fact, unless
    /// that is empty.
    pub fn picked(text: impl Into<Box<str>>, said: &str, picked: Picked) -> Self {
        let candidate = Self::new(text, "", matched(said, &picked.word));
        candidate.with_picked(picked)
    }

    /// The same, saying `word` too: after the fact and the word its row has, if it picks a file
    /// or a buffer, else in place of its annotation.
    pub fn saying(&self, word: &str) -> Self {
        let Some(picked) = self.picks() else {
            let said = Self::new(self.text(), self.binding(), word);
            return match self.mark() {
                Some(mark) => said.with_mark(mark),
                None => said,
            };
        };
        let picked = picked.clone();
        let both = matched(&picked.word, word);
        let (said, _) = self.said(&picked);
        Self::picked(self.text(), said, picked.with_word(both))
    }

    /// The annotation without the word that ends it, and where the word starts in it.
    fn said(&self, picked: &Picked) -> (&str, usize) {
        let word = self.annotation().len() - picked.word.len();
        let said = &self.annotation()[..word];
        (said.strip_suffix(WORD_GAP).unwrap_or(said), word)
    }
}

/// A part of a row, and what matched of it, in its own byte offsets.
#[derive(Default)]
pub(crate) struct Part<'a> {
    pub(crate) text: &'a str,
    pub(crate) found: Vec<Range<usize>>,
}

impl<'a> Part<'a> {
    /// The bytes `range` of `whole`, with those of `found` that meet them.
    fn of(whole: &'a str, range: Range<usize>, found: &[Range<usize>]) -> Self {
        let within = |at: usize| at.clamp(range.start, range.end) - range.start;
        Self {
            found: (found.iter())
                .map(|found| within(found.start)..within(found.end))
                .filter(|found| !found.is_empty())
                .collect(),
            text: &whole[range],
        }
    }
}

/// The parts of a candidate's row that picks a file or a buffer, as a query shows them.
pub(crate) struct Parts<'a> {
    pub(crate) name: Part<'a>,
    pub(crate) state: &'static str,
    pub(crate) fact: Part<'a>,
    pub(crate) word: Part<'a>,
    /// The word goes first on a narrow row: it may, and nothing matched it.
    pub(crate) gives_way: bool,
}

impl<'a> Parts<'a> {
    /// The parts of `candidate` under `query`, or `None` if its row is not such a row. What
    /// matched is in them: a place with a match before the part it shows is whole, and while an
    /// `&` is typed, the fact is what `&` is matched against.
    pub(crate) fn of(candidate: &'a Candidate, query: &Query) -> Option<Self> {
        let picked = candidate.picks()?;
        let (text, annotation) = (candidate.text(), candidate.annotation());
        let mut found = Vec::new();
        query.highlights(candidate, &mut found);
        let mut noted = Vec::new();
        query.annotation_highlights(candidate, &mut noted);
        let (name, mut fact) = match &picked.fact {
            Fact::Said(fact) => (0..text.len(), Part::of(fact, 0..fact.len(), &[])),
            Fact::Place(from) => {
                let (name, place) = split(text, *from, &found);
                (name, Part::of(text, place, &found))
            }
        };
        let (said, word) = candidate.said(picked);
        if query.reads_annotation() && !said.is_empty() {
            fact = Part::of(annotation, 0..said.len(), &noted);
        }
        let word = Part::of(annotation, word..annotation.len(), &noted);
        Some(Self {
            name: Part::of(text, name, &found),
            state: picked.state,
            fact,
            gives_way: picked.gives_way && word.found.is_empty(),
            word,
        })
    }
}

/// Where the name and the place from `from` on are in `path`: the place whole where `found` has
/// a match before `from`, and with its last `/` only where that matched or is all of it.
fn split(path: &str, from: usize, found: &[Range<usize>]) -> (Range<usize>, Range<usize>) {
    let name = path.rfind('/').map_or(0, |slash| slash + 1);
    // A path that ends in `/`, as the root's, is its own name.
    if name == path.len() || name == 0 {
        return (0..path.len(), 0..0);
    }
    let slash = name - 1;
    let from =
        if from > slash || !path.is_char_boundary(from) || found.iter().any(|f| f.start < from) {
            0
        } else {
            from
        };
    let matched = found.iter().any(|found| found.contains(&slash));
    let end = if matched || slash == from {
        name
    } else {
        slash
    };
    (name..path.len(), from..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name, the fact and the word of `candidate` under `input`, what matched in brackets.
    fn parts(candidate: &Candidate, input: &str) -> [String; 3] {
        let parts = Parts::of(candidate, &Query::parse(input)).unwrap();
        [parts.name, parts.fact, parts.word].map(|part| {
            let mut out = part.text.to_owned();
            for found in part.found.iter().rev() {
                out.insert(found.end, ']');
                out.insert(found.start, '[');
            }
            out
        })
    }

    fn recent() -> Candidate {
        let path = "~/work/weather/src/rain.rs";
        Candidate::picked(path, "", Picked::place(7).with_word("not open"))
    }

    #[test]
    fn a_path_is_drawn_name_first_and_its_text_stays() {
        assert_eq!(recent().text(), "~/work/weather/src/rain.rs");
        assert_eq!(parts(&recent(), ""), ["rain.rs", "weather/src", "not open"]);
        assert_eq!(
            parts(&recent(), "src rain"),
            ["[rain].rs", "weather/[src]", "not open"]
        );
        let at = |path: &str| parts(&Candidate::picked(path, "", Picked::place(0)), "");
        assert_eq!(at("README.md"), ["README.md", "", ""]);
        assert_eq!(at("~/todo.md"), ["todo.md", "~", ""]);
        assert_eq!(at("/hosts"), ["hosts", "/", ""]);
        assert_eq!(at("/"), ["/", "", ""]);
        assert_eq!(at("~/"), ["~/", "", ""]);
    }

    #[test]
    fn a_match_before_the_part_drawn_writes_the_place_whole() {
        assert_eq!(
            parts(&recent(), "work"),
            ["rain.rs", "~/[work]/weather/src", "not open"]
        );
        // One over the `/` between the place and the name colours both and the `/`.
        assert_eq!(
            parts(&recent(), "src/rain"),
            ["[rain].rs", "weather/[src/]", "not open"]
        );
    }

    #[test]
    fn an_ampersand_shows_and_colours_what_it_is_matched_against() {
        let buffer = Candidate::picked(
            "rain.rs",
            "*  Rust  ~/work/weather/src/rain.rs",
            Picked::fact("weather/src").with_state("●"),
        );
        assert_eq!(parts(&buffer, "rain"), ["[rain].rs", "weather/src", ""]);
        assert!(Query::parse("&rust").matches(&buffer));
        assert_eq!(
            parts(&buffer, "&rust"),
            ["rain.rs", "*  [Rust]  ~/work/weather/src/rain.rs", ""]
        );
        // A path's row says no more than its word, which then shows the match.
        assert_eq!(
            parts(&recent(), "&open"),
            ["rain.rs", "weather/src", "not [open]"]
        );
        assert!(!Query::parse("&zig").matches(&buffer));
    }

    #[test]
    fn a_word_said_besides_follows_the_word_there_is_and_hides_nothing() {
        let page = Candidate::picked(
            "*web: printer.example*",
            "Page  web page",
            Picked::fact("web page").with_word("not secure"),
        );
        let said = page.saying("may hold secrets");
        assert_eq!(
            parts(&said, ""),
            [
                "*web: printer.example*",
                "web page",
                "not secure · may hold secrets"
            ]
        );
        assert_eq!(
            parts(&said, "&secure")[1..],
            ["Page  web page", "not [secure] · may hold secrets"]
        );
        // In any other list it takes the annotation's place, and the mark stays.
        let session = Candidate::new("s", "", "idle").with_mark('▶').saying("may");
        assert_eq!((session.annotation(), session.mark()), ("may", Some('▶')));
        // `open` may go on a narrow row; with another word after it, neither does.
        let open = Candidate::picked("a/b", "", Picked::place(0).with_word_giving_way("open"));
        assert!(Parts::of(&open, &Query::default()).unwrap().gives_way);
        assert!(!Parts::of(&open, &Query::parse("&open")).unwrap().gives_way);
        assert!(
            !Parts::of(&open.saying("may"), &Query::default())
                .unwrap()
                .gives_way
        );
    }
}
