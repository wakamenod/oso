//! Taking the Blade out of one line of a template (ADR 0372), as `crate::blade` reads it in a whole text.
//!
//! Must not depend on: `buffer`; it reads bytes. It moves forward, and looks for the end of each echo,
//! comment and `( … )` once a line.
//!
//! - An echo and a directive that stands alone leave letters, as a word stands there on the page. A
//!   comment, and a directive that opens or closes a level, leave blanks.

use super::code::{Code, Kind};
use super::{Blade, Mark, Opener, Part, directive};
use crate::blade::{Role, is_at_rule, modifiers, name_len};

pub(super) const END_PHP: &[u8] = b"@endphp";
const END_VERBATIM: &[u8] = b"@endverbatim";

/// Whether `text` starts with the end of an `@php`.
pub(super) fn ends_php(text: &[u8]) -> bool {
    text.starts_with(END_PHP)
}

/// The letter that stands for what is taken out.
const LETTER: u8 = b'x';

fn find(text: &[u8], what: &[u8]) -> Option<usize> {
    text.windows(what.len()).position(|found| found == what)
}

impl Blade {
    /// Reads a line, `line` without its line break, indented to `indent`.
    pub(super) fn read(&mut self, line: &[u8], indent: usize) {
        let blank = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\r');
        let Some(start) = line.iter().position(|byte| !blank(byte)) else {
            return;
        };
        self.last_indent = indent;
        self.left.clear();
        self.marks.clear();
        if matches!(&self.part, Part::Code(code) if code.is_left_by(&line[start..])) {
            self.leave();
        }
        // A line that is PHP or a comment to its end is nothing to HTML.
        let mut markup = matches!(self.part, Part::Markup);
        let mut at = 0;
        while at < line.len() {
            at = match &mut self.part {
                Part::Markup => {
                    markup = true;
                    self.markup(line, at, indent)
                }
                Part::Comment => {
                    let end = find(&line[at..], b"--}}").map(|end| at + end + 4);
                    if end.is_some() {
                        self.part = Part::Markup;
                    }
                    self.fill(b' ', at, end.unwrap_or(line.len()))
                }
                Part::Code(_) => self.code(line, at, indent),
            };
        }
        if markup || !self.marks.is_empty() || matches!(self.part, Part::Markup) {
            let mut marks = std::mem::take(&mut self.marks);
            self.html.read_template(&self.left, indent, &mut marks);
            self.marks = marks;
        }
    }

    /// Leaves PHP whose end is not typed yet, before the line at hand.
    fn leave(&mut self) {
        let Part::Code(code) = std::mem::replace(&mut self.part, Part::Markup) else {
            return;
        };
        if let Some((role, name)) = code.opens() {
            self.mark(0, code.indent, role, name);
        } else if code.kind == Kind::Block {
            self.mark(0, code.indent, Role::Ends, &END_PHP[1..]);
        }
    }

    fn mark(&mut self, at: usize, indent: usize, role: Role, name: &[u8]) {
        if role != Role::Plain {
            self.marks.push(Mark {
                at,
                indent,
                role,
                name: Opener::of(name),
            });
        }
    }

    /// Puts `with` in the place of `from..to`, and goes on at `to`.
    fn fill(&mut self, with: u8, from: usize, to: usize) -> usize {
        self.left.resize(self.left.len() + (to - from), with);
        to
    }

    /// Leaves `from..to` of the line as it is, and goes on at `to`.
    fn keep(&mut self, line: &[u8], from: usize, to: usize) -> usize {
        self.left.extend_from_slice(&line[from..to]);
        to
    }

    /// Reads HTML from `at`, a byte or the Blade there.
    fn markup(&mut self, line: &[u8], at: usize, indent: usize) -> usize {
        let rest = &line[at..];
        if self.verbatim {
            let end = find(rest, END_VERBATIM).map(|end| at + end);
            let to = self.keep(line, at, end.unwrap_or(line.len()));
            if end.is_some() {
                self.verbatim = false;
                self.mark(to, indent, Role::Ends, &END_VERBATIM[1..]);
                return self.fill(b' ', to, to + END_VERBATIM.len());
            }
            return to;
        }
        match rest[0] {
            b'{' if rest.starts_with(b"{{--") => {
                self.part = Part::Comment;
                self.fill(b' ', at, at + 4)
            }
            b'{' if rest.starts_with(b"{!!") => {
                self.enter(line, at, 3, Kind::Echo(b"{!!", b"!!}"), indent)
            }
            b'{' if rest.starts_with(b"{{{") => {
                self.enter(line, at, 3, Kind::Echo(b"{{{", b"}}}"), indent)
            }
            b'{' if rest.starts_with(b"{{") => {
                self.enter(line, at, 2, Kind::Echo(b"{{", b"}}"), indent)
            }
            b'@' => self.at_sign(line, at, indent),
            b'<' if rest.starts_with(b"<?") && !rest.starts_with(b"<?xml") => {
                let named = (rest.get(2..5)).is_some_and(|name| name.eq_ignore_ascii_case(b"php"));
                let echo = usize::from(rest.get(2) == Some(&b'='));
                let open = if named { 5 } else { 2 + echo };
                self.enter(line, at, open, Kind::Tag, indent)
            }
            byte => {
                if self.tag.is_none() && rest.starts_with(b"<x-") {
                    self.tag = Some(0);
                }
                self.in_tag(line, at, byte, indent)
            }
        }
    }

