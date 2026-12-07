//! Migemo on the editor (ADR 0116), for isearch and jumps, the strings a web page's find looks
//! for (ADR 0206), and the dictionary for a project's search and completion: the `[search] migemo` setting,
//! the dictionary the host read, what a string looks for, migemo's needle or the literal
//! string, and the needles of the last romaji strings, so `DEL`, a repeat and `C-s C-s`
//! compile no pattern again.
//!
//! Must not depend on: `command` or `keymap`, or the host's window or threads.
//!
//! The cache holds strings as the history does, so a string typed around a buffer that may
//! hold secrets stays out of it, and `Debug` prints none of them (ADR 0044). A cached needle
//! is a clone, which needs no regexps for a cut. A string looked up around a secret leaves
//! the cache's order as it was. A dictionary that comes or goes empties it, and the search on
//! screen looks again.
//!
//! The editor reads no file: it says when a search would have used a dictionary it does not
//! have ([`Editor::take_migemo_dictionary_wanted`]), and the host reads the one the person
//! named, off the UI thread, and gives it ([`Editor::set_migemo_dictionary`]).

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use super::Editor;
use crate::migemo::{self, Dictionary, Table};
use crate::search::{self, Needle, Query};

/// How many strings' needles the cache keeps.
const CACHED: usize = 32;

/// The setting and the cache.
pub(super) struct Migemo {
    /// Whether a search starts with migemo on.
    starts_on: bool,
    /// The strings' needles, the newest last.
    cache: VecDeque<Entry>,
    /// The dictionary the host gave, if any.
    dictionary: Option<Arc<Dictionary>>,
    /// How many times the host gave or took a dictionary: what tells the tables apart for
    /// the queries that keep no table.
    generation: u64,
    /// Whether migemo's needle was asked for with no dictionary since the host last looked,
    /// not around a buffer that may hold secrets.
    wanted: bool,
}

/// A string's needle in the cache.
struct Entry {
    string: String,
    case_sensitive: bool,
    needle: Needle,
}

/// What a string looks for.
pub(super) enum Sought {
    /// Migemo's needle, for romaji that gives kana.
    Migemo(Needle),
    /// The string as it is.
    Literal(Needle),
}

impl Sought {
    /// The needle, whichever it is.
    pub(super) fn into_needle(self) -> Needle {
        match self {
            Self::Migemo(needle) | Self::Literal(needle) => needle,
        }
    }
}

/// Whether a migemo needle built may go in the cache: not around a buffer that may hold
/// secrets, as the history keeps no string typed there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cache {
    Keep,
    Skip,
}

impl Cache {
    /// [`Cache::Skip`] around a secret, else [`Cache::Keep`].
    pub(super) fn unless(around_secret: bool) -> Self {
        if around_secret {
            Self::Skip
        } else {
            Self::Keep
        }
    }
}

impl Default for Migemo {
    fn default() -> Self {
        Self {
            starts_on: true,
            cache: VecDeque::new(),
            dictionary: None,
            generation: 0,
            wanted: false,
        }
    }
}

impl fmt::Debug for Migemo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Migemo")
            .field("starts_on", &self.starts_on)
            .field("dictionary", &self.dictionary.is_some())
            .finish_non_exhaustive()
    }
}

impl Migemo {
    /// What `string` looks for with the case `case_sensitive` says: migemo's needle if
    /// `use_migemo` and the string is romaji that gives kana, else the literal string. `None`
    /// for an empty string. A migemo needle built goes in the cache as `cache` says.
    pub(super) fn string_needle(
        &mut self,
        string: &str,
        case_sensitive: bool,
        use_migemo: bool,
        cache: Cache,
    ) -> Option<Sought> {
        if use_migemo && let Some(needle) = self.needle(string, case_sensitive, cache) {
            return Some(Sought::Migemo(needle));
        }
        Query::new(string, case_sensitive).map(|query| Sought::Literal(Needle::Literal(query)))
    }

