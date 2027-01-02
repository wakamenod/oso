//! How the values of a column are ordered (ADR 0384, step 7), and sorting by that in a way that can be stopped.
//!
//! Must not depend on: `buffer`, `editor` or threads; it reads a column's fields.
//!
//! - **A column goes by amount** if more than half of its values are numbers and none is a code, which starts
//!   with a zero as `007` does: an `n/a` among prices leaves them prices. What is no number there goes after
//!   the numbers, as text.
//! - **Any other goes as text,** each run of digits in it as a number, so that `file2` is before `file10`.
//!   Capitals and small letters are alike, and so are hiragana and katakana, and full-width and half-width
//!   forms; where only that differs, the characters decide. Kanji go by their code.
//! - **An empty value is after all others,** whichever way the column is sorted, and equal values keep the order
//!   they had.

use std::cmp::Ordering;

use super::{Separator, number, value};

/// Which way a column is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    Down,
}

/// How the numbers of a column are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Style {
    group: u8,
    point: u8,
}

impl Style {
    /// `1,234.5`.
    const POINT: Self = Self {
        group: b',',
        point: b'.',
    };
    /// `1.234,5`, as in files whose separator is a semicolon.
    const COMMA: Self = Self {
        group: b'.',
        point: b',',
    };

    fn reads(self, text: &[u8]) -> bool {
        number::is_amount(text, self.group, self.point)
    }
}

/// How a column is ordered: by amount, with numbers written in one style first, or as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kind {
    amounts: Option<(Style, Style)>,
}

/// What a pass over a column's values counts, to say its [`Kind`].
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    values: usize,
    numbers: usize,
    codes: usize,
    /// Those that are numbers in one style alone.
    point: usize,
    comma: usize,
}

impl Seen {
    /// Counts `text`, a value.
    pub(super) fn take(&mut self, text: &str, separator: Separator) {
        let text = text.trim().as_bytes();
        if text.is_empty() {
            return;
        }
        self.values += 1;
        let point = Style::POINT.reads(text);
        let comma = separator == Separator::Semicolon && Style::COMMA.reads(text);
        self.numbers += usize::from(point || comma);
        self.point += usize::from(point && !comma);
        self.comma += usize::from(comma && !point);
        let code = text.len() > 1 && text[0] == b'0' && text.iter().all(u8::is_ascii_digit);
        self.codes += usize::from(code);
    }

    pub(super) fn kind(self, separator: Separator) -> Kind {
        let amounts = self.codes == 0 && self.numbers * 2 > self.values;
        // `1.234` may be either in a file of semicolons: as the column's others are, or as such files have it.
        let comma = separator == Separator::Semicolon && self.comma >= self.point;
        let styles = match comma {
            true => (Style::COMMA, Style::POINT),
            false => (Style::POINT, Style::COMMA),
        };
        Kind {
            amounts: amounts.then_some(styles),
        }
    }
}

/// The value of one row: where it is in the rows' order as they were, and what it is compared by. As small as it
/// gets, as a sort holds one a row, twice.
#[derive(Clone, Copy, Debug)]
pub(super) struct Item {
    /// Its amount as far as 64 bits hold it, or the first bytes of what [`fold`] makes of its text. The rest is
    /// looked up where that is alike.
    first: u64,
    pub(super) row: u32,
    /// Where the rest of it is in [`Column::rest`], and its length, which is none for an amount that `first` holds
    /// whole.
    at: u32,
    len: u32,
}

/// Set in [`Item::len`] for a text, which goes after all amounts. Columns are far shorter than it.
const TEXT: u32 = 1 << 31;

impl Item {
    fn is_text(&self) -> bool {
        self.len & TEXT != 0
    }

    /// Whether two with the same `first` may differ still.
    fn has_more(&self) -> bool {
        self.len != 0
    }
}

/// The values of a column, to sort its rows by.
pub(super) struct Column {
    kind: Kind,
    separator: Separator,
    /// What the heads leave out, one value's after another's: an amount's text, or a folded text, a zero byte
    /// and the text as it is.
    rest: Vec<u8>,
}

