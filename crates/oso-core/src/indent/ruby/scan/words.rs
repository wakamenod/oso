//! Reading Ruby's names and keywords (ADR 0215): the blocks a keyword opens or closes, the
//! conditions it starts, a method's name after `def`, and the names after `alias`.
//!
//! Must not depend on: `buffer`; it reads one line's text.

use super::super::{Ends, Kind, Word, is_keyword_at};
use super::{Before, Command, Def, Pending, Ruby, Scan, block_params};

impl Ruby {
    /// A name, or a keyword.
    pub(super) fn word(&mut self, scan: &mut Scan<'_>) {
        let bytes = scan.bytes;
        let from = scan.at;
        let mut end = scan.word_end(from);
        // A method's name may end with `?` or `!`, as `empty?`, but not before `=`: `a!=b`.
        if matches!(scan.bytes.get(end), Some(b'?' | b'!'))
            && scan.bytes.get(end + 1) != Some(&b'=')
        {
            end += 1;
        }
        let word = &bytes[from..end];
        let label = bytes.get(end) == Some(&b':') && bytes.get(end + 1) != Some(&b':');
        let keyword = scan.before != Before::Dot && !label;
        scan.at = end;
        if label {
            // A hash's key or a keyword argument, `a: 1`: a value follows.
            scan.at += 1;
            scan.before = Before::Operator;
            scan.command = Command::Off;
            scan.ends = Some(Ends::Operator);
            return;
        }
        if keyword && self.keyword(scan, from) {
            return;
        }
        let name = matches!(scan.command, Command::Expect | Command::NameDot);
        self.operand(scan);
        if name {
            scan.command = Command::Name;
        }
        scan.next_spaced = is_spaced_name(bytes, end, word);
    }

    /// Reads a keyword that starts at `from`, or returns false if it is no keyword the rules
    /// care about.
    fn keyword(&mut self, scan: &mut Scan<'_>, from: usize) -> bool {
        let text = &scan.bytes[from..];
        let is = |word: &[u8]| is_keyword_at(text, word);
        if self.block_keyword(scan, from) {
            return true;
        }
        if is(b"elsif") || is(b"when") || is(b"return") || is(b"break") || is(b"next") {
            scan.pending = Some(Pending::Condition);
            if is(b"elsif") || is(b"when") {
                self.keyword_ends(scan, Before::Operator);
            } else {
                // `return if x`: the `if` is a modifier.
                scan.before = Before::Jump;
                scan.next_spaced = true;
                scan.ends = Some(Ends::Statement);
            }
            scan.command = Command::Expect;
            return true;
        }
        if is(b"then") || is(b"else") || is(b"ensure") {
            self.keyword_ends(scan, Before::Start);
            scan.command = Command::Expect;
            return true;
        }
        if is(b"alias") || is(b"undef") {
            // Method names follow, which may look like keywords or end with `=`.
            self.keyword_ends(scan, Before::Operand);
            alias_names(scan);
            return true;
        }
        if is(b"rescue") && scan.before == Before::Start {
            // Its exception classes line up as a condition does.
            self.keyword_ends(scan, Before::Operator);
            scan.pending = Some(Pending::Condition);
            return true;
        }
        let operator = is(b"and") || is(b"or") || is(b"not");
        if operator || is(b"in") || is(b"rescue") {
            self.keyword_ends(scan, Before::Operator);
            if operator {
                scan.ends = Some(Ends::Operator);
            }
            return true;
        }
        false
    }