    /// Migemo's needle for `string`, `None` if it is not romaji that gives kana, from the
    /// cache, or built and kept as `cache` says.
    fn needle(&mut self, string: &str, case_sensitive: bool, cache: Cache) -> Option<Needle> {
        if !migemo::is_romaji(string) {
            return None;
        }
        let at = (self.cache.iter())
            .position(|entry| entry.string == string && entry.case_sensitive == case_sensitive);
        // Not around a secret: the dictionary coming then would say what kind of string was
        // typed there.
        let wanted = self.wanted;
        self.wanted |= self.dictionary.is_none() && cache == Cache::Keep;
        if let Some(at) = at {
            // Around a secret, the order stays as it was, so it says nothing of the string.
            if cache == Cache::Skip {
                return Some(self.cache[at].needle.clone());
            }
            let entry = self.cache.remove(at)?;
            let needle = entry.needle.clone();
            self.cache.push_back(entry);
            return Some(needle);
        }
        // A string that gives no kana costs little to look at again, so it pushes no needle out.
        let Some(needle) = Needle::migemo(string, case_sensitive, self.dictionary.as_deref())
        else {
            // A string that gives no kana would use no dictionary.
            self.wanted = wanted;
            return None;
        };
        if cache == Cache::Keep {
            if self.cache.len() == CACHED {
                self.cache.pop_front();
            }
            self.cache.push_back(Entry {
                string: string.to_owned(),
                case_sensitive,
                needle: needle.clone(),
            });
        }
        Some(needle)
    }

    /// The dictionary the host gave, if any, with its generation, for project search and
    /// completion, which compile their own patterns.
    pub(super) fn table(&self) -> Option<Table> {
        let dictionary = Arc::clone(self.dictionary.as_ref()?);
        Some(Table {
            generation: self.generation,
            dictionary,
        })
    }

    /// Says a search compiled migemo's pattern with no dictionary, so the host reads the one
    /// the person named, unless `cache` says it was around a buffer that may hold secrets.
    pub(super) fn wanted_without(&mut self, cache: Cache) {
        self.wanted |= self.dictionary.is_none() && cache == Cache::Keep;
    }

    /// How many strings' needles it keeps.
    #[cfg(test)]
    pub(super) fn cached(&self) -> usize {
        self.cache.len()
    }
}

/// The most strings a web page's find looks for besides a dictionary's words, and the most
/// bytes they take with the words: past them, the words go, and past them without the words,
/// the string is looked for as it is.
const PAGE_FIND_STRINGS: (usize, usize) = (1024, 64 * 1024);

/// The most strings a web page's find looks for, the words included, as many as its script
/// takes: past it, the words go.
const PAGE_FIND_MOST: usize = 2048;

/// What a web page's find looks for (ADR 0206, "Find in a page"): strings, each matched as it
/// is, any of them, ignoring case or not. `Debug` prints none of them (ADR 0044).
#[derive(Clone, PartialEq, Eq)]
pub struct PageFind {
    /// The strings, at most 1,024 besides a dictionary's words, 2,048 in all and 64 KiB in
    /// all, none empty.
    pub strings: Vec<Box<str>>,
    /// Whether case is ignored: unless the string typed holds an upper-case letter.
    pub ignore_case: bool,
}

impl PageFind {
    /// What finds any of the strings in a page's text, a run of white space matching any run
    /// of it, line breaks among it, as isearch's lax spaces do, within the regex crate's size
    /// and nest limits (ADR 0231, step 6b): `None` past them, and the find says its string is
    /// too long to search.
    pub fn regex(&self) -> Option<regex::Regex> {
        crate::search::compile_page_find(&self.strings, self.ignore_case)
    }
}

impl fmt::Debug for PageFind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageFind")
            .field("strings", &self.strings.len())
            .field("ignore_case", &self.ignore_case)
            .finish()
    }
}

impl Editor {
    /// Whether a search starts with migemo on, as `[search] migemo` says (ADR 0116). A search
    /// under way keeps what it has.
    pub fn set_migemo(&mut self, on: bool) {
        self.migemo.starts_on = on;
    }

    /// Gives migemo the dictionary the person named, or takes it away with `None`
    /// (ADR 0116). The needles kept are dropped, and a search on screen, a jump still
    /// reading its string, a project's search and a completion with a migemo component look
    /// again with it.
    pub fn set_migemo_dictionary(&mut self, dictionary: Option<Arc<Dictionary>>) {
        self.migemo.dictionary = dictionary;
        self.migemo.generation += 1;
        self.migemo.cache.clear();
        self.isearch_look_again();
        self.jump_look_again();
        self.project_search_look_again();
        self.completion_look_again();
    }

    /// Whether a search asked for migemo's needle with no dictionary since the last call, so
    /// the host reads the one the person named, if any. The next call says false until a
    /// search asks again.
    pub fn take_migemo_dictionary_wanted(&mut self) -> bool {
        std::mem::take(&mut self.migemo.wanted)
    }

