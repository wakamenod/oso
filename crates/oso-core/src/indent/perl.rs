//! Perl's indentation rules (ADR 0391, step 2), over the pieces that the reader of its colours finds.
//!
//! Must not depend on: `buffer`, or what highlighting found; it reads the text itself.
//!
//! - **Exact columns:** a block's lines go one level past the statement that opens it, and its `{` and `}` with that
//!   statement. So does the first element of a list or a hash whose bracket ends its line, past the line of that
//!   bracket, and the others keep their distance from it, as where numbers line up at their right ends.
//! - **Shape:** any other line that goes on with a statement keeps its distance from the statement's first line, and goes
//!   with it; one that stands no deeper than that goes one level in, but for one that starts with a bracket, which may
//!   stand with that line. A comment below one that stands beside code goes with that code too. A new line goes where the last such line is, or one
//!   level in.
//! - **A table stays as it is written:** a list whose first element stands at column 0, though its bracket's line does not.
//!   Programs write such, as thousands of numbers, and no one by hand.
//! - **These stay as they are written:** a line that starts in a quoted text, a heredoc, POD, a `format` or what follows
//!   `__END__`, with the line that ends it; one that is POD at column 0, or would be there; a comment at column 0, as code is taken out by one;
//!   and the label of a loop.
//! - A pass starts at a `sub NAME` or a `package NAME` at column 0. It has read the text before it from the start, up to
//!   [`LOOK_BACK`], to know whether that line stands in a text.

use std::ops::Range;

use super::pass::{Head, Lexer, MAX_DEPTH, is_word_byte, measure, starts_with_word};
use super::{Answer, LINE_LOOKBACK, Settings};
use crate::perl::{State, Token, starts_definition};
use crate::rope::Rope;

/// How much of the text's start a pass that starts later reads.
const LOOK_BACK: usize = LINE_LOOKBACK;

/// The words of a statement whose `{` opens its block, and which that block's `}` ends.
const BLOCK_WORDS: [&[u8]; 24] = [
    b"ADJUST",
    b"AUTOLOAD",
    b"BEGIN",
    b"CHECK",
    b"DESTROY",
    b"END",
    b"INIT",
    b"UNITCHECK",
    b"catch",
    b"class",
    b"continue",
    b"default",
    b"defer",
    b"else",
    b"elsif",
    b"finally",
    b"for",
    b"foreach",
    b"given",
    b"if",
    b"package",
    b"sub",
    b"try",
    b"unless",
];
const MORE_BLOCK_WORDS: [&[u8]; 4] = [b"method", b"until", b"when", b"while"];

/// The words after which a `{` opens a block whose value goes on with the statement.
const VALUE_BLOCKS: [&[u8]; 8] = [
    b"any", b"do", b"eval", b"first", b"grep", b"map", b"sort", b"sub",
];

/// Where a line is written, and where the command puts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Place {
    written: usize,
    at: usize,
}

impl Place {
    /// Whether it is not at column 0, neither before nor after.
    fn is_deep(self) -> bool {
        self.written > 0 && self.at > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The file, or a `{` whose lines are statements.
    Block,
    /// A bracket that ends its line, whose lines are elements.
    List,
    /// Any other bracket: its lines keep their shape.
    Group,
}

/// What came last in a bracket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    /// Nothing of a statement or an element yet.
    Start,
    /// Its first word alone: a label's, if a `:` follows.
    First,
    /// A name or a value, after which a `{` or a `[` takes an element of it.
    Value,
    Other,
}

/// A bracket still open, and the statement or element at hand directly in it.
#[derive(Clone, Copy, Debug)]
struct Open {
    kind: Kind,
    /// Where its closer goes, and what its lines count from.
    from: Place,
    /// Whether its closer ends the statement around it.
    ends: bool,
    last: Last,
    /// The first line of the statement or element at hand; in a group, of the one around it.
    statement: Place,
    /// The last line that went on with it.
    latest: Option<Place>,
    /// The first line of its elements, in a list.
    first: Option<Place>,
    /// Whether it is a list that a program wrote, whose lines stay.
    table: bool,
    /// Whether the statement at hand started with a word whose `{` opens its block, and whether that came.
    block: bool,
    /// Whether the last word was one after which a `{` opens a block.
    value_block: bool,
    /// Whether it may be a hash, for all that is known: a `{` with no block's word before it, in which nothing ended yet.
    maybe_hash: bool,
}

