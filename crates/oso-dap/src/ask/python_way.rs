//! Whether a text of Python's is a way to a value: a name, its fields and its indexes, `cart.items[0].price`.
//!
//! Must not depend on: an adapter, or what the names mean.
//!
//! - It says what may stand in a look, and not what may not: a call can hide in a text between quotes, `f"{f()}"`, and
//!   an assignment in brackets, `[a := 1]`.
//! - An index is a way of its own, a number, a slice of numbers, or a text between plain quotes.

/// Whether all of `text` is one way.
pub(super) fn is_way(text: &str) -> bool {
    way(text) == Some("")
}

/// What follows the way that `text` begins with.
fn way(text: &str) -> Option<&str> {
    let mut rest = name(text)?;
    loop {
        rest = if let Some(field) = rest.strip_prefix('.') {
            name(field)?
        } else if let Some(inside) = rest.strip_prefix('[') {
            index(inside)?.strip_prefix(']')?
        } else {
            return Some(rest);
        };
    }
}

/// What follows the name that `text` begins with.
fn name(text: &str) -> Option<&str> {
    let begins = |c: char| c.is_alphabetic() || c == '_';
    let rest = text.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
    text.starts_with(begins).then_some(rest)
}

/// What follows the index that `text` begins with.
fn index(text: &str) -> Option<&str> {
    let first = text.chars().next()?;
    if matches!(first, '"' | '\'') {
        return quoted(&text[1..], first);
    }
    let numbers = |c: char| c.is_ascii_digit() || matches!(c, '-' | ':');
    if numbers(first) {
        return Some(text.trim_start_matches(numbers));
    }
    way(text)
}

/// What follows the text up to its end, the first `quote` with no backslash before it.
fn quoted(text: &str, quote: char) -> Option<&str> {
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == quote {
            return Some(&text[at + 1..]);
        }
        if c == '\\' {
            chars.next();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fields_and_indexes_are_a_way() {
        for text in [
            "total",
            "self._items",
            "cart.items[0].price",
            "grid[i][j].x",
            "prices['tea']",
            "prices[\"it's\"][-1]",
            "prices['it\\'s (new)']",
            "nums[1:3]",
            "by[key.name]",
            "\u{5024}.\u{540d}\u{524d}",
        ] {
            assert!(is_way(text), "{text}");
        }
    }

    #[test]
    fn nothing_that_python_would_do_more_for_is_one() {
        for text in [
            "",
            "f()",
            "cart.total()",
            "a[f()]",
            "a[f(1)].b",
            "f\"{f()}\"",
            "a[f\"{f()}\"]",
            "a['x' + f()]",
            "a['''x'''f()]",
            "[a := 1]",
            "a[(b := 1)]",
            "a[b := 1]",
            "(a)",
            "a + b",
            "a.b # f()",
            "not a",
            "await a",
            "a.",
            "a[",
            "a[0",
            "a['x",
            "a['x\\",
            "a[]",
            "1",
            ".a",
            "a, b",
            "a b",
        ] {
            assert!(!is_way(text), "{text}");
        }
    }
}
