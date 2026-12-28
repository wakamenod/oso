//! A Blade template's indentation rules (ADR 0372, step 3): HTML's, with one level for what a directive
//! holds, and PHP's in what is PHP.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it reads the text itself, a line at a time.
//! The commands that have the whole text take the reader of ADR 0372's step 1.
//!
//! - Each line's echoes, comments, directives and PHP are taken out of it, letters or blanks in their
//!   place, and what is left goes to HTML's rules (`nesting`) with the directives to open and close.
//! - The PHP of an echo, a directive's `( … )`, a component's `:name="…"` and `@php` that goes on past its
//!   line is read by PHP's rules (`php`), from the line it starts on.
//! - A project's own directive holds lines if an end of its name is in the text: `LOOK_AHEAD` is read for it.
//! - What is being typed has no end yet: a line that starts with a tag, an echo or a directive that opens
//!   or closes something is not in it.

mod code;
mod line;

use super::nesting::{Mark, Nesting, Opener, Template};
use super::pass::{Head, Lexer, OPERATORS};
use super::{Answer, Settings};
use crate::blade::{Role, name_len, own_end};
use crate::rope::Rope;
use code::Code;

/// How far past an anchor the ends of a project's own directives are looked for.
const LOOK_AHEAD: usize = 256 << 10;

/// The most names of a project's own directives kept.
const MOST_OWN: usize = 32;

/// What the lexer is in at a point.
enum Part {
    /// HTML, with a script and a style among it.
    Markup,
    /// `{{-- --}}`.
    Comment,
    /// PHP that started on a line before, or on the one at hand.
    Code(Code),
}

pub(super) struct Blade {
    settings: Settings,
    html: Nesting<Template>,
    part: Part,
    /// Whether it is in an `@verbatim`, where there is no Blade.
    verbatim: bool,
    /// In an `<x-…>`'s start tag, the quote of the value at hand, or 0.
    tag: Option<u8>,
    /// The project's own directives whose end is in the text, and how far that was looked for.
    own: Vec<Opener>,
    looked: usize,
    last_indent: usize,
    /// The line at hand with its Blade taken out, and the directives in it: kept for their space.
    left: Vec<u8>,
    marks: Vec<Mark>,
}

impl Lexer for Blade {
    const MORE: &'static [&'static str] = OPERATORS;

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            html: Nesting::fresh(settings),
            part: Part::Markup,
            verbatim: false,
            tag: None,
            own: Vec::new(),
            looked: 0,
            last_indent: 0,
            left: Vec::new(),
            marks: Vec::new(),
        }
    }

    fn reset(&mut self, settings: Settings) {
        self.settings = settings;
        self.html.reset(settings);
        self.part = Part::Markup;
        self.verbatim = false;
        self.tag = None;
        self.last_indent = 0;
    }

    fn look_ahead(&mut self, rope: &Rope, from: usize, before: Option<&mut Self>) {
        if let Some(before) = before {
            self.own = std::mem::take(&mut before.own);
            self.looked = before.looked;
        }
        if self.looked == 0 {
            self.look(rope, from);
        }
    }

    /// HTML's, and a directive: one that opens or closes, or stands alone, but not one between the two.
    fn is_anchor(line: &[u8]) -> bool {
        match line.strip_prefix(b"@") {
            Some(name) => directive(name).is_some_and(|(_, role)| role != Role::Middle),
            None => Nesting::<Template>::is_anchor(line),
        }
    }

    fn is_inside(&self) -> bool {
        self.verbatim || !matches!(self.part, Part::Markup) || self.html.is_inside()
    }

    fn is_in_comment(&self) -> bool {
        match &self.part {
            Part::Markup => self.html.is_in_comment(),
            Part::Comment => true,
            Part::Code(code) => code.php.is_in_comment(),
        }
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let role = |text: &[u8]| Some(directive(text.strip_prefix(b"@")?)?.1);
        let holds = matches!(role(line), Some(Role::Opens | Role::Middle))
            && !line.windows(4).any(|found| found == b"@end");
        let closes = matches!(role(head), Some(Role::Ends | Role::Middle));
        let column = column.saturating_add(if holds { size } else { 0 });
        let column = Nesting::<Template>::after_line_before(settings, line, column, head);
        column.saturating_sub(if closes { size } else { 0 })
    }

    fn line(&mut self, text: &str, indent: usize) {
        self.read(text.as_bytes(), indent);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        let text = head.text();
        match &self.part {
            Part::Markup => {}
            Part::Comment => return Some(head.in_comment(new, None, self.last_indent)),
            Part::Code(code) if !code.is_left_by(text) => return code.answer(head, new),
            // Its directive holds the line, once the line ends its brackets.
            Part::Code(code) => {
                if let Some((Role::Opens, _)) = code.opens() {
                    let closes = text.starts_with(b"</") || self.closes(text);
                    let further = if closes {
                        0
                    } else {
                        self.settings.indent_size()
                    };
                    return Some(Answer::Column(code.indent.saturating_add(further)));
                }
            }
        }
        if !self.html.is_inside() {
            let column = if let Some(name) = text.strip_prefix(b"@") {
                directive(name).and_then(|(len, role)| {
                    self.html.directive_column(role, Opener::of(&name[..len]))
                })
            } else {
                text.strip_prefix(b"</")
                    .and_then(|name| self.html.end_tag_column(name))
            };
            if let Some(column) = column {
                return Some(Answer::Column(column));
            }
        }
        self.html.answer(head, new)
    }
}

