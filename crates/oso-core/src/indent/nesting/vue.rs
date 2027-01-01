//! What a Vue component has beside HTML's indentation rules (ADR 0367, step 5): scripts and styles at
//! their tag's column, a directive's value and a `{{ }}` as code, and parts oso does not read, kept.
//!
//! Must not depend on: `buffer`; it reads bytes. Each value or `{{ }}` looks for its end once a line,
//! and starts after the one before, so a line costs what [`super::scan`] says.
//!
//! - A `{{ }}` ends at its first `}}`, and a value at its quote, in a string too, as Vue has it. A
//!   `{{` that a line starting with a tag or another `{{` follows is being typed, and ends there.
//! - A part with a name of its own, as `<i18n>`, or in a language oso does not read, as Pug, keeps its
//!   lines. A `<script>` with `lang="tsx"` or `jsx` has elements.
//! - A style in SCSS is read by SCSS's own rules, from the line after its tag to the one that starts with its end tag.
//! - Names are compared as written: `<Link>` is a component, and `<link>` has no end tag.

use super::super::braces::Rules;
use super::super::pass::{Lexer as _, MAX_DEPTH};
use super::{Before, Dialect, Element, Kind, Language, Name, Nesting, is_void, tag_name};

/// What an attribute's value is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Attribute {
    #[default]
    Plain,
    /// A directive's, read as JavaScript.
    Code,
    /// The part's language.
    Lang,
}

impl Attribute {
    fn of(name: &[u8]) -> Self {
        match name {
            b"lang" => Self::Lang,
            [b':' | b'@' | b'#' | b'.', ..] | [b'v', b'-', ..] => Self::Code,
            _ => Self::Plain,
        }
    }
}

/// The language a part's `lang` names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Lang {
    #[default]
    None,
    Html,
    Script,
    Jsx,
    Css,
    Scss,
    Other,
}

impl Lang {
    fn of(value: &[u8]) -> Self {
        match value {
            b"" => Self::None,
            b"html" => Self::Html,
            b"js" | b"javascript" | b"ts" | b"typescript" => Self::Script,
            b"jsx" | b"tsx" => Self::Jsx,
            b"css" | b"less" | b"postcss" => Self::Css,
            b"scss" => Self::Scss,
            _ => Self::Other,
        }
    }
}

/// What the start tag at hand says: the attribute read last, and its part's language.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct StartTag {
    attribute: Attribute,
    lang: Lang,
}

impl StartTag {
    /// What a part's text is, whose tag's name says `element`: kept as it is in a language it
    /// cannot be in.
    pub(super) fn content_of(self, element: Element) -> Element {
        match (element, self.lang) {
            (_, Lang::None)
            | (Element::Normal, Lang::Html)
            | (Element::Script, Lang::Script | Lang::Jsx)
            | (Element::Style, Lang::Css | Lang::Scss) => element,
            _ => Element::Verbatim,
        }
    }

    /// Whether the part's text is SCSS, which is read by its own rules ([`super::Nesting::scss`]).
    pub(super) fn is_scss(self) -> bool {
        self.lang == Lang::Scss
    }

    pub(super) fn is_jsx(self) -> bool {
        self.lang == Lang::Jsx
    }
}

/// What ends code inside HTML.
#[derive(Clone, Copy, Debug)]
pub(super) enum Closer {
    Quote(u8),
    Braces,
}

impl Closer {
    pub(super) fn of(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Value(quote) => Some(Self::Quote(quote)),
            Kind::Hole => Some(Self::Braces),
            _ => None,
        }
    }

    pub(super) fn len(self) -> usize {
        match self {
            Self::Quote(_) => 1,
            Self::Braces => 2,
        }
    }

    pub(super) fn matches(self, found: &[u8]) -> bool {
        match self {
            Self::Quote(quote) => found == [quote],
            Self::Braces => found == b"}}",
        }
    }
}

impl Kind {
    /// Whether what is in it ends where its closer or end tag comes, whatever is open there.
    pub(super) fn is_raw(self) -> bool {
        matches!(
            self,
            Self::Tag(Element::Script | Element::Style) | Self::Value(_) | Self::Hole
        )
    }
}

/// Whether `line` starts with the tag of a part whose code is not indented.
pub(super) fn is_code_tag(line: &[u8]) -> bool {
    matches!(tag_name(&line[1..], false).as_bytes(), b"script" | b"style")
}

/// Whether a line, past its blanks, starts with a style's end tag.
pub(super) fn ends_style(line: &[u8]) -> bool {
    let end = line.strip_prefix(b"</");
    end.is_some_and(|end| tag_name(end, true).as_bytes() == b"style")
}

