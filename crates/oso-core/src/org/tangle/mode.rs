//! `:tangle-mode`, read as literals as Org 9.8.10 reads them, never evaluated: `oNNN`, an
//! integer whose octal form has three digits, `rwxr-xr-x`, chmod's symbolic notation on a base
//! of `0644`, and the exact shape `(identity #oNNN)`.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Symbolic notation is read only with a named class (`u`, `g`, `o`, `a`) and the rights `r`,
//! `w` and `x`: an unnamed class takes the umask, which a pure plan cannot know, and `s`, `t`,
//! `X` and copied rights are refused rather than reproduced.

use super::header::{Value, integer};

/// Org's base for symbolic notation.
const BASE: u32 = 0o644;

/// The mode a `:tangle-mode` value gives, or `None` if it is not one this reads.
pub(super) fn mode(value: &Value) -> Option<u32> {
    match value {
        Value::Number(text) => integer(text).and_then(three_digits),
        Value::Lisp(text) => {
            let digits = text.strip_prefix("(identity #o")?.strip_suffix(')')?;
            if digits.is_empty() || !digits.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
                return None;
            }
            let n = i64::from_str_radix(digits.trim_start_matches('0'), 8).unwrap_or(0);
            three_digits(n)
        }
        Value::Text(text) => text_mode(text),
        Value::Escape(_) => None,
    }
}

/// An integer that is a mode of exactly three octal digits, as Org requires.
fn three_digits(n: i64) -> Option<u32> {
    (0o100..=0o777)
        .contains(&n)
        .then(|| u32::try_from(n).ok())
        .flatten()
}

fn text_mode(text: &str) -> Option<u32> {
    // `o755` or `o0755`, the `o` in either case as Org matches it.
    if let Some(rest) = text.strip_prefix(['o', 'O']) {
        let digits = rest
            .strip_prefix('0')
            .filter(|d| d.len() == 3)
            .unwrap_or(rest);
        if digits.len() == 3 && digits.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
            return u32::from_str_radix(digits, 8).ok();
        }
        return None;
    }
    // Org tries symbolic notation first, so `---------` is symbolic, with no class.
    if symbolic_shape(text) {
        return symbolic(text);
    }
    ls_mode(text)
}

/// Whether `text` has the shape Org tries as symbolic notation, ignoring case as Org does:
/// clauses of classes then operators with rights, joined by commas.
fn symbolic_shape(text: &str) -> bool {
    text.split(',').all(|clause| {
        let lower = clause.to_ascii_lowercase();
        let who = lower.len() - lower.trim_start_matches(['u', 'g', 'o', 'a']).len();
        let rest = &lower[who..];
        rest.starts_with(['+', '-', '=']) && rest.chars().all(|c| "+-=rwxstugo".contains(c))
    })
}

/// `rwxr-xr-x`: nine places, each its right or `-`.
fn ls_mode(text: &str) -> Option<u32> {
    let bytes = text.as_bytes();
    if bytes.len() != 9 {
        return None;
    }
    let mut mode = 0;
    for (index, &b) in bytes.iter().enumerate() {
        let right = b"rwx"[index % 3];
        mode <<= 1;
        if b == right {
            mode |= 1;
        } else if b != b'-' {
            return None;
        }
    }
    Some(mode)
}

/// `u+x,g-w,o=r`: classes, then operators each with rights, clauses joined by commas.
fn symbolic(text: &str) -> Option<u32> {
    let mut mode = BASE;
    for clause in text.split(',') {
        let ops = clause.find(['+', '-', '='])?;
        let who = &clause[..ops];
        if who.is_empty() {
            return None;
        }
        let mut mask = 0;
        for c in who.chars() {
            mask |= match c {
                'u' => 0o700,
                'g' => 0o070,
                'o' => 0o007,
                'a' => 0o777,
                _ => return None,
            };
        }
        let mut rest = clause[ops..].chars().peekable();
        while let Some(op) = rest.next() {
            let mut rights = 0;
            while let Some(&c) = rest.peek() {
                match c {
                    'r' => rights |= 0o444,
                    'w' => rights |= 0o222,
                    'x' => rights |= 0o111,
                    '+' | '-' | '=' => break,
                    _ => return None,
                }
                rest.next();
            }
            let rights = rights & mask;
            mode = match op {
                '+' => mode | rights,
                '-' => mode & !rights,
                '=' => (mode & !mask) | rights,
                _ => return None,
            };
        }
    }
    Some(mode)
}
