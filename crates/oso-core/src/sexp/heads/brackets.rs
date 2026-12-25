//! Bracket groups in a line, for the heads of every mode.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::{Kind, Table, blanks, lex};

/// `text` past the bracket group it starts with, brackets, strings and comments inside read as
/// `table`'s, and the blanks after it; none if it goes on past the line.
pub(super) fn after_brackets(table: Table, text: &[u8]) -> Option<&[u8]> {
    let mut runs = Vec::new();
    lex::lex(table, text, 0, &mut runs);
    let mut depth = 0_usize;
    for (range, kind) in runs {
        if kind != Kind::Code {
            continue;
        }
        for at in range {
            match text[at] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                _ => continue,
            }
            if depth == 0 {
                return Some(blanks(&text[at + 1..]));
            }
        }
    }
    None
}
