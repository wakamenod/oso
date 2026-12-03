//! Reading Ruby's literals that look like operators or code (ADR 0215): character literals
//! and ternaries, symbols, regular expressions, `%` literals, heredocs, and strings to their
//! close or past their line.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::{Ends, Heredoc, ID_BYTES, Inside, MAX_HEREDOCS};
use super::{Before, Command, OPERATOR_NAME, Ruby, Scan};
use crate::indent::pass::is_word_byte;

/// Whether a value goes at `at`, in an interpolation's code, as `value_here` tells in code:
/// after an operator or an opener, or after a method's name with a blank between and none
/// after `<<`, as its argument; not after a variable, a closer or a string.
fn value_before(bytes: &[u8], at: usize) -> bool {
    let before = &bytes[..at];
    let spaced = before
        .last()
        .is_some_and(|&byte| matches!(byte, b' ' | b'\t'));
    let code = before.trim_ascii_end();
    match code.last() {
        None => true,
        Some(&byte) if is_word_byte(byte) => {
            let name = code.iter().rev().take_while(|&&b| is_word_byte(b)).count();
            let sigil = code.len() > name && matches!(code[code.len() - name - 1], b'@' | b'$');
            spaced
                && !sigil
                && !after_word(bytes, at, b"class")
                && !matches!(bytes.get(at + 2), None | Some(b' ' | b'\t'))
        }
        Some(b')' | b']' | b'}' | b'"' | b'\'' | b'`') => false,
        Some(_) => true,
    }
}

/// Whether the code before `at`, past blanks, ends with the word `word`.
fn after_word(bytes: &[u8], at: usize, word: &[u8]) -> bool {
    let code = bytes[..at.min(bytes.len())].trim_ascii_end();
    code.ends_with(word)
        && code
            .len()
            .checked_sub(word.len() + 1)
            .is_none_or(|before| !is_word_byte(code[before]) && code[before] != b'.')
}

impl Ruby {
    /// A `?`: a character literal such as `?a` where an operand starts, a ternary's otherwise.
    pub(super) fn question(&mut self, scan: &mut Scan<'_>) {
        if scan.value_here(1) {
            let length = match scan.peek(1) {
                Some(b'\\') => 2 + usize::from(scan.peek(2).is_some()),
                Some(next) if next >= 0x80 => {
                    let mut length = 2;
                    while scan
                        .peek(length)
                        .is_some_and(|byte| (0x80..0xC0).contains(&byte))
                    {
                        length += 1;
                    }
                    length
                }
                Some(_) => 2,
                None => 0,
            };
            if length > 0 && !scan.peek(length).is_some_and(is_word_byte) {
                scan.at += length;
                self.operand(scan);
                return;
            }
        }
        scan.at += 1;
        scan.before = Before::Operator;
        scan.command = Command::Off;
        scan.ends = Some(Ends::Ternary);
    }

    /// A `:`: `::`, a symbol (`:a`, `:"a"`, `:+`), or a ternary's.
    pub(super) fn colon(&mut self, scan: &mut Scan<'_>) {
        match scan.peek(1) {
            Some(b':') => {
                scan.at += 2;
                scan.before = Before::Dot;
                if scan.command == Command::Name {
                    scan.command = Command::NameDot;
                }
                scan.ends = Some(Ends::Chain);
            }
            Some(quote @ (b'"' | b'\'')) => {
                scan.at += 2;
                let inside = Inside::Str {
                    close: quote,
                    open: 0,
                    depth: 0,
                    interpolates: quote == b'"',
                    interpolation: 0,
                };
                self.operand(scan);
                self.string_on(scan, inside);
            }
            Some(next) if is_word_byte(next) => {
                let mut end = scan.word_end(scan.at + 1);
                if matches!(scan.bytes.get(end), Some(b'?' | b'!' | b'=')) {
                    end += 1;
                }
                scan.at = end;
                self.operand(scan);
            }
            Some(next) if scan.value_here(1) && OPERATOR_NAME.contains(&next) => {
                scan.at += 1;
                scan.skip_operator_name();
                self.operand(scan);
            }
            _ => {
                scan.at += 1;
                scan.before = Before::Operator;
                scan.command = Command::Off;
                scan.ends = Some(Ends::Ternary);
            }
        }
    }