impl Column {
    pub(super) fn new(kind: Kind, separator: Separator) -> Self {
        Self {
            kind,
            separator,
            rest: Vec::new(),
        }
    }

    /// The value `text` of row `row`; none for an empty one, which goes last.
    pub(super) fn item(&mut self, row: u32, text: &str) -> Option<Item> {
        if text.trim().is_empty() {
            return None;
        }
        let at = self.rest.len();
        let amount = (self.kind.amounts).and_then(|styles| amount(text, styles, self.separator));
        let (first, text) = if let Some((first, more)) = amount {
            if more {
                self.rest.extend_from_slice(text.trim().as_bytes());
            }
            (first, 0)
        } else {
            fold(text, &mut self.rest);
            let mut first = [0; 8];
            let held = (self.rest.len() - at).min(8);
            first[..held].copy_from_slice(&self.rest[at..at + held]);
            self.rest.push(0);
            self.rest.extend_from_slice(text.as_bytes());
            (u64::from_be_bytes(first), TEXT)
        };
        let len = u32::try_from(self.rest.len() - at).ok()?;
        Some(Item {
            first,
            row,
            at: u32::try_from(at).ok()?,
            len: (len < TEXT).then_some(len | text)?,
        })
    }

    fn rest(&self, item: &Item) -> &[u8] {
        let at = item.at as usize;
        &self.rest[at..at + (item.len & !TEXT) as usize]
    }

    /// How `a` and `b` are ordered, going up.
    pub(super) fn compare(&self, a: &Item, b: &Item) -> Ordering {
        let firsts = (a.is_text().cmp(&b.is_text())).then(a.first.cmp(&b.first));
        if firsts != Ordering::Equal || !(a.has_more() || b.has_more()) {
            return firsts;
        }
        if a.is_text() {
            return self.rest(a).cmp(self.rest(b));
        }
        // Of two amounts that 64 bits hold alike, one with few digits is what they hold.
        let (a, b) = (self.exact(a), self.exact(b));
        a.cmp(&b)
    }

    fn exact(&self, item: &Item) -> Exact {
        match (item.has_more(), self.kind.amounts) {
            (true, Some(styles)) => Exact::of(self.rest(item), styles, self.separator),
            _ => Exact::of_held(f64::from_bits(unordered(item.first))),
        }
    }
}

/// The bits of `amount`, so that they compare as it does.
fn ordered(amount: f64) -> u64 {
    // One zero.
    let bits = if amount == 0.0 { 0 } else { amount.to_bits() };
    match bits >> 63 {
        0 => bits | 1 << 63,
        _ => !bits,
    }
}

fn unordered(bits: u64) -> u64 {
    match bits >> 63 {
        0 => !bits,
        _ => bits & !(1 << 63),
    }
}

/// The plain digits of a number: without blanks, a `%`, its groups' marks and a `+`, and with a `.`. None if it is
/// none in the styles a file of this `separator` may have.
fn plain(text: &str, (first, other): (Style, Style), separator: Separator) -> Option<String> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let style = if first.reads(bytes) {
        first
    } else if separator == Separator::Semicolon && other.reads(bytes) {
        other
    } else {
        return None;
    };
    let text = text.strip_suffix('%').unwrap_or(text);
    let text = text.strip_prefix('+').unwrap_or(text);
    let kept = text.bytes().filter(|&byte| byte != style.group);
    Some(
        kept.map(|byte| {
            if byte == style.point {
                '.'
            } else {
                char::from(byte)
            }
        })
        .collect(),
    )
}

/// The amount of `text` in bits that compare as amounts do, and whether it has more digits than they hold.
fn amount(text: &str, styles: (Style, Style), separator: Separator) -> Option<(u64, bool)> {
    let plain = plain(text, styles, separator)?;
    let amount: f64 = plain.parse().ok()?;
    let digits = plain.bytes().filter(u8::is_ascii_digit).count();
    let small = amount == 0.0 && plain.bytes().any(|byte| matches!(byte, b'1'..=b'9'));
    Some((
        ordered(amount),
        digits > 15 || small || amount.is_infinite(),
    ))
}

