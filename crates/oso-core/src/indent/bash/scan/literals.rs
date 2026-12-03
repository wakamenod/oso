//! Reading Bash's literals on one line (ADR 0215): quoted strings, `$'` and `$"` strings,
//! the brackets `$`'s open, heredocs' terminators and redirections.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::line::ends_word;
use super::super::{Bash, Heredoc, ID_BYTES, Inside, Kind, MAX_HEREDOCS};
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
            self.heredoc(scan);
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

    /// Past `<<`: the heredoc's terminator, unquoted, whose body follows the line.
    fn heredoc(&mut self, scan: &mut Scan<'_>) {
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
        // A terminator that goes on past the line, by a `\` or a quote, has an end the lexer
        // does not read.
        let mut goes_on = false;
        while let Some(byte) = scan.peek(0) {
            match quote {
                Some(close) if byte == close => quote = None,
                Some(_) => keep(byte),
                None if ends_word(byte) => break,
                None if matches!(byte, b'\'' | b'"') => quote = Some(byte),
                None if byte == b'\\' => {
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
            self.heredocs.push(Heredoc { id, len, tabs });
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
        match quote_end(scan.bytes, from, close, escapes) {
            Some(end) => {
                scan.at = end;
                scan.in_word = true;
                true
            }
            None => {
                self.inside = Inside::Quoted { close, escapes };
                false
            }
        }
    }
}
