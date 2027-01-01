//! A field's value as text to edit, and a value as a field (ADR 0384, step 6): which quotes it needs, and where a
//! place in one is in the other.
//!
//! Must not depend on: `buffer` or `editor`.
//!
//! - A value written and read again is the same value, whatever it holds.
//! - Line breaks stay as they are, `\r\n` and `\n` too: a quoted field may have either.

use super::Separator;

/// A stretch that a field and its value share: where it starts in each, and its length.
type Shared = (usize, usize, usize);

/// What a field and its value share: the stretches inside its quotes, or all of a field with none, in order; the
/// last, perhaps empty, ends where the closing quote is. Then what follows that, which is the field's, though no
/// file should have it.
struct Stretches {
    within: Vec<Shared>,
    after: Option<Shared>,
}

/// The stretches of `field`; none if its quote is never closed.
fn stretches(field: &str) -> Option<Stretches> {
    if !field.starts_with('"') {
        return Some(Stretches {
            within: Vec::from([(0, 0, field.len())]),
            after: None,
        });
    }
    let mut within = Vec::new();
    let (mut at, mut value) = (1, 0);
    loop {
        let quote = at + field[at..].find('"')?;
        // The first of `""` is the value's.
        let doubled = field[quote + 1..].starts_with('"');
        let len = quote - at + usize::from(doubled);
        within.push((at, value, len));
        value += len;
        if !doubled {
            let rest = field.len() - quote - 1;
            return Some(Stretches {
                within,
                after: (rest > 0).then_some((quote + 1, value, rest)),
            });
        }
        at = quote + 2;
    }
}

/// The value of `field`, without the quotes around it and with each `""` in them one, and where `at`, an offset
/// in the field, is in it. None if the field's quote is never closed, so that no one can say where it ends.
pub(crate) fn read_value(field: &str, at: usize) -> Option<(String, usize)> {
    let Stretches { within, after } = stretches(field)?;
    let all = || within.iter().chain(&after);
    let value = all()
        .map(|&(from, _, len)| &field[from..from + len])
        .collect();
    let near = all().rev().find(|(from, ..)| *from <= at);
    let at = near.map_or(0, |&(from, value, len)| value + (at - from).min(len));
    Some((value, at))
}

/// Where `at`, an offset in the value of `field`, is in the field: past both halves of a `""`, and at the value's
/// end before the closing quote.
pub(crate) fn place_in_field(field: &str, at: usize) -> usize {
    let Some(Stretches { within, after }) = stretches(field) else {
        return field.len();
    };
    let near = (after.iter().filter(|(_, value, _)| at > *value))
        .chain(within.iter().rev().filter(|(_, value, _)| at >= *value))
        .next();
    near.map_or(field.len(), |&(from, value, _)| from + (at - value))
}

/// `value` as a field of a text with this `separator`, and where `at`, an offset in it, is there: with quotes
/// around it if it is to keep them, `quoted`, or needs them.
pub(crate) fn write_value(
    value: &str,
    at: usize,
    (separator, quoted): (Separator, bool),
) -> (String, usize) {
    let marks = ['"', '\n', '\r', char::from(separator.byte())];
    if !quoted && !value.contains(marks) {
        return (value.to_owned(), at);
    }
    let mut field = String::with_capacity(value.len() + 2);
    field.push('"');
    let before = |at: usize| {
        value.as_bytes()[..at]
            .iter()
            .filter(|&&b| b == b'"')
            .count()
    };
    for part in value.split_inclusive('"') {
        field.push_str(part);
        if part.ends_with('"') {
            field.push('"');
        }
    }
    field.push('"');
    (field, 1 + at + before(at))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::{Cells, value};
    use super::*;

    #[test]
    fn a_value_has_none_of_the_quotes_and_a_place_in_it() {
        for (field, at, value, in_value) in [
            ("tea", 2, "tea", 2),
            ("\"tea\"", 0, "tea", 0),
            ("\"tea\"", 1, "tea", 0),
            ("\"tea\"", 5, "tea", 3),
            ("\"a \"\"b\"\" c\"", 5, "a \"b\" c", 3),
            ("5\" pipe", 2, "5\" pipe", 2),
            ("\"a\"b", 4, "ab", 2),
            ("", 0, "", 0),
            ("\"\"", 1, "", 0),
            ("\"a\r\nb\"", 4, "a\r\nb", 3),
        ] {
            assert_eq!(
                read_value(field, at),
                Some((value.to_owned(), in_value)),
                "{field}"
            );
        }
        assert_eq!(read_value("\"open", 2), None);
        assert_eq!(read_value("\"open\"\"", 2), None);
    }

    #[test]
    fn a_value_gets_quotes_where_it_needs_them_or_had_them() {
        let comma = Separator::Comma;
        for (value, quoted, field, at) in [
            ("tea", false, "tea", 3),
            ("tea", true, "\"tea\"", 4),
            ("a,b", false, "\"a,b\"", 4),
            ("a;b", false, "a;b", 3),
            ("say \"x\"", false, "\"say \"\"x\"\"\"", 10),
            ("a\nb", false, "\"a\nb\"", 4),
            ("a\r\nb", false, "\"a\r\nb\"", 5),
            (" blank ", false, " blank ", 7),
            ("", false, "", 0),
            ("", true, "\"\"", 1),
        ] {
            let written = write_value(value, value.len(), (comma, quoted));
            assert_eq!(written, (field.to_owned(), at), "{value:?}");
        }
        assert_eq!(
            write_value("a\tb", 0, (Separator::Tab, false)).0,
            "\"a\tb\""
        );
    }

    proptest! {
        /// Whatever a value holds, it comes back from the field it is written as, which is one field of its row,
        /// and a place in it does too.
        #[test]
        fn a_value_written_and_read_is_the_same(
            value in "[a茶 \",;\t|\r\n]{0,12}",
            quoted: bool,
            at in 0usize..40,
            separator in prop::sample::select(Separator::ALL.to_vec()),
        ) {
            let at = (0..=at.min(value.len())).rev().find(|&at| value.is_char_boundary(at)).unwrap();
            let (field, place) = write_value(&value, at, (separator, quoted));
            prop_assert_eq!(read_value(&field, place), Some((value.clone(), at)));
            prop_assert_eq!(place_in_field(&field, at), place);
            prop_assert_eq!(&super::super::value(&field), &value);
            let mark = char::from(separator.byte());
            let row = format!("x{mark}{field}{mark}y\nz\n");
            let cells: Vec<_> = Cells::new(row.bytes(), 0, separator).collect();
            prop_assert_eq!(&row[cells[1].range.clone()], &field);
            prop_assert_eq!(&row[cells[2].range.clone()], "y");
        }

        /// A value is read as everything else reads it, and its places go to the field and back.
        #[test]
        fn a_field_s_value_is_what_the_reader_says(field in "(\"([a茶,\n]|\"\"){0,8}\"[ab]{0,2}|[a\"茶]{0,6})") {
            let closed = read_value(&field, 0);
            if let Some((read, _)) = closed {
                prop_assert_eq!(&read, &value(&field));
                for (at, _) in read.char_indices() {
                    let place = place_in_field(&field, at);
                    prop_assert!(field.is_char_boundary(place));
                    prop_assert_eq!(read_value(&field, place).unwrap().1, at);
                }
            }
        }
    }
}
