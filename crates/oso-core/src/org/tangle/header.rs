//! Header arguments, read as Org's Babel reads them: a string of `:key value` pairs split on a
//! space or tab before a colon, outside brackets and quotes; each value read as a number, Lisp,
//! a quoted string or plain text; and the merged arguments of a block, later ones winning.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Written from Org 9.8.10's observed behaviour; no Org Lisp is copied. Nothing is evaluated:
//! a value Org would evaluate is only recognised, so the caller can refuse it.

/// A header argument's value, as Org reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Value {
    /// Text, a quoted string's content once read.
    Text(String),
    /// A number, which Org reads as one: kept as written.
    Number(String),
    /// Lisp, which Org evaluates where it tangles: kept as written.
    Lisp(String),
    /// A quoted string with an escape this reader does not read.
    Escape(String),
}

/// One header argument: its key as written, colon included, and its value if it has one.
pub(super) type Arg = (String, Option<Value>);

/// Whether `s` holds a character other than a space, tab, line feed or carriage return.
pub(super) fn non_white(s: &str) -> bool {
    s.chars().any(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))
}

/// White space as Babel's argument patterns read it.
fn is_white(c: char) -> bool {
    matches!(c, ' ' | '\x0c' | '\t' | '\n' | '\r' | '\x0b')
}

/// The header arguments in `s`, in order.
pub(super) fn parse(s: &str) -> Vec<Arg> {
    if !non_white(s) {
        return Vec::new();
    }
    let mut args = Vec::new();
    for (index, piece) in split(s).into_iter().enumerate() {
        let arg = if index == 0 {
            piece
        } else {
            format!(":{piece}")
        };
        args.push(pair(&arg));
    }
    args
}

/// One argument's key and value: the first word followed by white space and more, else the
/// whole argument as a key with no value.
fn pair(arg: &str) -> Arg {
    let chars: Vec<(usize, char)> = arg.char_indices().collect();
    // The first word that white space and a word follow.
    let mut i = 0;
    while i < chars.len() {
        if is_white(chars[i].1) {
            i += 1;
            continue;
        }
        let key_start = i;
        while i < chars.len() && !is_white(chars[i].1) {
            i += 1;
        }
        let key_end = i;
        let mut j = i;
        // White space within the line: `.` reads no line break.
        while j < chars.len() && is_white(chars[j].1) {
            j += 1;
        }
        if j > key_end && j < chars.len() {
            let key = &arg[chars[key_start].0..byte(&chars, arg, key_end)];
            let from = chars[j].0;
            // The value runs to the line's end.
            let rest = &arg[from..];
            let rest = rest.split('\n').next().unwrap_or("");
            return (key.to_owned(), Some(read(chomp(rest))));
        }
        // A word with nothing after it on this line; the next word may still pair.
        i = j;
    }
    (chomp(arg).to_owned(), None)
}

/// The byte offset of the character at `index`, or the end.
fn byte(chars: &[(usize, char)], text: &str, index: usize) -> usize {
    chars.get(index).map_or(text.len(), |&(at, _)| at)
}

/// `s` without the white space it ends with.
fn chomp(s: &str) -> &str {
    s.trim_end_matches(is_white)
}

