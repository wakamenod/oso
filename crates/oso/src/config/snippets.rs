//! A person's own snippets (ADR 0383): one plain file for each, in `snippets/` beside `config.toml`,
//! or in a folder there that names a language. What a file says: its text, with the stops a
//! server's snippet has, under its name as the word that is typed for it, and a head that may name
//! another word, a description and languages.
//!
//! Must not depend on: `app` or `dispatch`; what the files give goes to the app, which puts it in
//! the completion list.
//!
//! - Never read from a project. Nothing in a snippet runs or is looked up (ADR 0379).
//! - `look` finds and reads the files, on the configuration's thread; this reads one's text, and `new`
//!   says where a new one goes and what is in it.
//! - A problem says its file and line, and none of the text.

mod look;
pub mod new;

use std::ops::Range;
use std::sync::Arc;

use oso_core::buffer::Mode;
use toml::de::{DeTable, DeValue};

use super::modes::MODES;

pub(super) use look::SnippetsWatch;

/// The longest word, in bytes, and the longest description.
const WORD_MAX: usize = 64;
const DESCRIPTION_MAX: usize = 256;

/// One snippet. `Debug` says nothing of its text.
#[derive(PartialEq, Eq)]
pub struct OwnSnippet {
    pub word: Box<str>,
    /// What its row says of it, if its file does.
    pub description: Option<Box<str>>,
    pub text: Box<str>,
    /// The places to fill in, as a server's snippet has them, the last where it ends.
    pub stops: Box<[Vec<Range<usize>>]>,
    /// What those of them that are a choice offer, by their place among them.
    pub choices: Box<[(usize, Vec<String>)]>,
    /// The languages it is for: none named is every one.
    modes: Box<[Mode]>,
}

impl std::fmt::Debug for OwnSnippet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnSnippet").finish_non_exhaustive()
    }
}

/// The person's snippets in force, in the order of their files' names.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OwnSnippets(Arc<[Arc<OwnSnippet>]>);

impl OwnSnippets {
    /// Those for a buffer of `mode`.
    pub fn of(&self, mode: Mode) -> impl Iterator<Item = &OwnSnippet> {
        (self.0.iter())
            .map(|own| &**own)
            .filter(move |own| own.modes.is_empty() || own.modes.contains(&mode))
    }
}

/// What a look at the files found: the snippets in force now, and lines for `*Messages*`.
#[derive(Debug)]
pub struct SnippetsReport {
    pub snippets: OwnSnippets,
    pub notes: Vec<String>,
}

/// Why a file gives no snippet: the line it is on, from 1, if it is on one.
#[derive(Debug, PartialEq, Eq)]
struct Wrong(Option<usize>, String);

/// The mode `name` names, as `config.toml` does.
fn mode_named(name: &str) -> Option<Mode> {
    (MODES.iter()).find_map(|&(known, mode)| (known == name).then_some(mode))
}

/// The snippet that a file named `name` with `text` gives, in the folder of `mode`, if it is in one.
fn snippet_of(name: &str, text: &str, mode: Option<Mode>) -> Result<OwnSnippet, Wrong> {
    let (head, body) = head_of(text);
    let above = text.len() - body.len();
    let mut own = Head::read(head)?;
    let word = own.word.take().unwrap_or_else(|| name.into());
    // Editors end a file with a line break, which is none of the text.
    let body = (body.strip_suffix("\r\n"))
        .or_else(|| body.strip_suffix('\n'))
        .unwrap_or(body);
    if body.is_empty() {
        return Err(Wrong(None, "it has no text".into()));
    }
    if let Some(at) = body.find(|c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        let line = 1 + text[..above + at].matches('\n').count();
        return Err(Wrong(Some(line), "it has a control character".into()));
    }
    let read = oso_lsp::protocol::snippet(&body.replace("\r\n", "\n"));
    let mut modes = own.modes;
    modes.extend(mode.filter(|mode| !modes.contains(mode)));
    Ok(OwnSnippet {
        word,
        description: own.description,
        text: read.text.into(),
        stops: read.stops.into(),
        choices: read.choices.into(),
        modes: modes.into(),
    })
}

/// `text`'s head, and the text after it: the lines above the first `---`, if there is at least one
/// that is not empty, and each is `name = value` or empty. Otherwise all of it is the text, as one
/// that itself has such a line, a note's in Markdown, most likely is.
fn head_of(text: &str) -> (&str, &str) {
    let mut end = 0;
    let mut named = false;
    for line in text.split_inclusive('\n') {
        let said = line.trim_end();
        if said == "---" && named {
            return (&text[..end], &text[end + line.len()..]);
        }
        let name = said.split_once('=').map(|(name, _)| name.trim());
        let names = name.is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        });
        if !names && !said.is_empty() {
            break;
        }
        named |= names;
        end += line.len();
    }
    ("", text)
}

/// What a head says.
#[derive(Default)]
struct Head {
    word: Option<Box<str>>,
    description: Option<Box<str>>,
    modes: Vec<Mode>,
}

impl Head {
    fn read(text: &str) -> Result<Self, Wrong> {
        let line = |at: usize| Some(1 + text[..text.floor_char_boundary(at)].matches('\n').count());
        let table = DeTable::parse(text).map_err(|e| {
            let at = e.span().map_or(0, |span| span.start);
            Wrong(line(at), "its head is not `name = value`".into())
        })?;
        let head = Self::of(table.get_ref(), line);
        // Nested deep, it would be freed as deep.
        super::tear_down(table.into_inner());
        head
    }

    /// What `table` says, with the line of a place in it.
    fn of(table: &DeTable<'_>, line: impl Fn(usize) -> Option<usize>) -> Result<Self, Wrong> {
        let mut head = Self::default();
        for (name, value) in table {
            let at = line(name.span().start);
            let wrong = |why: &str| Wrong(at, why.to_owned());
            match (name.get_ref().as_ref(), value.get_ref()) {
                ("word", DeValue::String(word)) => {
                    let whole = !word.is_empty()
                        && word.len() <= WORD_MAX
                        && !word.chars().any(|c| c.is_whitespace() || c.is_control());
                    if !whole {
                        return Err(wrong("`word` takes 1 to 64 bytes with no blanks"));
                    }
                    head.word = Some(word.as_ref().into());
                }
                ("description", DeValue::String(said)) => {
                    let said = said.trim();
                    if said.len() > DESCRIPTION_MAX || said.chars().any(char::is_control) {
                        return Err(wrong("`description` takes one line of at most 256 bytes"));
                    }
                    head.description = (!said.is_empty()).then(|| said.into());
                }
                ("modes", DeValue::Array(names)) => {
                    for name in names {
                        let mode = match name.get_ref() {
                            DeValue::String(name) => mode_named(name),
                            _ => None,
                        };
                        let Some(mode) = mode else {
                            return Err(wrong(
                                "`modes` takes the names of languages that config.toml uses",
                            ));
                        };
                        if !head.modes.contains(&mode) {
                            head.modes.push(mode);
                        }
                    }
                }
                ("word" | "description", _) => return Err(wrong("its value takes quotes")),
                ("modes", _) => return Err(wrong("`modes` takes a list, as [\"rust\"]")),
                _ => {
                    return Err(wrong(
                        "a head takes `word`, `description` and `modes` alone",
                    ));
                }
            }
        }
        Ok(head)
    }
}

#[cfg(test)]
mod tests;