    /// Reads the byte at `at`, and in an `<x-…>`'s start tag the value of a `:name` that starts there.
    fn in_tag(&mut self, line: &[u8], at: usize, byte: u8, indent: usize) -> usize {
        match (self.tag, byte) {
            (Some(0), b'>') => self.tag = None,
            (Some(0), b'"' | b'\'') => self.tag = Some(byte),
            (Some(quote), _) if quote == byte => self.tag = Some(0),
            (Some(0), b':') if at == 0 || line[at - 1].is_ascii_whitespace() => {
                let rest = &line[at + 1..];
                let name = rest.first().filter(|&&byte| byte != b':');
                let more = name.and_then(|_| modifiers(rest)).filter(|&more| more > 0);
                if let Some(more) = more
                    && let Some(&quote @ (b'"' | b'\'')) = rest.get(more + 1)
                {
                    let value = self.keep(line, at, at + more + 3);
                    return self.enter(line, value, 0, Kind::Value(quote), indent);
                }
            }
            _ => {}
        }
        self.keep(line, at, at + 1)
    }

    /// Goes into the PHP at `at`, whose opener is `open` bytes long.
    fn enter(&mut self, line: &[u8], at: usize, open: usize, kind: Kind, indent: usize) -> usize {
        let from = self.fill(LETTER, at, at + open);
        self.start(
            line,
            from,
            Code::new(self.settings, kind, indent, b"", Role::Plain),
        )
    }

    /// Reads PHP that starts at `from`: to its end, or to the line's, where it goes on.
    fn start(&mut self, line: &[u8], from: usize, mut code: Code) -> usize {
        let indent = code.indent;
        let mut kind = code.kind;
        if let Some((_, end)) = kind.end(&line[from..]) {
            code.kind = kind;
            return self.ended(from, from + end, &code, indent);
        }
        code.start(&line[from..]);
        code.kind = kind;
        let with = letter_of(&code);
        self.part = Part::Code(code);
        self.fill(with, from, line.len())
    }

    /// Goes on with the PHP of a line before, from `at`.
    fn code(&mut self, line: &[u8], at: usize, indent: usize) -> usize {
        let Part::Code(mut code) = std::mem::replace(&mut self.part, Part::Markup) else {
            return line.len();
        };
        if let Some((_, end)) = code.kind.end(&line[at..]) {
            return self.ended(at, at + end, &code, indent);
        }
        code.php.read(&line[at..], indent);
        let with = letter_of(&code);
        self.part = Part::Code(code);
        self.fill(with, at, line.len())
    }

    /// The PHP `code` ends at `to`: its directive does what it does there.
    fn ended(&mut self, from: usize, to: usize, code: &Code, indent: usize) -> usize {
        match code.kind {
            Kind::Arguments { several, .. } => {
                if let Some((_, name)) = code.opens() {
                    let role = self.role(name, true, several);
                    self.mark(to, code.indent, role, name);
                }
            }
            Kind::Block => self.mark(to, indent, Role::Ends, &END_PHP[1..]),
            Kind::Echo(..) | Kind::Tag | Kind::Value(_) => {}
        }
        self.fill(letter_of(code), from, to)
    }

    /// Reads what an `@` starts at `at`.
    fn at_sign(&mut self, line: &[u8], at: usize, indent: usize) -> usize {
        let rest = &line[at + 1..];
        let word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte >= 0x80;
        if line[..at].last().is_some_and(word) {
            return self.keep(line, at, at + 1);
        }
        // An echo or a directive after a second `@` is text.
        if rest.starts_with(b"{{") || rest.starts_with(b"{!!") {
            return self.keep(line, at, at + 3);
        }
        if let Some(name) = rest.strip_prefix(b"@") {
            return self.keep(line, at, at + 2 + name_len(name).unwrap_or(0));
        }
        let Some((len, _)) = directive(rest) else {
            let len = name_len(rest).unwrap_or(0);
            return self.keep(line, at, at + 1 + len);
        };
        let (name, after) = rest.split_at(len);
        let end = at + 1 + len;
        let blanks = (after.iter())
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        let called = after.get(blanks) == Some(&b'(') && !is_at_rule(name);
        let role = self.role(name, called, false);
        if called {
            let with = if role == Role::Plain { LETTER } else { b' ' };
            let from = self.fill(with, at, end + blanks);
            let kind = Kind::Arguments {
                depth: 0,
                quote: 0,
                several: false,
            };
            return self.start(
                line,
                from,
                Code::new(self.settings, kind, indent, name, role),
            );
        }
        if role == Role::Plain {
            return self.keep(line, at, end);
        }
        self.mark(at, indent, role, name);
        self.verbatim = name.eq_ignore_ascii_case(b"verbatim");
        let from = self.fill(b' ', at, end);
        if name.eq_ignore_ascii_case(b"php") {
            return self.start(
                line,
                from,
                Code::new(self.settings, Kind::Block, indent, name, role),
            );
        }
        from
    }
}

/// What stands for `code`: blanks where it opens or closes a level, letters where the page has a word.
fn letter_of(code: &Code) -> u8 {
    match code.opens() {
        Some((Role::Plain, _)) => LETTER,
        Some(_) => b' ',
        None if code.kind == Kind::Block => b' ',
        None => LETTER,
    }
}