    /// Whether a search starts with migemo on.
    pub(super) fn migemo_starts_on(&self) -> bool {
        self.migemo.starts_on
    }

    /// What a web page's find for `string` looks for (ADR 0206, "Find in a page"), as isearch
    /// would: with the setting on, romaji that gives kana looks for every string migemo's
    /// pattern matches, a dictionary's words among them while they fit, else the string as it
    /// is; with smart case. `None` for an empty string. As for isearch, it asks the host for
    /// the person's dictionary only while no buffer that may hold secrets is shown, nor was
    /// when the prompt it was typed in opened (ADR 0044).
    pub fn page_find(&mut self, string: &str) -> Option<PageFind> {
        if string.is_empty() {
            return None;
        }
        let ignore_case = !search::smart_case(string);
        let literal = || PageFind {
            strings: vec![string.into()],
            ignore_case,
        };
        if !self.migemo.starts_on {
            return Some(literal());
        }
        let Some(romaji) = migemo::Romaji::new(string) else {
            return Some(literal());
        };
        let words = match self.migemo.dictionary.as_deref() {
            Some(dictionary) => {
                dictionary
                    .pattern_words_with_budget(&romaji, migemo::Budget::PATTERN)
                    .0
            }
            None => {
                let around = self
                    .prompt()
                    .is_some_and(crate::minibuffer::Prompt::around_secret);
                self.migemo
                    .wanted_without(Cache::unless(around || self.shows_secret()));
                Vec::new()
            }
        };
        let strings = migemo::alternatives(string, &words, PAGE_FIND_STRINGS)
            .filter(|strings| strings.len() <= PAGE_FIND_MOST)
            .or_else(|| migemo::alternatives(string, &[], PAGE_FIND_STRINGS));
        Some(strings.map_or_else(literal, |strings| PageFind {
            strings: strings.into_iter().filter(|s| !s.is_empty()).collect(),
            ignore_case,
        }))
    }

    /// What a jump's `string` looks for (ADR 0116): migemo's needle if the setting is on and
    /// the string is romaji that gives kana, else the literal string, with smart case. `None`
    /// for an empty string. The needle is kept unless a buffer that may hold secrets shows
    /// now or showed while the jump went on, as `around_secret` says.
    pub(super) fn jump_needle(&mut self, string: &str, around_secret: bool) -> Option<Needle> {
        let case_sensitive = search::smart_case(string);
        let cache = Cache::unless(around_secret || self.shows_secret());
        let on = self.migemo.starts_on;
        (self.migemo)
            .string_needle(string, case_sensitive, on, cache)
            .map(Sought::into_needle)
    }
}

#[cfg(test)]
mod page_find_tests {
    use crate::editor::Editor;

    #[test]
    fn a_page_s_find_looks_for_migemo_s_strings_or_the_string_with_smart_case() {
        let mut editor = Editor::default();
        assert_eq!(editor.page_find(""), None);
        let found = editor.page_find("kana").unwrap();
        assert!(found.ignore_case);
        for wanted in ["kana", "かな", "カナ", "ｶﾅ", "ｋａｎａ"] {
            assert!(
                found.strings.iter().any(|s| &**s == wanted),
                "{wanted} in {:?}",
                found.strings
            );
        }
        // With no dictionary, the host is asked for the person's, but not around a secret.
        assert!(editor.take_migemo_dictionary_wanted());
        let secret = editor.add_buffer(super::super::test_buffers::secret_buffer());
        editor.show(secret);
        assert!(editor.shows_secret());
        assert!(editor.page_find("kana").is_some());
        assert!(!editor.take_migemo_dictionary_wanted());
        // Not romaji, or a letter that starts no spelling: the string as it is.
        let upper = editor.page_find("Kana").unwrap();
        assert!(!upper.ignore_case);
        assert_eq!(upper.strings, vec!["Kana".into()]);
        let word = editor.page_find("struct").unwrap();
        assert_eq!(word.strings, vec!["struct".into()]);
        // With the setting off, romaji too.
        editor.set_migemo(false);
        assert_eq!(
            editor.page_find("kana").unwrap().strings,
            vec!["kana".into()]
        );
        // Debug prints none of them (ADR 0044).
        assert!(!format!("{upper:?}").contains("Kana"));
    }
}
