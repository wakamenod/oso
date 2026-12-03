//! Reading Bash's literals on one line (ADR 0215): quoted strings, `$'` and `$"` strings,
//! the brackets `$`'s open, heredocs' terminators and redirections.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::line::ends_word;
use super::super::{Bash, Heredoc, ID_BYTES, Inside, Kind, MAX_HEREDOCS, Nest, ends_with_a_join};
use super::Scan;

/// Where a string quoted by `close` that goes on from `from` closes, past its quote, or none
/// if it goes on past the line.
pub(super) fn quote_end(bytes: &[u8], from: usize, close: u8, escapes: bool) -> Option<usize> {
    let mut at = from;
    while let Some(&byte) = bytes.get(at) {
        if byte == close {
            return Some(at + 1);
        }
        at += if escapes && byte == b'\\' { 2 } else { 1 };
    }
    None
}

impl Bash {
    /// At `<` or `>`: a heredoc's `<<`, a process's `<(` or `>(`, or a redirection.
    pub(super) fn angle(&mut self, scan: &mut Scan<'_>) {
        let in_arith = self.kept().arith;
        if scan.peek(1) == Some(b'(') && !in_arith {
            self.word_start(scan);
            scan.at += 1;
            self.open_bracket(scan, Kind::Paren);
            return;
        }
        if scan.rest().starts_with(b"<<") && scan.peek(2) != Some(b'<') && !in_arith {
            self.word_start(scan);
            scan.at += 2;
            self.heredoc(scan, false);
            return;
        }
        self.redirection(scan);
    }

    /// At a redirection's operator, which counts as a word with its target.
    pub(super) fn redirection(&mut self, scan: &mut Scan<'_>) {
        self.word_start(scan);
        while scan
            .peek(0)
            .is_some_and(|byte| matches!(byte, b'<' | b'>' | b'&' | b'|' | b'-'))
        {
            scan.at += 1;
        }
        scan.in_word = true;
    }

    /// Past `<<`: the heredoc's terminator, unquoted, whose body follows the line; `in_string`
    /// if it is named in a command substitution in a quoted string's text.
    fn heredoc(&mut self, scan: &mut Scan<'_>, in_string: bool) {
        let tabs = scan.peek(0) == Some(b'-');
        if tabs {
            scan.at += 1;
        }
        while matches!(scan.peek(0), Some(b' ' | b'\t')) {
            scan.at += 1;
        }
        let mut id = [0; ID_BYTES];
        let mut len = 0usize;
        let mut keep = |byte: u8| {
            if let Some(slot) = id.get_mut(len) {
                *slot = byte;
            }
            len = len.saturating_add(1);
        };
        let mut quote = None;
        let mut quoted = false;
        // A terminator that goes on past the line, by a `\` or a quote, has an end the lexer
        // does not read.
        let mut goes_on = false;
        while let Some(byte) = scan.peek(0) {
            match quote {
                Some(close) if byte == close => quote = None,
                Some(_) => keep(byte),
                // A `\r` is part of the terminator, as Bash reads it.
                None if ends_word(byte) && byte != b'\r' => break,
                // A `` ` `` closes the substitution the heredoc is named in.
                None if in_string && byte == b'`' => break,
                None if matches!(byte, b'\'' | b'"') => {
                    quote = Some(byte);
                    quoted = true;
                }
                None if byte == b'\\' => {
                    quoted = true;
                    scan.at += 1;
                    match scan.peek(0) {
                        Some(b'\r') | None => goes_on = true,
                        Some(next) => keep(next),
                    }
                }
                None => keep(byte),
            }
            scan.at += 1;
        }
        if goes_on || quote.is_some() || len > ID_BYTES || self.heredocs.len() >= MAX_HEREDOCS {
            self.lost = true;
        } else if len > 0 {
            self.heredocs.push(Heredoc {
                id,
                len,
                tabs,
                quoted,
                in_string,
            });
        }
        scan.in_word = true;
    }