impl Open {
    fn new(kind: Kind, from: Place, statement: Place, ends: bool) -> Self {
        Self {
            kind,
            from,
            ends,
            last: Last::Start,
            statement,
            latest: None,
            first: None,
            table: false,
            block: false,
            value_block: false,
            maybe_hash: false,
        }
    }

    /// Whether a first element written at `column` makes it a table.
    fn starts_table(&self, column: usize) -> bool {
        self.kind == Kind::List && column == 0 && self.from.is_deep()
    }

    fn start(&mut self, place: Place) {
        self.latest = None;
        (self.block, self.value_block) = (false, false);
        if self.kind != Kind::Group {
            self.statement = place;
        }
    }
}

pub(super) struct Perl {
    settings: Settings,
    state: State,
    /// The file, then the brackets open.
    open: Vec<Open>,
    /// Brackets open past [`MAX_DEPTH`].
    deeper: usize,
    /// The column of the nearest line before that is not blank.
    last: usize,
    /// Whether that ends with a comment beside its code, or is one that stands below such a one.
    beside: bool,
    /// The pieces of a line, kept for the next one's.
    pieces: Vec<(Range<usize>, Token)>,
    /// How far the text was read from its start, and how that left it, for the passes that start later.
    start: (usize, State),
}

impl Lexer for Perl {
    fn fresh(settings: Settings) -> Self {
        let file = Open::new(Kind::Block, Place::default(), Place::default(), false);
        Self {
            settings,
            state: State::default(),
            open: vec![file],
            deeper: 0,
            last: 0,
            beside: false,
            pieces: Vec::new(),
            start: (0, State::default()),
        }
    }

    fn look_ahead(&mut self, rope: &Rope, from: usize, before: Option<&mut Self>) {
        let (mut at, mut state) = before.map_or((0, State::default()), |before| before.start);
        if (at..=LOOK_BACK).contains(&from) {
            let text: String = rope.chunks_in_range(at..from).collect();
            for line in text.split_inclusive('\n') {
                state.read(line, |_, _| {});
            }
            at = from;
            if state.is_in_text() {
                self.state = state;
            }
        }
        self.start = (at, state);
    }

    fn is_anchor(line: &[u8]) -> bool {
        starts_definition(line)
    }

    fn is_inside(&self) -> bool {
        self.state.is_in_text()
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, head: &[u8]) -> usize {
        let size = settings.indent_size();
        let mut column = column;
        if matches!(line.trim_ascii_end().last(), Some(b'{' | b'[' | b'(')) {
            column = column.saturating_add(size);
        }
        if matches!(head.first(), Some(b'}' | b']' | b')')) {
            column = column.saturating_sub(size);
        }
        column
    }