    /// A `/` where an operand starts: a regular expression to the next `/` on its line, past
    /// escapes and character classes, or a division if none closes it.
    pub(super) fn regex(&mut self, scan: &mut Scan<'_>) {
        let mut at = scan.at + 1;
        let mut class = false;
        while let Some(&byte) = scan.bytes.get(at) {
            match byte {
                b'\\' => at += 1,
                b'[' => class = true,
                b']' => class = false,
                b'/' if !class => {
                    let mut end = at + 1;
                    while scan.bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                        end += 1;
                    }
                    scan.at = end;
                    self.operand(scan);
                    return;
                }
                _ => {}
            }
            at += 1;
        }
        // Nothing closes it on this line, so no later `/` on it opens one that closes: each
        // is read once more at most.
        scan.regex = false;
        if scan.before == Before::Operand {
            // After a command's name, a `/` that does not close is a division.
            self.operator(scan);
            return;
        }
        // Where only an operand can start, a regular expression goes on past its line, as
        // one with the `x` flag does.
        scan.at += 1;
        self.operand(scan);
        let inside = Inside::Str {
            close: b'/',
            open: 0,
            depth: 0,
            interpolates: true,
            interpolation: 0,
        };
        self.string_on(scan, inside);
    }

    /// A `%` where an operand starts: a literal such as `%w[a b]` or `%(a)`, which may go on
    /// past its line. Returns false if it is a `%` operator.
    pub(super) fn percent(&mut self, scan: &mut Scan<'_>) -> bool {
        let (kind, delimiter_at) = match scan.peek(1) {
            Some(kind @ (b'q' | b'Q' | b'w' | b'W' | b'i' | b'I' | b's' | b'r' | b'x')) => {
                (kind, 2)
            }
            _ => (b'Q', 1),
        };
        let Some(open) = scan.peek(delimiter_at) else {
            return false;
        };
        if open.is_ascii_alphanumeric() || matches!(open, b' ' | b'\t' | b'\r') || open >= 0x80 {
            return false;
        }
        if open == b'=' && scan.before == Before::Operand {
            return false;
        }
        let close = match open {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            _ => open,
        };
        scan.at += delimiter_at + 1;
        let inside = Inside::Str {
            close,
            open: if close == open { 0 } else { open },
            depth: 0,
            interpolates: matches!(kind, b'Q' | b'W' | b'I' | b'r' | b'x'),
            interpolation: 0,
        };
        self.operand(scan);
        self.string_on(scan, inside);
        true
    }

    /// A `<<` that starts a heredoc: `<<~ID`, `<<-ID`, `<<ID` or with a quoted terminator,
    /// whose body follows this line. Returns false if it is a `<<` operator.
    pub(super) fn heredoc(&mut self, scan: &mut Scan<'_>) -> bool {
        // `class <<self` opens a singleton class, never a heredoc.
        let value = scan.value_here(2) && !after_word(scan.bytes, scan.at, b"class");
        self.heredoc_if(scan, value)
    }

    /// A `<<` that starts a heredoc where a value goes, if `value`.
    fn heredoc_if(&mut self, scan: &mut Scan<'_>, value: bool) -> bool {
        let mut at = scan.at + 2;
        let indented = matches!(scan.bytes.get(at), Some(b'~' | b'-'));
        if indented {
            at += 1;
        }
        let quote = match scan.bytes.get(at) {
            Some(&quote @ (b'\'' | b'"' | b'`')) => Some(quote),
            _ => None,
        };
        let bare_ok = scan
            .bytes
            .get(at)
            .is_some_and(|&byte| is_word_byte(byte) || quote.is_some());
        if !bare_ok || !value {
            return false;
        }
        let (start, end, after) = match quote {
            Some(quote) => {
                let start = at + 1;
                let Some(length) = scan.bytes[start..].iter().position(|&b| b == quote) else {
                    return false;
                };
                (start, start + length, start + length + 1)
            }
            None => {
                let end = scan.word_end(at);
                (at, end, end)
            }
        };
        let id = &scan.bytes[start..end];
        if self.heredocs.len() >= MAX_HEREDOCS || id.len() > ID_BYTES {
            self.lost = true;
        } else {
            let mut kept = [0; ID_BYTES];
            kept[..id.len()].copy_from_slice(id);
            self.heredocs.push(Heredoc {
                id: kept,
                len: id.len(),
                indented,
            });
        }
        scan.at = after;
        self.operand(scan);
        true
    }

    /// Reads a string, symbol, regular expression or `%` literal from here to its close, or
    /// to the line's end, past which the lexer stays inside it. Returns false then.
    pub(super) fn string_on(&mut self, scan: &mut Scan<'_>, inside: Inside) -> bool {
        let Inside::Str {
            close,
            open,
            mut depth,
            interpolates,
            mut interpolation,
        } = inside
        else {
            return true;
        };
        while let Some(&byte) = scan.bytes.get(scan.at) {
            scan.at += 1;
            match byte {
                b'\\' => scan.at += 1,
                b'#' if interpolates && scan.peek(0) == Some(b'{') => {
                    scan.at += 1;
                    interpolation += 1;
                }
                // A heredoc named in the interpolation, whose body follows the line.
                b'<' if interpolation > 0 && scan.peek(0) == Some(b'<') => {
                    let at = scan.at - 1;
                    let value = value_before(scan.bytes, at);
                    scan.at = at;
                    if !self.heredoc_if(scan, value) {
                        scan.at = at + 2;
                    }
                }
                b'{' if interpolation > 0 => interpolation += 1,
                b'}' if interpolation > 0 => interpolation -= 1,
                _ if interpolation > 0 => {}
                _ if open != 0 && byte == open => depth += 1,
                _ if byte == close && depth > 0 => depth -= 1,
                _ if byte == close => return true,
                _ => {}
            }
        }
        self.inside = Inside::Str {
            close,
            open,
            depth,
            interpolates,
            interpolation,
        };
        false
    }
}
