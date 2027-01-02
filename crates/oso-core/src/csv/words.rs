//! The words that say which rows of a table show (ADR 0384, step 7).
//!
//! Must not depend on: `buffer`, `editor` or threads; it reads a row's fields.
//!
//! - Words are parted by blanks, in any order, and a row has to answer all: `tea` is in one of its values, `!tea`
//!   in none. Small letters find both kinds, and a word with a capital only what is written so.
//! - `COLUMN:tea` asks one column, by its name or as `#3`, and so do `COLUMN=tea`, for all of its value, and
//!   `COLUMN>10` with `<`, `>=` and `<=`, for its amount. What names no column is a plain word.
//! - Quotes hold a blank or a sign: `"Green tea"`.

use std::cmp::Ordering;

use regex::{Regex, RegexBuilder};

use super::order::Amounts;

/// How a column's value is asked.
#[derive(Clone, Debug)]
enum Ask {
    /// The word is in it.
    Has(Regex),
    /// It is the word.
    Is(Regex),
    /// Its amount is so to this one.
    Amount(Ordering, bool, String),
}

/// One word.
#[derive(Clone, Debug)]
struct Word {
    column: Option<usize>,
    not: bool,
    ask: Ask,
}

/// The words of a filter.
#[derive(Clone, Debug, Default)]
pub struct Words {
    words: Vec<Word>,
}

/// The signs after a column's name, the longer first.
const SIGNS: [&str; 6] = [">=", "<=", ":", "=", ">", "<"];