/// Splits on a space or tab followed by a colon, dropping both, outside balanced brackets and
/// double quotes.
fn split(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut result = Vec::new();
    let mut partial: Vec<char> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let past = i.checked_sub(1).map(|p| chars[p]);
        let next = chars[i];
        if matches!(past, Some(' ' | '\t')) && next == ':' {
            partial.pop();
            if !partial.is_empty() {
                result.push(partial.drain(..).collect());
            }
            i += 1;
        } else if matches!(next, '(' | '[') {
            // Everything to the bracket that balances it; only `(` opens again inside.
            let mut openings = vec![next];
            let mut j = i + 1;
            while !openings.is_empty() && j < chars.len() {
                match chars[j] {
                    '(' => openings.push('('),
                    ']' if openings.last() == Some(&'[') => {
                        openings.pop();
                    }
                    ')' if openings.last() == Some(&'(') => {
                        openings.pop();
                    }
                    _ => {}
                }
                j += 1;
            }
            if openings.is_empty() {
                partial.extend_from_slice(&chars[i..j]);
                i = j;
            } else {
                partial.push(next);
                i += 1;
            }
        } else if next == '"' && past != Some('\\') {
            // Everything to the next quote not after a backslash; the opening quote may be
            // the character before it.
            let close = (i..chars.len().saturating_sub(1))
                .find(|&k| chars[k] != '\\' && chars[k + 1] == '"');
            match close {
                Some(k) => {
                    partial.extend_from_slice(&chars[i..k + 2]);
                    i = k + 2;
                }
                None => {
                    partial.push('"');
                    i += 1;
                }
            }
        } else {
            partial.push(next);
            i += 1;
        }
    }
    if !partial.is_empty() {
        result.push(partial.into_iter().collect());
    }
    result
}

/// Reads a value as Org does: a number, Lisp, a quoted string, or text as written.
pub(super) fn read(cell: &str) -> Value {
    if !non_white(cell) {
        return Value::Text(cell.to_owned());
    }
    if is_number(cell) {
        return Value::Number(cell.to_owned());
    }
    if cell.starts_with(['(', '\'', '`', '[']) || cell == "*this*" {
        return Value::Lisp(cell.to_owned());
    }
    let trimmed = cell.trim_matches(|c: char| matches!(c, '\n') || c.is_whitespace());
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        match read_string(trimmed) {
            Some(Ok(text)) => return Value::Text(text),
            Some(Err(())) => return Value::Escape(cell.to_owned()),
            None => {}
        }
    }
    Value::Text(cell.to_owned())
}

/// A quoted string that is the whole of `s`, read: `None` when the quote closes before the
/// end, so the text stands as written; an error for an escape other than `\n`, `\t`, `\\`
/// and `\"`.
fn read_string(s: &str) -> Option<Result<String, ()>> {
    let mut out = String::new();
    let mut chars = s[1..].char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some((_, 'n')) => out.push('\n'),
                Some((_, 't')) => out.push('\t'),
                Some((_, '\\')) => out.push('\\'),
                Some((_, '"')) => out.push('"'),
                _ => return Some(Err(())),
            },
            '"' => {
                // The rest must be white space for the string to be the whole value.
                let rest = &s[1 + at + 1..];
                return rest.chars().all(char::is_whitespace).then_some(Ok(out));
            }
            c => out.push(c),
        }
    }
    None
}

/// Whether Lisp's reader reads `s` as a number, of the characters Org looks at for one.
pub(super) fn is_number(s: &str) -> bool {
    if s.is_empty()
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || b"e.+-".contains(&b))
    {
        return false;
    }
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    // An integer: digits, perhaps a dot.
    if digits(body.strip_suffix('.').unwrap_or(body)) {
        return true;
    }
    let (mantissa, exponent) = match body.split_once('e') {
        Some((m, e)) => (m, Some(e)),
        None => (body, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        // `1.5`, `.5`, and with an exponent `1.` too.
        Some((int, frac)) => {
            (int.is_empty() || digits(int))
                && (digits(frac) || (exponent.is_some() && frac.is_empty() && digits(int)))
        }
        None => exponent.is_some() && digits(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    mantissa_ok && exponent_ok
}

/// An integer as Lisp reads `s`, if it is one.
pub(super) fn integer(s: &str) -> Option<i64> {
    let body = s.strip_suffix('.').unwrap_or(s);
    let (negative, digits) = match body.as_bytes().first() {
        Some(b'-') => (true, &body[1..]),
        Some(b'+') => (false, &body[1..]),
        _ => (false, body),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: i64 = digits.parse().ok()?;
    Some(if negative { -value } else { value })
}
