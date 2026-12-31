//! The text whose value the person looks at with a key in the code (ADR 0371): what is selected, or the name
//! under the cursor with the way to it, `cart.price` with the cursor on `price`.
//!
//! Must not depend on: the editor's state or a debugger.
//!
//! - It is read from the line alone. What it names is LLDB's to find, and a look runs nothing, so a word
//!   in a comment costs a refusal.
//! - A way with a call in it is no way to a value: it is refused here, with the key that can work it out.

/// Said where there is no name.
pub(super) const NO_NAME: &str = "No name of a value here";
/// Said of a way with a call in it.
pub(super) const CALL: &str = "A call has to be worked out: C-c b x does";

/// The name around the byte `at` of `line`, with the names, the indexes and the signs before it that lead to
/// it, or why there is none.
pub(super) fn name_at(line: &str, at: usize) -> Result<&str, &'static str> {
    let at = line.floor_char_boundary(at.min(line.len()));
    let after = line[at..].find(|c| !is_word(c));
    let end = after.map_or(line.len(), |len| at + len);
    let mut start = word_start(line, at);
    if start == end {
        return Err(NO_NAME);
    }
    if line[end..].starts_with(['(', '!']) && !line[end..].starts_with("!=") {
        return Err(CALL);
    }
    while let Some(before) = before_sign(&line[..start]) {
        start = way_start(before)?;
    }
    if line[start..].starts_with(|c: char| c.is_numeric()) {
        return Err(NO_NAME);
    }
    Ok(&line[start..end])
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The start of the word that ends at `end`, which is `end` if none does.
fn word_start(line: &str, end: usize) -> usize {
    line[..end].trim_end_matches(is_word).len()
}

/// `text` without the sign at its end that leads to a part, if one is there. `..` is a range's.
fn before_sign(text: &str) -> Option<&str> {
    (text.strip_suffix("->"))
        .or_else(|| text.strip_suffix("::"))
        .or_else(|| text.strip_suffix('.').filter(|text| !text.ends_with('.')))
}

/// The start of the name that ends `text`, with the indexes behind it.
fn way_start(text: &str) -> Result<usize, &'static str> {
    let mut rest = text;
    while let Some(inside) = rest.strip_suffix(']') {
        rest = &inside[..inside.rfind('[').ok_or(NO_NAME)?];
        if inside[rest.len()..].contains(['(', ']']) {
            return Err(CALL);
        }
    }
    match word_start(rest, rest.len()) {
        _ if rest.ends_with([')', '?']) => Err(CALL),
        start if start == rest.len() => Err(NO_NAME),
        start => Ok(start),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name at the `|` in `line`.
    fn at(line: &str) -> Result<String, &'static str> {
        let cursor = line.find('|').unwrap();
        name_at(&line.replace('|', ""), cursor).map(str::to_owned)
    }

    #[test]
    fn a_name_comes_with_the_way_to_it_and_no_further() {
        for (line, name) in [
            ("let to|tal = 3;", "total"),
            ("|total", "total"),
            ("total|", "total"),
            ("a + cart.pr|ice * 2", "cart.price"),
            ("a + ca|rt.price", "cart"),
            ("self.items[2].|n;", "self.items[2].n"),
            ("grid[i][j].x|", "grid[i][j].x"),
            ("p->next->va|lue", "p->next->value"),
            ("shop::RATE|", "shop::RATE"),
            ("pair.0|", "pair.0"),
            ("for i in 0..le|n {", "len"),
            ("if a|!=b", "a"),
            ("&ca|rt", "cart"),
            ("値.名|前", "値.名前"),
        ] {
            assert_eq!(at(line).as_deref(), Ok(name), "{line}");
        }
    }

    #[test]
    fn a_call_on_the_way_is_not_looked_at() {
        for line in [
            "tot|al()",
            "cart.tot|al(1)",
            "prin|tln!()",
            "cart.first().pr|ice",
            "read()?.n|",
            "a[f(1)].b|",
        ] {
            assert_eq!(at(line), Err(CALL), "{line}");
        }
        for line in [
            "a + | b",
            "|",
            "x = 1|2",
            "1.5|",
            "  .pr|ice",
            "].a|",
            "->a|",
        ] {
            assert_eq!(at(line), Err(NO_NAME), "{line}");
        }
    }
}