impl Blade {
    fn closes(&self, text: &[u8]) -> bool {
        let role = text.strip_prefix(b"@").and_then(directive);
        role.is_some_and(|(_, role)| matches!(role, Role::Ends | Role::Middle))
    }

    /// Looks for the ends of directives that are not Laravel's in `rope`, from `from` on.
    fn look(&mut self, rope: &Rope, from: usize) {
        let to = rope.clip_offset(
            from.saturating_add(LOOK_AHEAD).min(rope.len()),
            crate::sum_tree::Bias::Left,
        );
        self.looked = to.max(1);
        // A name that a chunk's end cuts is put together here.
        let mut cut: Vec<u8> = Vec::new();
        for chunk in rope.chunks_in_range(from..to) {
            let bytes = chunk.as_bytes();
            if !cut.is_empty() {
                let more = bytes.len().min(CUT);
                cut.extend_from_slice(&bytes[..more]);
                let whole = std::mem::take(&mut cut);
                self.ends_in(&whole, true);
            }
            self.ends_in(bytes, false);
            let tail = &bytes[bytes.len().saturating_sub(CUT)..];
            if let Some(at) = tail.iter().rposition(|&byte| byte == b'@') {
                cut.extend_from_slice(&tail[at..]);
            }
        }
        self.ends_in(&cut, true);
    }

    /// Keeps what the `@end…`s in `bytes` end, but not one its end may cut; or the `first` in it alone.
    fn ends_in(&mut self, bytes: &[u8], first: bool) {
        let mut rest = bytes;
        while let Some(at) = rest.iter().position(|&byte| byte == b'@') {
            rest = &rest[at + 1..];
            let len = name_len(rest).filter(|&len| first || len < rest.len());
            let own = len.and_then(|len| own_end(&rest[..len]));
            if let Some(own) = own.filter(|own| Role::of(own, false, false) == Role::Plain) {
                let own = Opener::of(own);
                if self.own.len() < MOST_OWN && !self.own.contains(&own) {
                    self.own.push(own);
                }
            }
            if first {
                return;
            }
        }
    }

    /// The role of the directive `name`, a project's own among them.
    fn role(&self, name: &[u8], called: bool, several: bool) -> Role {
        match Role::of(name, called, several) {
            Role::Plain => {
                let held = |name: &[u8]| self.own.contains(&Opener::of(name));
                // `@unlessdisk` goes to `@enddisk`.
                let unless = name.split_at_checked(6);
                let unless = unless.filter(|(word, _)| word.eq_ignore_ascii_case(b"unless"));
                if held(name) || unless.is_some_and(|(_, name)| held(name)) {
                    Role::Opens
                } else {
                    Role::Plain
                }
            }
            role => role,
        }
    }
}

/// How many bytes of a name that a chunk's end cuts are kept: `@end` and what an [`Opener`] holds.
const CUT: usize = 24;

/// The length of the directive's name that `text`, after an `@`, starts with, and its role by it.
fn directive(text: &[u8]) -> Option<(usize, Role)> {
    let len = name_len(text)?;
    if crate::blade::modifiers(&text[len..]).is_some() {
        return None;
    }
    let called = text[len..].trim_ascii_start().starts_with(b"(");
    Some((len, Role::of(&text[..len], called, false)))
}

/// Whether a line of a template that starts with `head` closes a level, so that `RET` puts it in its place.
pub(crate) fn starts_with_closing_word(head: &[u8]) -> bool {
    let role = head.strip_prefix(b"@").and_then(directive);
    role.is_some_and(|(_, role)| matches!(role, Role::Ends | Role::Middle))
}