/// A number with all its digits: its sign, the power of ten of its first digit, and its digits with no zeros at
/// either end.
#[derive(Debug, PartialEq, Eq)]
struct Exact {
    negative: bool,
    /// None for zero.
    power: Option<i64>,
    digits: Vec<u8>,
}

impl Exact {
    fn of(text: &[u8], styles: (Style, Style), separator: Separator) -> Self {
        let text = std::str::from_utf8(text).unwrap_or_default();
        Self::of_plain(&plain(text, styles, separator).unwrap_or_default())
    }

    fn of_held(amount: f64) -> Self {
        Self::of_plain(&format!("{amount}"))
    }

    fn of_plain(text: &str) -> Self {
        let (negative, text) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (digits, power) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
        let sign = if power.starts_with('-') {
            i64::MIN / 4
        } else {
            i64::MAX / 4
        };
        let power = power
            .parse()
            .map_or(sign, |power: i64| power.clamp(i64::MIN / 4, i64::MAX / 4));
        let whole = digits.find('.').unwrap_or(digits.len()) as i64;
        let mut digits: Vec<u8> = digits.bytes().filter(|&byte| byte != b'.').collect();
        let zeros = digits.iter().take_while(|&&digit| digit == b'0').count();
        digits.drain(..zeros);
        while digits.last() == Some(&b'0') {
            digits.pop();
        }
        Self {
            negative: negative && !digits.is_empty(),
            power: (!digits.is_empty()).then(|| power + whole - zeros as i64),
            digits,
        }
    }
}

impl PartialOrd for Exact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Exact {
    fn cmp(&self, other: &Self) -> Ordering {
        let sign = |it: &Self| match (it.power, it.negative) {
            (None, _) => 0,
            (_, true) => -1,
            (_, false) => 1,
        };
        let size = || (self.power, &self.digits).cmp(&(other.power, &other.digits));
        sign(self)
            .cmp(&sign(other))
            .then_with(|| match self.negative {
                true => size().reverse(),
                false => size(),
            })
    }
}

/// Adds to `out` what `text` is compared by as text: its characters with what does not count taken off, and each
/// run of digits as its length and its digits without zeros in front.
fn fold(text: &str, out: &mut Vec<u8>) {
    let mut chars = text.trim().chars().map(width).peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut digits = Vec::from([c as u8]);
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                digits.push(digit as u8);
            }
            let zeros = digits.iter().take_while(|&&digit| digit == b'0').count();
            let digits = &digits[zeros..];
            // Where a digit stands among characters, then how many, so that a longer number is the larger.
            out.push(b'0');
            out.extend(std::iter::repeat_n(u8::MAX, digits.len() / 255));
            out.push((digits.len() % 255) as u8);
            out.extend_from_slice(digits);
            continue;
        }
        let c = match c {
            // A half-width kana and its voice mark are two characters, a full-width one is one.
            '\u{ff66}'..='\u{ff9d}' => {
                let kana = HALF_WIDTH[(u32::from(c) - 0xff66) as usize];
                let voiced = |by: u32| char::from_u32(u32::from(kana) + by).unwrap_or(kana);
                if chars.next_if_eq(&'\u{ff9e}').is_some() {
                    if kana == 'う' { 'ゔ' } else { voiced(1) }
                } else if chars.next_if_eq(&'\u{ff9f}').is_some() {
                    voiced(2)
                } else {
                    kana
                }
            }
            // Katakana as hiragana.
            '\u{30a1}'..='\u{30f6}' => char::from_u32(u32::from(c) - 0x60).unwrap_or(c),
            _ => c,
        };
        for c in c.to_lowercase() {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}

