//! The PHP of a Blade template that goes on past its line (ADR 0372): where it ends, and PHP's rules for
//! the lines in it.
//!
//! Must not depend on: `buffer`; it reads bytes. A line is read once for the end and once by PHP's rules.

use super::super::pass::{Head, Lexer};
use super::super::php::Php;
use super::super::{Answer, Settings};
use super::directive;
use crate::blade::Role;

/// What a stretch of PHP is, which says how it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// An echo, with its opener and closer.
    Echo(&'static [u8], &'static [u8]),
    /// `@php … @endphp`.
    Block,
    /// `<?php … ?>`.
    Tag,
    /// The value of a component's `:name`, ended by this quote.
    Value(u8),
    /// A directive's `( … )`: how deep in brackets, in which string or 0, and whether a `,` came.
    Arguments {
        depth: usize,
        quote: u8,
        several: bool,
    },
}

/// The words of directives whose `( … )` is a condition, as an `if`'s.
const CONDITIONS: [&[u8]; 4] = [b"if", b"elseif", b"unless", b"while"];

pub(super) struct Code {
    pub(super) kind: Kind,
    /// The indentation of the line it starts on.
    pub(super) indent: usize,
    pub(super) php: Php,
    /// Its directive's name, and its role with one argument.
    name: Vec<u8>,
    role: Role,
}

impl Code {
    pub(super) fn new(
        settings: Settings,
        kind: Kind,
        indent: usize,
        name: &[u8],
        role: Role,
    ) -> Self {
        let size = settings.indent_size();
        let further = match kind {
            Kind::Tag => 0,
            _ => size,
        };
        Self {
            kind,
            indent,
            php: Php::piece(settings, indent.saturating_add(further)),
            name: name.to_vec(),
            role,
        }
    }

    /// The role and the name of the directive whose `( … )` it is.
    pub(super) fn opens(&self) -> Option<(Role, &[u8])> {
        matches!(self.kind, Kind::Arguments { .. }).then_some((self.role, &self.name))
    }

    /// Reads `text`, the PHP of the line it starts on, which has no end there.
    pub(super) fn start(&mut self, text: &[u8]) {
        let condition = CONDITIONS
            .iter()
            .any(|word| self.name.eq_ignore_ascii_case(word));
        if condition && matches!(self.kind, Kind::Arguments { .. }) {
            self.php.read(&[b"if ", text].concat(), self.indent);
        } else {
            self.php.read(text, self.indent);
        }
    }

    /// Whether a line that starts with `text` is not in it: its end is still to be typed.
    pub(super) fn is_left_by(&self, text: &[u8]) -> bool {
        let quoted = matches!(self.kind, Kind::Arguments { quote, .. } if quote != 0);
        if quoted || self.php.is_inside() || matches!(self.kind, Kind::Tag | Kind::Value(_)) {
            return false;
        }
        match text {
            [b'<', next, ..] => next.is_ascii_alphabetic() || matches!(next, b'/' | b'!'),
            [b'{', b'{', ..] | [b'{', b'!', b'!', ..] => true,
            [b'@', name @ ..] => {
                let role = directive(name).map(|(_, role)| role);
                !self.ends_at(text) && role.is_some_and(|role| role != Role::Plain)
            }
            _ => false,
        }
    }

    /// Whether `text` starts with its closer.
    fn ends_at(&self, text: &[u8]) -> bool {
        match self.kind {
            Kind::Echo(_, closer) => text.starts_with(closer),
            Kind::Block => super::line::ends_php(text),
            Kind::Value(quote) => text.first() == Some(&quote),
            // PHP's rules know both.
            Kind::Tag | Kind::Arguments { .. } => false,
        }
    }

    pub(super) fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.ends_at(head.text()) {
            return Some(Answer::Column(self.indent));
        }
        self.php.answer(head, new)
    }
}

impl Kind {
    /// Where it ends in `text`, which it goes on in from the start: before its closer and past it.
    pub(super) fn end(&mut self, text: &[u8]) -> Option<(usize, usize)> {
        let closer = |closer: &[u8]| {
            let at = text
                .windows(closer.len())
                .position(|found| found == closer)?;
            Some((at, at + closer.len()))
        };
        match self {
            // One with another opener before its closer is being typed. The first of the two ends the
            // search, so that a line of openers costs its length.
            Self::Echo(opener, close) => (0..text.len()).find_map(|at| {
                let rest = &text[at..];
                let past = if rest.starts_with(close) {
                    close.len()
                } else {
                    0
                };
                (past > 0 || rest.starts_with(opener)).then_some((at, at + past))
            }),
            Self::Block => {
                let at = (0..text.len()).find(|&at| super::line::ends_php(&text[at..]))?;
                Some((at, at + super::line::END_PHP.len()))
            }
            Self::Tag => closer(b"?>"),
            // The quote is HTML's.
            Self::Value(quote) => closer(&[*quote]).map(|(at, _)| (at, at)),
            Self::Arguments {
                depth,
                quote,
                several,
            } => arguments_end(text, depth, quote, several),
        }
    }
}

/// Where the `)` of a directive is in `text`, with PHP's strings read whole.
fn arguments_end(
    text: &[u8],
    depth: &mut usize,
    quote: &mut u8,
    several: &mut bool,
) -> Option<(usize, usize)> {
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        match byte {
            b'\\' if *quote != 0 => at += 1,
            _ if *quote != 0 => {
                if byte == *quote {
                    *quote = 0;
                }
            }
            b'"' | b'\'' => *quote = byte,
            b'(' | b'[' | b'{' => *depth += 1,
            b')' if *depth <= 1 => return Some((at, at + 1)),
            b')' | b']' | b'}' => *depth = depth.saturating_sub(1).max(1),
            b',' if *depth == 1 => *several = true,
            _ => {}
        }
        at += 1;
    }
    None
}