    /// At `$`: `$'` and `$"` strings, `$((`, `$(` and `${`, or a word's `$`.
    pub(super) fn dollar(&mut self, scan: &mut Scan<'_>) -> bool {
        self.word_start(scan);
        match scan.peek(1) {
            Some(quote @ (b'\'' | b'"')) => return self.quoted(scan, scan.at + 2, quote, true),
            Some(b'(') if scan.peek(2) == Some(b'(') => {
                scan.at += 2;
                self.open_bracket(scan, Kind::Arith);
            }
            Some(b'(') => {
                scan.at += 1;
                self.open_bracket(scan, Kind::Paren);
            }
            Some(b'{') => {
                scan.at += 1;
                self.open_bracket(scan, Kind::Param);
            }
            _ => {
                scan.at += 1;
                scan.in_word = true;
            }
        }
        true
    }

    /// A quoted string whose text starts at `from`, closed by `close`; false if it goes on
    /// past the line.
    pub(super) fn quoted(
        &mut self,
        scan: &mut Scan<'_>,
        from: usize,
        close: u8,
        escapes: bool,
    ) -> bool {
        if close != b'\'' {
            scan.at = from;
            let closed = self.string_text(scan, close, Nest::default());
            scan.in_word = true;
            return closed;
        }
        match quote_end(scan.bytes, from, close, escapes) {
            Some(end) => {
                scan.at = end;
                scan.in_word = true;
                true
            }
            None => {
                self.inside = Inside::Quoted {
                    close,
                    escapes,
                    nest: Nest::default(),
                };
                false
            }
        }
    }

    /// Reads a `"` or `` ` `` string's text from here, closed by `close`, with `nest` open in
    /// it: a heredoc named in a command substitution there is waited for as one in code.
    /// True if it closes on the line, past its quote; else the lexer stays inside it.
    pub(super) fn string_text(&mut self, scan: &mut Scan<'_>, close: u8, mut nest: Nest) -> bool {
        let len = scan.bytes.len();
        while let Some(byte) = scan.peek(0) {
            let code = if nest.depth > 0 {
                !nest.in_arith()
            } else {
                close == b'`' || nest.tick
            };
            let mut step = 1;
            match byte {
                b'\\' => step = 2,
                _ if byte == close && nest.depth == 0 && !nest.tick => {
                    scan.at += 1;
                    return true;
                }
                b'$' if scan.peek(1) == Some(b'(') => {
                    let arith = scan.peek(2) == Some(b'(');
                    if !nest.push(arith) {
                        self.lost = true;
                    }
                    step = if arith { 3 } else { 2 };
                }
                b'(' if nest.depth > 0 => {
                    if !nest.push(nest.in_arith()) {
                        self.lost = true;
                    }
                }
                b')' if nest.depth > 0 => nest.pop(),
                b'`' if close == b'"' && nest.depth == 0 => nest.tick = !nest.tick,
                // A string in a command substitution, which must close on its line.
                b'"' | b'\'' if nest.depth > 0 => {
                    match quote_end(scan.bytes, scan.at + 1, byte, byte == b'"') {
                        Some(end) => step = end - scan.at,
                        None => {
                            self.lost = true;
                            step = len - scan.at;
                        }
                    }
                }
                b'<' if code && scan.rest().starts_with(b"<<") && scan.peek(2) != Some(b'<') => {
                    scan.at += 2;
                    self.heredoc(scan, true);
                    continue;
                }
                _ => {}
            }
            scan.at = (scan.at + step).min(len);
        }
        // A `\` that joins the next line to a command substitution's text, where a heredoc
        // named in it waits: where its body starts is more than the lexer reads.
        let in_code = nest.depth > 0 || nest.tick || close == b'`';
        if in_code && ends_with_a_join(scan.bytes) && self.heredocs.iter().any(|doc| doc.in_string)
        {
            self.lost = true;
        }
        self.inside = Inside::Quoted {
            close,
            escapes: true,
            nest,
        };
        false
    }
}
