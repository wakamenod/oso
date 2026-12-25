//! Whether what comes before a `)` or `]` asks for one more element or operand (ADR 0115): typing
//! `(` brings its `)`, so `RET` in `f(a,|)` breaks before a closer that no argument stands at yet.
//!
//! Must not depend on: `buffer`, `motion` or `search`; it reads a rope.
//!
//! - It is told by the text on the line before the break, not by the lexer: after a `,`, or after
//!   an operator with an operand before it. So a comment there hides both, and the closer goes back
//!   to its opener.
//! - `++`, `--` and a comment's `*/` end with an operator's character and ask for nothing. A mode
//!   leaves out what also ends an element in it: `/` a regular expression, `*` a C type.

use crate::rope::Rope;
use crate::sum_tree::Bias;

/// A `,` alone.
pub(in crate::indent) const COMMA: &[&str] = &[","];
/// A `,` and the operators that end no element in any mode that has them.
pub(in crate::indent) const OPERATORS: &[&str] = &[",", "+", "-", "=", "&&", "||"];

/// How far back it looks.
const REACH: usize = 32;

/// Whether the text of the line before `at` ends with one of `more`, blanks after it or not.
pub(super) fn is_asked(rope: &Rope, at: usize, more: &[&str]) -> bool {
    if more.is_empty() {
        return false;
    }
    let from = rope.clip_offset(at.saturating_sub(REACH), Bias::Left);
    let before: String = rope.chunks_in_range(from..at).collect();
    let before = before.rsplit('\n').next().unwrap_or_default();
    let before = before.trim_end_matches([' ', '\t']);
    if ["++", "--", "*/"].iter().any(|end| before.ends_with(end)) {
        return false;
    }
    let mut before_it = more.iter().filter_map(|end| before.strip_suffix(end));
    before_it.any(|rest| before.ends_with(',') || has_operand(rest))
}

/// Whether `text`, before an operator, ends with an operand: `f(a, *` and `f(&` do not, as there
/// the operator is the element, or its start.
fn has_operand(text: &str) -> bool {
    let last = text.trim_end_matches([' ', '\t']).chars().next_back();
    last.is_some_and(|last| !matches!(last, '(' | '[' | '{' | ',' | ':'))
}