    fn line(&mut self, text: &str, indent: usize) {
        let written = measure(text, self.settings.tab_width());
        if written.blank {
            self.state.read(text, |_, _| {});
            return;
        }
        if self.state.is_in_heredoc() {
            // It stands apart from the statement that began it, which may have ended.
            self.state.read(text, |_, _| {});
            self.last = indent;
            return;
        }
        let in_text = self.state.is_in_text();
        let in_format = self.state.is_in_format();
        self.last = indent;
        let place = Place {
            written: written.column,
            at: indent,
        };
        let mut pieces = std::mem::take(&mut self.pieces);
        pieces.clear();
        (self.state).read(text, |range, token| pieces.push((range, token)));
        let first = pieces.first().map(|(_, token)| *token);
        let last = pieces.last().map(|(_, token)| *token);
        let comment = last == Some(Token::Comment);
        self.beside = comment && (first != Some(Token::Comment) || self.beside);
        let mut opens = place;
        // A text that goes on to this line tells nothing of where its statement's lines go.
        let mut head = !in_text;
        for (at, (range, token)) in pieces.iter().enumerate() {
            let piece = &text.as_bytes()[range.clone()];
            match token {
                Token::Comment | Token::Pod | Token::Heading(_) => continue,
                _ => {}
            }
            if std::mem::take(&mut head) {
                self.begin(piece, place);
            } else {
                self.start_here(piece, opens);
            }
            let ends_line = pieces[at + 1..]
                .iter()
                .all(|(_, token)| *token == Token::Comment);
            match token {
                Token::Open(_) => self.open_bracket(piece[0], opens, ends_line),
                Token::Close(_) => self.close_bracket(&mut opens),
                _ => self.piece(piece, *token),
            }
        }
        self.pieces = pieces;
        // A statement ends with a `format`'s last line.
        if (in_format || self.state.is_in_format())
            && let Some(top) = self.open.last_mut()
        {
            top.last = Last::Start;
        }
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.state.is_in_text() {
            return Some(if new {
                Answer::Column(self.last)
            } else {
                Answer::Keep
            });
        }
        let text = head.text();
        if !new && stays(text, head.column()) {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        let top = self.open.last()?;
        let size = self.settings.indent_size();
        // How much deeper than its statement's first line one is written that is there.
        let deeper = head.column().saturating_sub(top.statement.written);
        let kept = (!new && deeper > 0).then(|| top.statement.at.saturating_add(deeper));
        let level = top.from.at.saturating_add(size);
        let closes = matches!(text.first(), Some(b'}' | b')' | b']'));
        let table = top.table || (top.first.is_none() && !new && top.starts_table(head.column()));
        if table && !closes {
            return Some(if new {
                Answer::Column(self.last)
            } else {
                Answer::Keep
            });
        }
        if self.beside && !new && text.first() == Some(&b'#') && deeper > 0 {
            return kept.map(Answer::Column);
        }
        Some(Answer::Column(match text.first() {
            Some(b'}' | b')' | b']') if top.kind != Kind::Group => top.from.at,
            Some(b'}' | b')' | b']') => kept.unwrap_or(top.from.at),
            _ if top.last == Last::Start && top.kind != Kind::Group => {
                match top.first.filter(|_| top.kind == Kind::List) {
                    _ if self.open.len() == 1 => 0,
                    // Numbers that line up at their right ends stay so.
                    Some(first) if new || head.column() > top.from.written => {
                        let column = if new { first.written } else { head.column() };
                        let at = (first.at + column).saturating_sub(first.written);
                        if at > top.from.at { at } else { level }
                    }
                    _ => level,
                }
            }
            Some(b'{') if top.kind == Kind::Block && top.block => top.statement.at,
            // `my $x =`, and its `[` below.
            Some(b'{' | b'[' | b'(') if !new && deeper == 0 && top.kind != Kind::Group => {
                top.statement.at
            }
            _ => kept.unwrap_or_else(|| {
                let opener = match top.kind {
                    Kind::Group => level,
                    _ => top.statement.at.saturating_add(size),
                };
                let latest = top.latest.filter(|_| new).map(|latest| latest.at);
                latest.unwrap_or(opener)
            }),
        }))
    }
}

/// Whether a line that starts with `text`, written at `column`, stays there: a comment at the line's start, a loop's label,
/// and what would be POD or the code's end at column 0, wherever it is, so that no move makes it that.
fn stays(text: &[u8], column: usize) -> bool {
    let at_start = match text {
        [b'#', ..] => column == 0,
        [b'=', next, ..] => next.is_ascii_alphabetic(),
        _ => [&b"__END__"[..], b"__DATA__"]
            .iter()
            .any(|word| starts_with_word(text, word)),
    };
    let name = (text.iter())
        .take_while(|&&byte| is_word_byte(byte) && !byte.is_ascii_lowercase())
        .count();
    let rest = &text[name..];
    at_start || (name > 0 && rest.starts_with(b":") && !rest.starts_with(b"::"))
}

impl Perl {
    /// Before the first piece of a line.
    fn begin(&mut self, piece: &[u8], place: Place) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let closes = matches!(piece[0], b'}' | b')' | b']') && piece.len() == 1;
        if top.last == Last::Start && !closes {
            top.start(place);
            if top.kind == Kind::Group {
                top.latest = Some(place);
            }
            if top.first.is_none() {
                top.table = top.starts_table(place.written);
                top.first = Some(place);
            }
        } else if !(closes || top.block && piece == b"{") {
            top.latest = Some(place);
        }
    }

