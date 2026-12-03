//! Reading Bash's reserved words and a case's patterns on one line (ADR 0215): the blocks
//! they open, the parts they start and the blocks they close.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::line::is_keyword_at;
use super::super::{Bash, Inside, Kind, Nest};
use super::{Scan, body_of, quote_end};

impl Bash {
    /// Reads `word`, alone, if it is a reserved word where it stands; false if not.
    pub(super) fn reserved(&mut self, scan: &mut Scan<'_>, word: &[u8]) -> bool {
        if !self.command_start {
            if word == b"in"
                && self.deeper == 0
                && let Some(frame) = self.open.last_mut()
                && frame.kind == Kind::Case
                && frame.head
            {
                frame.head = false;
                frame.pattern = true;
                return true;
            }
            return false;
        }
        let size = self.settings.indent_size();
        let body = scan.segment.saturating_add(size);
        // Past the depth kept, the frame at hand is none of those kept.
        let top = if self.deeper > 0 {
            None
        } else {
            self.open.last().map(|frame| frame.kind)
        };
        match word {
            b"if" | b"while" | b"until" => {
                let kind = if word == b"if" { Kind::If } else { Kind::Loop };
                self.push(kind, scan.segment, body);
                scan.fresh = true;
            }
            b"for" | b"select" | b"case" => {
                let kind = if word == b"case" {
                    Kind::Case
                } else {
                    Kind::Loop
                };
                self.push(kind, scan.segment, body);
                let column = scan.column();
                let statement = self.statement_mut();
                statement.command = column;
                statement.words = 2;
                self.command_start = false;
            }
            b"then" | b"elif" | b"else" if top == Some(Kind::If) => {
                if let Some(frame) = self.open.last_mut() {
                    frame.head = word == b"elif";
                    // A body with more on this line lines up with it, till `elif` or `else`.
                    frame.body = body_of(frame.close, size);
                }
                scan.fresh = true;
                scan.align = word != b"elif";
            }
            b"do" if top == Some(Kind::Loop) => {
                if let Some(frame) = self.open.last_mut() {
                    frame.head = false;
                }
                scan.fresh = true;
                scan.align = true;
            }
            b"fi" | b"done" | b"esac" => {
                self.pop_to(match word {
                    b"fi" => Kind::If,
                    b"done" => Kind::Loop,
                    _ => Kind::Case,
                });
                self.command_start = false;
            }
            b"function" => scan.function = true,
            b"!" | b"time" => {}
            _ => return false,
        }
        true
    }

    /// At a case's pattern, up to its `)`, or its `esac`.
    pub(super) fn pattern(&mut self, scan: &mut Scan<'_>) -> bool {
        if is_keyword_at(scan.rest(), b"esac") {
            self.pop_to(Kind::Case);
            scan.at += 4;
            self.command_start = false;
            return true;
        }
        let start = scan.column();
        if scan.peek(0) == Some(b'(') {
            scan.at += 1;
        }
        let mut depth = 0u32;
        loop {
            let Some(byte) = scan.peek(0) else {
                return false;
            };
            scan.at += 1;
            match byte {
                b'\\' => scan.at += 1,
                b'\'' | b'"' => {
                    let escapes = byte == b'"';
                    match quote_end(scan.bytes, scan.at, byte, escapes) {
                        Some(end) => scan.at = end,
                        None => {
                            self.inside = Inside::Quoted {
                                close: byte,
                                escapes,
                                nest: Nest::default(),
                            };
                            return false;
                        }
                    }
                }
                b'(' => depth = depth.saturating_add(1),
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                _ => {}
            }
        }
        if let Some(frame) = self.open.last_mut() {
            frame.pattern = false;
        }
        let size = self.settings.indent_size();
        if self.push(Kind::Pattern, start, start.saturating_add(size)) {
            scan.align = true;
        }
        scan.fresh = true;
        self.command_start = true;
        scan.in_word = false;
        true
    }
}