/// The half-width form of a full-width letter, digit, sign or blank.
fn width(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

/// The hiragana of the half-width kana from U+FF66 to U+FF9D, one each.
const HALF_WIDTH: [char; 56] = [
    'を', 'ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ', 'ゃ', 'ゅ', 'ょ', 'っ', 'ー', 'あ', 'い', 'う', 'え', 'お',
    'か', 'き', 'く', 'け', 'こ', 'さ', 'し', 'す', 'せ', 'そ', 'た', 'ち', 'つ', 'て', 'と', 'な',
    'に', 'ぬ', 'ね', 'の', 'は', 'ひ', 'ふ', 'へ', 'ほ', 'ま', 'み', 'む', 'め', 'も', 'や', 'ゆ',
    'よ', 'ら', 'り', 'る', 'れ', 'ろ', 'わ', 'ん',
];

/// How many items are sorted or merged between two looks at whether to stop.
const STRIDE: usize = 1 << 15;

/// Sorts `items` by `compare`, equal ones as they were. False, with them in some order, once `stop` says so.
pub(super) fn sort_unless(
    items: &mut Vec<Item>,
    compare: impl Fn(&Item, &Item) -> Ordering,
    stop: &dyn Fn() -> bool,
) -> bool {
    for part in items.chunks_mut(STRIDE) {
        if stop() {
            return false;
        }
        part.sort_by(&compare);
    }
    let mut sorted = STRIDE;
    let mut merged = Vec::with_capacity(if items.len() > STRIDE { items.len() } else { 0 });
    while sorted < items.len() {
        merged.clear();
        for pair in items.chunks(2 * sorted) {
            let (mut left, mut right) = pair.split_at(sorted.min(pair.len()));
            // Two parts that are in order already, as in a file sorted before, go as they are.
            if let (Some(last), Some(first)) = (left.last(), right.first())
                && compare(last, first) != Ordering::Greater
            {
                merged.extend_from_slice(pair);
                continue;
            }
            while let (Some(a), Some(b)) = (left.first(), right.first()) {
                if merged.len() % STRIDE == 0 && stop() {
                    return false;
                }
                // Of equal ones the left first.
                if compare(a, b) == Ordering::Greater {
                    merged.push(*b);
                    right = &right[1..];
                } else {
                    merged.push(*a);
                    left = &left[1..];
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        std::mem::swap(items, &mut merged);
        sorted *= 2;
    }
    !stop()
}

/// How the numbers of each column are read, for a word that asks for an amount.
#[derive(Default)]
pub(super) struct Amounts {
    seen: Vec<Seen>,
    kinds: Vec<Kind>,
    separator: Option<Separator>,
}

impl Amounts {
    /// Counts the values of a row.
    pub(super) fn take(&mut self, values: &[&str], separator: Separator) {
        if self.seen.len() < values.len() {
            self.seen.resize(values.len(), Seen::default());
        }
        for (seen, value) in self.seen.iter_mut().zip(values) {
            seen.take(value, separator);
        }
    }

    /// Says the kinds of the columns, once all rows are counted.
    pub(super) fn settle(&mut self, separator: Separator) {
        self.kinds = self.seen.iter().map(|seen| seen.kind(separator)).collect();
        self.separator = Some(separator);
    }

    /// How the amount of `value` in column `column` is to that of `than`; none if one has none.
    pub(super) fn compare(&self, column: usize, value: &str, than: &str) -> Option<Ordering> {
        let separator = self.separator?;
        let kind = self.kinds.get(column)?;
        // A word asks for amounts in a column that is ordered as text too.
        let styles = (kind.amounts).unwrap_or((Style::POINT, Style::COMMA));
        let exact = |text| Some(Exact::of_plain(&plain(text, styles, separator)?));
        Some(exact(value)?.cmp(&exact(than)?))
    }
}

/// The text a field's value is ordered by: the value itself, or the field where that is the same.
pub(super) fn text_of<'a>(field: &'a str, room: &'a mut String) -> &'a str {
    if field.starts_with('"') {
        *room = value(field);
        return room;
    }
    field
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
