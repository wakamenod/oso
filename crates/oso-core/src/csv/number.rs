//! Which fields of a text in columns are numbers (ADR 0384).
//!
//! Must not depend on: anything of the editor's; it reads a field's bytes.

/// Whether a field is a number as people write them: `12`, `-3.5`, `1,234,567`, `12%`, `1e-6`, with
/// blanks around it or none. A date is none, nor is a code that starts with a zero, such as `007` or a
/// telephone number, whose digits mean no amount. Where a `separator` is a semicolon, which is for files
/// whose numbers have a comma for the point, `0,5` and `1.234,5` are numbers too.
pub(super) fn is_number(field: &[u8], separator: u8) -> bool {
    is_amount(field, b',', b'.') || (separator == b';' && is_amount(field, b'.', b','))
}

/// Whether `field` is a number whose groups of three are parted by `group` and its fraction by `point`.
pub(super) fn is_amount(field: &[u8], group: u8, point: u8) -> bool {
    let text = field.trim_ascii();
    let text = text.strip_suffix(b"%").unwrap_or(text);
    let text = match text {
        [b'-' | b'+', rest @ ..] => rest,
        _ => text,
    };
    let whole = digits(text);
    let grouped = groups(text, whole, group);
    let (whole, mut rest) = (&text[..whole], &text[grouped..]);
    if whole.len() > 1 && whole[0] == b'0' {
        return false;
    }
    let mut any = !whole.is_empty();
    if let Some(after) = rest.strip_prefix(&[point]) {
        let part = digits(after);
        any |= part > 0;
        rest = &after[part..];
    }
    if let [b'e' | b'E', after @ ..] = rest {
        let after = match after {
            [b'-' | b'+', after @ ..] => after,
            _ => after,
        };
        let part = digits(after);
        if part == 0 {
            return false;
        }
        rest = &after[part..];
    }
    any && rest.is_empty()
}

/// How many digits `text` starts with.
fn digits(text: &[u8]) -> usize {
    let end = text.iter().position(|byte| !byte.is_ascii_digit());
    end.unwrap_or(text.len())
}

/// Where the groups of three, each after a `group`, that follow the first `whole` digits end, `whole` if there are none.
fn groups(text: &[u8], whole: usize, group: u8) -> usize {
    let mut end = whole;
    if (1..=3).contains(&whole) {
        while text.get(end) == Some(&group) && digits(&text[end + 1..]) == 3 {
            end += 4;
        }
    }
    end
}
