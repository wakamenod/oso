//! Where Bash's heredocs' bodies start and end (ADR 0215): their terminators, the line their
//! bodies start after, a `\` that joins a body's line to the next, and the command
//! substitutions in a string's text that a heredoc may be named in.
//!
//! Must not depend on: `buffer`; it reads one line's text at a time.

use super::{Bash, ID_BYTES, Inside};

/// The command substitutions open in a `"` or `` ` `` string's text, where a `<<` opens a
/// heredoc as in code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Nest {
    /// How many `$(`, `$((` and `(` inside them are open.
    pub(super) depth: u8,
    /// A bit for each of those, the innermost lowest: whether it is arithmetic.
    arith: u32,
    /// Whether a `` ` `` is open in a `"` string's text, outside them.
    pub(super) tick: bool,
}

impl Nest {
    /// The most brackets kept open in a string's text; past them, the lexer is lost.
    const MAX: u8 = 32;

    /// Opens a bracket; false past [`Nest::MAX`].
    pub(super) fn push(&mut self, arith: bool) -> bool {
        if self.depth >= Self::MAX {
            return false;
        }
        self.depth += 1;
        self.arith = (self.arith << 1) | u32::from(arith);
        true
    }

    pub(super) fn pop(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
            self.arith >>= 1;
        }
    }

    pub(super) fn in_arith(&self) -> bool {
        self.depth > 0 && self.arith & 1 == 1
    }
}

/// A heredoc whose body follows the line it is named on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Heredoc {
    /// Its terminator, and its length.
    pub(super) id: [u8; ID_BYTES],
    pub(super) len: usize,
    /// Whether tabs may come before the terminator: `<<-`.
    pub(super) tabs: bool,
    /// Whether its terminator was quoted, so that a `\` at a body line's end joins nothing.
    pub(super) quoted: bool,
    /// Whether it was named in a command substitution in a quoted string's text, whose body
    /// starts on the next line though the string goes on.
    pub(super) in_string: bool,
}

impl Heredoc {
    /// Whether `line`, a body's line without its line break, ends it: the terminator as it
    /// was written, a `\r` and all.
    pub(super) fn ends_at(&self, line: &[u8]) -> bool {
        let line = if self.tabs {
            let tabs = line.iter().take_while(|&&byte| byte == b'\t').count();
            &line[tabs..]
        } else {
            line
        };
        line.len() == self.len && self.id.get(..self.len).is_some_and(|id| line == id)
    }
}

/// Whether `line` ends with a `\` that escapes its line break: an odd run of them.
pub(super) fn ends_with_a_join(line: &[u8]) -> bool {
    line.iter().rev().take_while(|&&byte| byte == b'\\').count() % 2 == 1
}

impl Bash {
    /// At a line's end: the bodies of the heredocs named on it start on the next line, or
    /// wait for the line a `\` joins to it, or for the string it ends in to close. Where Bash
    /// would start them otherwise than the lexer can tell, it is lost.
    pub(super) fn bodies_start(&mut self) {
        if self.lost {
            self.inside = Inside::Lost;
            return;
        }
        if self.heredocs.is_empty() {
            return;
        }
        let in_string = self.heredocs.iter().filter(|doc| doc.in_string).count();
        match self.inside {
            Inside::Code if self.joins && in_string > 0 => self.inside = Inside::Lost,
            Inside::Code if self.joins => {}
            Inside::Code => {
                self.resume = Inside::Code;
                self.inside = Inside::Heredoc;
            }
            Inside::Quoted { .. } if in_string == self.heredocs.len() => {
                self.resume = self.inside;
                self.inside = Inside::Heredoc;
            }
            Inside::Quoted { .. } if in_string > 0 => self.inside = Inside::Lost,
            Inside::Quoted { .. } | Inside::Heredoc | Inside::Lost => {}
        }
    }

    /// Reads a line of the first heredoc's body: whether it ends it, or ends with a `\`
    /// that joins the next line to it.
    pub(super) fn body_line(&mut self, bytes: &[u8]) {
        let joined = std::mem::take(&mut self.joined);
        if let Some(doc) = self.heredocs.first() {
            if !joined && doc.ends_at(bytes) {
                self.heredocs.remove(0);
                if self.heredocs.is_empty() {
                    self.inside = self.resume;
                }
            } else {
                self.joined = !doc.quoted && ends_with_a_join(bytes);
            }
        }
    }
}
