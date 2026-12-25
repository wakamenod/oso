//! What a device's buffer says in place of a picture (ADR 0357): as its text, one line, and as
//! rows centred on the device's empty screen, its keys apart.
//!
//! Must not depend on: the editor or a device's state.

use oso_core::minibuffer::cells_of;

/// A word, and whether it is a key to press or a command to run, which stays whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Word {
    pub(in crate::app) text: String,
    pub(in crate::app) key: bool,
}

/// A sentence, which begins a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sentence {
    words: Vec<Word>,
    /// No blank row is before it.
    beside: bool,
}

impl Sentence {
    pub(super) fn new(words: impl Iterator<Item = Word>) -> Self {
        Self {
            words: words.collect(),
            beside: false,
        }
    }

    /// The same right under the one before.
    pub(super) fn beside(mut self) -> Self {
        self.beside = true;
        self
    }
}

/// The words of `text`.
pub(super) fn words(text: &str) -> impl Iterator<Item = Word> + use<> {
    let words: Vec<Word> = (text.split_whitespace())
        .map(|word| Word {
            text: word.to_owned(),
            key: false,
        })
        .collect();
    words.into_iter()
}

/// The key or the command `text`.
pub(super) fn key(text: &str) -> impl Iterator<Item = Word> + use<> {
    std::iter::once(Word {
        text: text.to_owned(),
        key: true,
    })
}

/// `sentences` as a buffer's text.
pub(super) fn text(sentences: &[Sentence]) -> String {
    let words: Vec<&str> = (sentences.iter())
        .flat_map(|sentence| &sentence.words)
        .map(|word| word.text.as_str())
        .collect();
    words.join(" ")
}

/// `sentences` in rows of at most `columns` cells, each its words and the cells before them that
/// centre it; `None` if a word is wider, or they take more than `rows`.
pub(super) fn laid_out(
    sentences: &[Sentence],
    (rows, columns): (usize, usize),
) -> Option<Vec<(usize, Vec<Word>)>> {
    let mut out: Vec<Vec<Word>> = Vec::new();
    for (at, sentence) in sentences.iter().enumerate() {
        if at > 0 && !sentence.beside {
            out.push(Vec::new());
        }
        out.push(Vec::new());
        for word in &sentence.words {
            let wide = cells_of(&word.text);
            if wide > columns {
                return None;
            }
            let row = out.last_mut()?;
            if !row.is_empty() && cells(row) + 1 + wide > columns {
                out.push(vec![word.clone()]);
            } else {
                row.push(word.clone());
            }
        }
    }
    (out.len() <= rows).then(|| {
        (out.into_iter())
            .map(|row| (columns.saturating_sub(cells(&row)) / 2, row))
            .collect()
    })
}

/// The cells `row` takes, a blank between its words.
fn cells(row: &[Word]) -> usize {
    let words: usize = row.iter().map(|word| cells_of(&word.text)).sum();
    words + row.len().saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::{Sentence, key, laid_out, text, words};

    fn off() -> Vec<Sentence> {
        vec![
            Sentence::new(words("iPhone 17 is off.")),
            Sentence::new(key("M-x device-open").chain(words("turns it on."))),
        ]
    }

    #[test]
    fn a_text_is_one_line_and_its_rows_are_centred_with_the_command_whole() {
        assert_eq!(
            text(&off()),
            "iPhone 17 is off. M-x device-open turns it on."
        );
        let rows = laid_out(&off(), (10, 21)).unwrap();
        let said: Vec<(usize, String)> = (rows.iter())
            .map(|(before, row)| {
                let row: Vec<&str> = row.iter().map(|word| word.text.as_str()).collect();
                (*before, row.join(" "))
            })
            .collect();
        let row = |before, text: &str| (before, text.to_owned());
        assert_eq!(
            said,
            [
                row(2, "iPhone 17 is off."),
                row(10, ""),
                row(0, "M-x device-open turns"),
                row(7, "it on."),
            ]
        );
        assert!(rows[2].1[0].key && !rows[2].1[1].key);
    }

    #[test]
    fn what_does_not_fit_is_not_laid_out() {
        assert_eq!(laid_out(&off(), (10, 14)), None, "the command is wider");
        assert_eq!(laid_out(&off(), (3, 21)), None, "too many rows");
    }
}
