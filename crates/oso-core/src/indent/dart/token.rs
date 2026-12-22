//! Dart's operators and the words and numbers between them (ADR 0343), told from the text alone.
//!
//! Must not depend on: `buffer`; it reads bytes.
//!
//! An operator is one only with a space after it, as `dart format` writes it: `-x`, `List<int>`
//! and `int?` hold none.

use super::super::pass::is_word_byte;
use super::Binding;

/// A token made of punctuation, no bracket among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operator {
    Binary(Binding),
    /// `=` and those such as `+=`.
    Assign,
    Arrow,
    Question,
    Colon,
    Cascade,
    /// `.` or `?.`.
    Dot,
    /// Anything an operand follows: a unary operator, `...`.
    Prefix,
}

/// The operators of several bytes, longest first.
const LONG: [(&[u8], Operator); 34] = [
    (b">>>=", Operator::Assign),
    (b"...?", Operator::Prefix),
    (b">>>", Operator::Binary(Binding::Shift)),
    (b"...", Operator::Prefix),
    (b"?..", Operator::Cascade),
    (b"<<=", Operator::Assign),
    (b">>=", Operator::Assign),
    (b"~/=", Operator::Assign),
    (b"??=", Operator::Assign),
    (b"=>", Operator::Arrow),
    (b"==", Operator::Binary(Binding::Equality)),
    (b"!=", Operator::Binary(Binding::Equality)),
    (b"<=", Operator::Binary(Binding::Relational)),
    (b">=", Operator::Binary(Binding::Relational)),
    (b"&&", Operator::Binary(Binding::And)),
    (b"||", Operator::Binary(Binding::Or)),
    (b"??", Operator::Binary(Binding::IfNull)),
    (b"<<", Operator::Binary(Binding::Shift)),
    (b">>", Operator::Binary(Binding::Shift)),
    (b"~/", Operator::Binary(Binding::Multiplicative)),
    (b"..", Operator::Cascade),
    (b"?.", Operator::Dot),
    (b"+=", Operator::Assign),
    (b"-=", Operator::Assign),
    (b"*=", Operator::Assign),
    (b"/=", Operator::Assign),
    (b"%=", Operator::Assign),
    (b"&=", Operator::Assign),
    (b"|=", Operator::Assign),
    (b"^=", Operator::Assign),
    (b"++", Operator::Prefix),
    (b"--", Operator::Prefix),
    (b"&", Operator::Binary(Binding::BitAnd)),
    (b"|", Operator::Binary(Binding::BitOr)),
];

/// The operator `text` starts with, and its length. One between operands with no space after it
/// is a prefix's, a type's or a name's.
pub(super) fn operator(text: &[u8]) -> Option<(Operator, usize)> {
    let long = LONG.iter().find(|(bytes, _)| text.starts_with(bytes));
    let (operator, len) = match long {
        Some(&(bytes, operator)) => (operator, bytes.len()),
        None => {
            let operator = match text.first()? {
                b'=' => Operator::Assign,
                b'?' => Operator::Question,
                b':' => Operator::Colon,
                b'.' => Operator::Dot,
                b'<' | b'>' => Operator::Binary(Binding::Relational),
                b'^' => Operator::Binary(Binding::BitXor),
                b'+' | b'-' => Operator::Binary(Binding::Additive),
                b'*' | b'/' | b'%' => Operator::Binary(Binding::Multiplicative),
                b'!' | b'~' | b'#' => Operator::Prefix,
                _ => return None,
            };
            (operator, 1)
        }
    };
    let spaced = matches!(text.get(len), None | Some(b' ' | b'\t' | b'\r'));
    let operator = match operator {
        Operator::Binary(_) | Operator::Question if !spaced => Operator::Prefix,
        operator => operator,
    };
    Some((operator, len))
}

/// How long the word or number `rest` starts with is: a number with its fraction and exponent.
pub(super) fn word_len(rest: &[u8]) -> usize {
    let word = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|&&byte| is_word_byte(byte) || byte == b'$')
            .count()
    };
    let mut len = word(0);
    if !rest[0].is_ascii_digit() {
        return len.max(1);
    }
    let digit = |at: usize| rest.get(at).is_some_and(u8::is_ascii_digit);
    if rest.get(len) == Some(&b'.') && digit(len + 1) {
        len += 1 + word(len + 1);
    }
    let exponent = matches!(rest[len - 1], b'e' | b'E') && !rest.starts_with(b"0x");
    if exponent && matches!(rest.get(len), Some(b'+' | b'-')) && digit(len + 1) {
        len += 1 + word(len + 1);
    }
    len
}