impl Words {
    /// The words of `input` for a table with these `names` of columns, in order.
    pub fn read(input: &str, names: &[String]) -> Self {
        let words = parts(input).into_iter().filter_map(|(text, plain)| {
            let (not, text) = match text
                .strip_prefix('!')
                .filter(|rest| !plain && !rest.is_empty())
            {
                Some(rest) => (true, rest),
                None => (false, &text[..]),
            };
            let column = (!plain).then(|| of_column(text, names)).flatten();
            let (column, ask) = match column {
                Some((column, sign, text)) => (Some(column), asked(sign, text)?),
                None => (None, Ask::Has(pattern(text, false)?)),
            };
            Some(Word { column, not, ask })
        });
        Self {
            words: words.collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether a row with these `values` has all of them. `amounts` reads a column's numbers.
    pub(super) fn take(&self, values: &[&str], amounts: &Amounts) -> bool {
        self.words.iter().all(|word| {
            let found = match word.column {
                // A row that does not reach the column has an empty value there.
                Some(column) => word
                    .ask
                    .of(values.get(column).unwrap_or(&""), column, amounts),
                None => {
                    (values.iter().enumerate()).any(|(at, value)| word.ask.of(value, at, amounts))
                }
            };
            found != word.not
        })
    }

    /// Whether a row's amounts are asked, which the kinds of its columns say how to read.
    pub(super) fn asks_amounts(&self) -> bool {
        (self.words.iter()).any(|word| matches!(word.ask, Ask::Amount(..)))
    }
}

impl Ask {
    fn of(&self, value: &str, column: usize, amounts: &Amounts) -> bool {
        match self {
            Self::Has(word) => word.is_match(value),
            Self::Is(word) => word.is_match(value.trim()),
            Self::Amount(way, or_same, than) => match amounts.compare(column, value, than) {
                Some(found) => found == *way || (*or_same && found == Ordering::Equal),
                None => false,
            },
        }
    }
}

/// `input` in its words, and whether each is in quotes, and so nothing but text.
fn parts(input: &str) -> Vec<(String, bool)> {
    let mut parts = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&first) = chars.peek() {
        if first.is_whitespace() {
            chars.next();
            continue;
        }
        let plain = first == '"';
        let (mut text, mut quoted) = (String::new(), false);
        while let Some(c) = chars.next_if(|c| quoted || !c.is_whitespace()) {
            match c {
                '"' => quoted = !quoted,
                _ => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push((text, plain));
        }
    }
    parts
}

/// The column that `text` asks, by its name in `names` or its number after a `#`, the sign and the rest.
fn of_column<'a>(text: &'a str, names: &[String]) -> Option<(usize, &'static str, &'a str)> {
    // The first sign whose left side is a column: a name may have a `:` of its own.
    let signs = text.char_indices().filter_map(|(at, _)| {
        let sign = SIGNS
            .into_iter()
            .find(|sign| text[at..].starts_with(sign))?;
        Some((at, sign))
    });
    signs.into_iter().find_map(|(at, sign)| {
        let name = &text[..at];
        let named = || names.iter().position(|it| it == name);
        let loose = || {
            names
                .iter()
                .position(|it| it.to_lowercase() == name.to_lowercase())
        };
        let number = || {
            name.strip_prefix('#')?
                .parse::<usize>()
                .ok()?
                .checked_sub(1)
        };
        let column = named().or_else(loose).or_else(number)?;
        Some((column, sign, &text[at + sign.len()..]))
    })
}

fn asked(sign: &str, text: &str) -> Option<Ask> {
    let amount = |way, or_same| Some(Ask::Amount(way, or_same, text.to_owned()));
    match sign {
        ":" => Some(Ask::Has(pattern(text, false)?)),
        "=" => Some(Ask::Is(pattern(text, true)?)),
        ">" => amount(Ordering::Greater, false),
        ">=" => amount(Ordering::Greater, true),
        "<" => amount(Ordering::Less, false),
        _ => amount(Ordering::Less, true),
    }
}

/// What finds `text` as it is written, in both kinds of letters if it has no capital; `whole` if it is to be all.
fn pattern(text: &str, whole: bool) -> Option<Regex> {
    let escaped = regex::escape(text);
    let pattern = if whole {
        format!("^(?:{escaped})$")
    } else {
        escaped
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!text.chars().any(char::is_uppercase))
        .build()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::super::Separator;
    use super::*;

    fn rows(input: &str) -> Vec<usize> {
        let names = ["shop", "item", "price", "at:time"].map(str::to_owned);
        let rows: [&[&str]; 6] = [
            &["Shibuya", "Green tea", "1,200", "9:05"],
            &["Shibuya", "coffee", "980", "10:30"],
            &["Sapporo", "green apple", "300", ""],
            &["Sapporo", "", "n/a", "10:00"],
            &["Kobe", "tea, hot", "1,200"],
            &["札幌", "紅茶", "-5"],
        ];
        let mut amounts = Amounts::default();
        rows.iter()
            .for_each(|row| amounts.take(row, Separator::Comma));
        amounts.settle(Separator::Comma);
        let words = Words::read(input, &names);
        (1..=6)
            .filter(|at| words.take(rows[at - 1], &amounts))
            .collect()
    }

    #[test]
    fn words_find_rows() {
        for (input, found) in [
            ("", vec![1, 2, 3, 4, 5, 6]),
            ("tea", vec![1, 5]),
            ("TEA", vec![]),
            ("Green", vec![1]),
            ("green", vec![1, 3]),
            ("tea shib", vec![1]),
            ("!tea", vec![2, 3, 4, 6]),
            ("sapporo !green", vec![4]),
            ("\"green tea\"", vec![1]),
            ("\"tea, hot\"", vec![5]),
            ("茶", vec![6]),
            ("1,200", vec![1, 5]),
            ("!", vec![]),
            ("a.b", vec![]),
        ] {
            assert_eq!(rows(input), found, "{input:?}");
        }
    }

    #[test]
    fn a_word_may_ask_one_column() {
        for (input, found) in [
            ("item:tea", vec![1, 5]),
            ("shop:tea", vec![]),
            ("Shop:kobe", vec![5]),
            ("#2:tea", vec![1, 5]),
            ("#9:x", vec![]),
            ("item=coffee", vec![2]),
            ("item=", vec![4]),
            ("!item=", vec![1, 2, 3, 5, 6]),
            ("price>980", vec![1, 5]),
            ("price>=980", vec![1, 2, 5]),
            ("price<300", vec![6]),
            ("price<=1,200 price>0", vec![1, 2, 3, 5]),
            ("price=1,200", vec![1, 5]),
            ("at:time:10", vec![2, 4]),
            // No column: a word as any other.
            ("9:05", vec![1]),
            ("\"item:tea\"", vec![]),
            ("price>lots", vec![]),
        ] {
            assert_eq!(rows(input), found, "{input:?}");
        }
    }
}