impl<F: Language> Nesting<F> {
    /// Hands what follows to SCSS's rules, after a line that leaves the lexer in a style in SCSS at column 0, with
    /// nothing open in it: a style's lines are not indented, so they count from 0 there too.
    pub(super) fn start_scss(&mut self) {
        let style = matches!(&self.open[..], [open] if open.kind == Kind::Tag(Element::Style) && open.indent == 0);
        if style
            && self.tag.is_scss()
            && self.dialect == Dialect::Css
            && !self.is_inside()
            && self.scss.is_none()
        {
            self.scss = Some(Box::new(Rules::fresh(self.settings)));
        }
    }

    /// What ends the value or `{{ }}` the lexer is in, if it is in one.
    pub(super) fn closer(&self) -> Option<Closer> {
        if self.dialect == Dialect::Html {
            return None;
        }
        let raw = self.open.iter().rfind(|open| open.is_raw())?;
        Closer::of(raw.kind)
    }

    /// Whether the lexer is in a `{{ }}` that a line starting with `text` is no part of.
    pub(super) fn leaves_hole(&self, text: &[u8]) -> bool {
        let html = match text {
            [b'<', next, ..] => next.is_ascii_alphabetic() || matches!(next, b'/' | b'!'),
            [b'{', b'{', ..] => true,
            _ => false,
        };
        F::VUE && html && matches!(self.closer(), Some(Closer::Braces))
    }

    /// The column of a line that starts with `text`, where HTML's rules have another: after a `{{`
    /// left open, at a value's closing quote, and at the end tag of a part whose lines are kept.
    pub(super) fn vue_column(&self, text: &[u8]) -> Option<usize> {
        if self.leaves_hole(text) && !text.starts_with(b"</") {
            let hole = self.open.iter().rposition(|open| open.kind == Kind::Hole)?;
            let size = self.settings.indent_size();
            let around = self.open[..hole].last();
            return Some(around.map_or(0, |open| open.indent.saturating_add(size)));
        }
        let open = self.open.last()?;
        let closes = match open.kind {
            Kind::Value(quote) => text.first() == Some(&quote),
            Kind::Tag(Element::Verbatim) if self.open.len() == 1 => {
                let end = text.strip_prefix(b"</");
                end.is_some_and(|end| tag_name(end, false) == open.name)
            }
            _ => false,
        };
        closes.then_some(open.indent)
    }

    /// What the element `name` holds: a part's own, or as in HTML.
    pub(super) fn vue_element(&mut self, name: &[u8]) -> Element {
        self.tag = StartTag::default();
        match name {
            b"script" if self.open.is_empty() => Element::Script,
            b"style" if self.open.is_empty() => Element::Style,
            b"template" => Element::Normal,
            _ if self.open.is_empty() => Element::Verbatim,
            b"pre" | b"textarea" => Element::Verbatim,
            _ if is_void(name) => Element::Void,
            _ => Element::Normal,
        }
    }

    /// Reads an attribute's name or value from `at`; none where HTML's rules read on.
    pub(super) fn vue_attribute(&mut self, line: &[u8], at: usize) -> Option<usize> {
        let rest = &line[at..];
        match rest[0] {
            quote @ (b'"' | b'\'') => {
                let attribute = std::mem::take(&mut self.tag.attribute);
                if attribute == Attribute::Lang {
                    let end = rest[1..].iter().position(|&byte| byte == quote);
                    self.tag.lang = Lang::of(&rest[1..][..end.unwrap_or(rest.len() - 1)]);
                }
                if attribute != Attribute::Code {
                    return None;
                }
                self.code_in_html(Kind::Value(quote), self.opens_at)
                    .then_some(at + 1)
            }
            b' ' | b'\t' | b'\r' | b'=' | b'/' | b'>' => None,
            _ => {
                let ends = |byte: &u8| {
                    byte.is_ascii_whitespace() || matches!(byte, b'=' | b'>' | b'/' | b'"' | b'\'')
                };
                let len = rest.iter().position(ends).unwrap_or(rest.len());
                let word = &rest[..len];
                let value = line[..at].trim_ascii_end().ends_with(b"=");
                if value && self.tag.attribute == Attribute::Lang {
                    self.tag.lang = Lang::of(word);
                }
                self.tag.attribute = if value {
                    Attribute::Plain
                } else {
                    Attribute::of(word)
                };
                Some(at + len)
            }
        }
    }

    /// Opens the `{{ }}` that starts at `at`, on a line indented to `indent`.
    pub(super) fn hole(&mut self, at: usize, indent: usize) -> usize {
        self.code_in_html(Kind::Hole, indent);
        at + 2
    }

    /// Goes into code in HTML, unless too much is open to keep where it ends.
    fn code_in_html(&mut self, kind: Kind, indent: usize) -> bool {
        if self.deeper > 0 || self.open.len() == MAX_DEPTH {
            return false;
        }
        self.push(kind, indent, Name::default());
        self.dialect = Dialect::Script { jsx: false };
        self.before = Before::Start;
        true
    }
}