    /// Reads a keyword that starts at `from` and opens or closes a block, or a modifier, or
    /// returns false if it is none.
    fn block_keyword(&mut self, scan: &mut Scan<'_>, from: usize) -> bool {
        let text = &scan.bytes[from..];
        let is = |word: &[u8]| is_keyword_at(text, word);
        let size = self.settings.indent_size();
        let statement = *self.statement();
        let at_statement = statement.start;
        if is(b"def") {
            self.push(Kind::Word(Word::Def), at_statement, at_statement + size);
            self.def_name(scan);
            return true;
        }
        if is(b"class") || is(b"module") {
            let word = if is(b"class") {
                Word::Class
            } else {
                Word::Module
            };
            self.push(Kind::Word(word), at_statement, at_statement + size);
            self.keyword_ends(scan, Before::Operator);
            return true;
        }
        if is(b"do") {
            // A loop's `do`, on its condition's line or one its condition goes on to.
            let looping = self.open.last_mut().filter(|frame| frame.loop_do);
            if let Some(frame) = looping {
                frame.loop_do = false;
            } else {
                let base = statement.condition.unwrap_or(at_statement);
                self.push(Kind::Word(Word::Do), base, base + size);
                scan.at = block_params(scan.bytes, scan.at);
            }
            self.keyword_ends(scan, Before::Start);
            scan.command = Command::Expect;
            return true;
        }
        if is(b"end") {
            self.pop_block();
            self.operand(scan);
            return true;
        }
        let opening = [
            (b"begin".as_slice(), Word::Begin),
            (b"case", Word::Case),
            (b"for", Word::For),
            (b"if", Word::If),
            (b"unless", Word::Unless),
            (b"while", Word::While),
            (b"until", Word::Until),
        ];
        let Some(&(_, word)) = opening.iter().find(|(name, _)| is(name)) else {
            return false;
        };
        let value = matches!(scan.before, Before::Start | Before::Operator);
        if !value && matches!(word, Word::If | Word::Unless | Word::While | Word::Until) {
            // A modifier: its condition is the value the statement's next lines line up with.
            self.keyword_ends(scan, Before::Operator);
            scan.pending = Some(Pending::Condition);
            scan.command = Command::Expect;
            scan.ends = Some(Ends::Modifier);
            return true;
        }
        let column = scan.columns.at(from);
        self.push(Kind::Word(word), column, column + size);
        if matches!(word, Word::While | Word::Until | Word::For)
            && let Some(frame) = self.open.last_mut()
            && frame.kind == Kind::Word(word)
        {
            frame.loop_do = true;
        }
        if word != Word::Begin && word != Word::For {
            scan.pending = Some(Pending::Condition);
            scan.command = Command::Expect;
        }
        scan.before = if word == Word::Begin {
            Before::Start
        } else {
            Before::Operator
        };
        scan.ends = Some(Ends::Statement);
        true
    }

    /// A keyword that opens or separates ended, leaving the line able to end there.
    fn keyword_ends(&mut self, scan: &mut Scan<'_>, before: Before) {
        scan.before = before;
        scan.command = Command::Off;
        scan.def = Def::Off;
        scan.ends = Some(Ends::Statement);
    }

    /// The name after `def`: `self.` or a constant then `.`, then a name, which may end with
    /// `?`, `!` or a setter's `=`, or an operator such as `==` or `[]=`.
    fn def_name(&mut self, scan: &mut Scan<'_>) {
        scan.at = scan.skip_blanks(scan.at);
        let end = scan.word_end(scan.at);
        if end > scan.at && scan.bytes.get(end) == Some(&b'.') {
            scan.at = end + 1;
        }
        let end = scan.word_end(scan.at);
        if end > scan.at {
            scan.at = end;
            // A setter's `=` comes right after its name, as `def a=(v)` or `def a= v`; an
            // endless method's after a space.
            match (scan.peek(0), scan.peek(1)) {
                (Some(b'?' | b'!'), _) => scan.at += 1,
                (Some(b'='), next) if !matches!(next, Some(b'=' | b'~' | b'>')) => scan.at += 1,
                _ => {}
            }
        } else {
            scan.skip_operator_name();
        }
        scan.before = Before::Operand;
        scan.command = Command::Off;
        scan.ends = Some(Ends::Statement);
        scan.def = Def::After;
    }
}

/// Whether the name `word`, which ends at `end`, has a space after it and could be a
/// command's: not a keyword such as `if`.
fn is_spaced_name(bytes: &[u8], end: usize, word: &[u8]) -> bool {
    matches!(bytes.get(end), Some(b' ' | b'\t'))
        && word.first().is_some_and(|&byte| !byte.is_ascii_digit())
}

/// Past the one or two method names after `alias` or `undef`, as `alias a= b=` or
/// `alias $new $old`.
fn alias_names(scan: &mut Scan<'_>) {
    for _ in 0..2 {
        scan.at = scan.skip_blanks(scan.at);
        let from = scan.at;
        if matches!(scan.peek(0), Some(b':' | b'$')) {
            scan.at += 1;
        }
        let end = scan.word_end(scan.at);
        if end > scan.at {
            scan.at = end;
            if matches!(scan.peek(0), Some(b'?' | b'!' | b'=')) {
                scan.at += 1;
            }
        } else {
            scan.skip_operator_name();
        }
        if scan.at == from || scan.peek(0) == Some(b',') {
            return;
        }
    }
}