    /// Before a piece that is not the first of its line: one that starts a statement there.
    fn start_here(&mut self, piece: &[u8], opens: Place) {
        if let Some(top) = self.open.last_mut()
            && top.last == Last::Start
            && top.kind == Kind::Block
            && !matches!(piece[0], b'}' | b';')
        {
            top.start(opens);
        }
    }

    fn open_bracket(&mut self, byte: u8, opens: Place, ends_line: bool) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let statement = top.statement;
        let (starts, value) = (top.last == Last::Start, top.last == Last::Value);
        let own = byte == b'{' && top.kind == Kind::Block && (top.block || starts);
        let maybe_hash = byte == b'{' && !top.block;
        let block = own || (byte == b'{' && top.value_block);
        // `sub ($x) {` is one still.
        top.value_block &= byte == b'(';
        // `$x{` and `$x[` take an element.
        let open = if own {
            top.block = false;
            Open::new(Kind::Block, statement, statement, true)
        } else if block {
            Open::new(Kind::Block, opens, opens, false)
        } else if ends_line && !(value && byte != b'(') {
            Open::new(Kind::List, opens, opens, false)
        } else {
            Open::new(Kind::Group, opens, statement, false)
        };
        let open = Open { maybe_hash, ..open };
        top.last = Last::Other;
        if self.deeper > 0 || self.open.len() > MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
        } else {
            self.open.push(open);
        }
    }

    /// Closes the innermost bracket. What the line opens after it counts from the line that opened that one.
    fn close_bracket(&mut self, opens: &mut Place) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let closed = if self.open.len() > 1 {
            self.open.pop()
        } else {
            None
        };
        if let Some(closed) = closed
            && closed.from.at < opens.at
        {
            *opens = closed.from;
        }
        if let Some(top) = self.open.last_mut() {
            let ends = closed.is_none_or(|closed| closed.ends);
            top.last = if ends { Last::Start } else { Last::Value };
        }
    }

    fn piece(&mut self, piece: &[u8], token: Token) {
        if self.deeper > 0 {
            return;
        }
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let first = top.last == Last::Start;
        if first && matches!(token, Token::Keyword | Token::Definition) {
            top.block =
                BLOCK_WORDS.binary_search(&piece).is_ok() || MORE_BLOCK_WORDS.contains(&piece);
            // `sub {` alone is a value.
            top.block &= piece != b"sub" || token == Token::Definition;
        }
        let word = matches!(token, Token::Keyword | Token::Function | Token::Sign);
        top.value_block = word && VALUE_BLOCKS.contains(&piece)
            || (top.value_block && token == Token::Sign && piece[0] == b'(');
        top.last = match (token, piece) {
            (Token::Sign, b";") => {
                top.maybe_hash = false;
                Last::Start
            }
            (Token::Sign, b"=>") if top.maybe_hash && top.kind == Kind::Block => {
                (top.kind, top.ends) = (Kind::List, false);
                Last::Other
            }
            (Token::Sign, b":") if top.last == Last::First => Last::Start,
            (Token::Sign | Token::Constant | Token::Type, [byte, ..])
                if first && is_word_byte(*byte) =>
            {
                Last::First
            }
            (Token::Sign, b",") if top.kind != Kind::Block => Last::Start,
            (Token::Sign, b"=>") | (Token::Keyword, _) => Last::Other,
            (Token::Sign, b"->") | (Token::Variable | Token::Defined, _) => Last::Value,
            _ => Last::Other,
        };
    }
}
