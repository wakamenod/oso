//! Haskell's indentation rules (ADR 0375). A line's indentation there is what the program means, and
//! often several places are right, so the rules offer a place to a new line and never move one that
//! has text: `TAB` and `DEL` go through the places it could take instead ([`Places`]).
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it lexes the text itself.
//!
//! - A block (`do`, `of`, `where`, `let`) has the column of its first item, and a line at that column
//!   starts another. One further out ends the block, and one further in goes on with the item.
//! - A new line goes one level in after what must go on, such as `do`, `=` or an operator; under what
//!   comes first in a bracket; to a comment's column after a comment; and otherwise to the item's
//!   column, as another item is the most likely. Text pushed down goes on with its item.
//! - A line inside a string keeps its indentation, and one inside a comment goes to the line before's.

mod open;
mod words;

use open::{Block, End, Inside, Open, file};
use words::{Token, is_declaration, next_token, opens_line_after};

use super::pass::{Columns, Head, Lexer, MAX_COLUMN, MAX_DEPTH, starts_with_word};
use super::places::Places;
use super::{Answer, Settings};

pub(super) struct Haskell {
    settings: Settings,
    inside: Inside,
    /// The file's block first, at column 0.
    open: Vec<Open>,
    /// Where in `open` the brackets are, and the blocks of `let`s: a search for one at each token
    /// would go through all that is open.
    brackets: Vec<usize>,
    lets: Vec<usize>,
    /// Whether more was open than [`MAX_DEPTH`], until the next declaration.
    lost: bool,
    /// The columns of the `if`s without their `else`.
    ifs: Vec<usize>,
    /// The block a word opened whose first item has not come yet.
    pending: Option<Block>,
    /// Whether what the line before ends with goes on, and how.
    end: End,
    /// Whether the `in` that starts the line at hand has ended its `let`.
    let_ended: bool,
    /// The indentation of the last line of code.
    base: usize,
    /// The indentation of the last line of any kind.
    last: usize,
    /// The column of the comment just before, if a comment is.
    comment: Option<usize>,
}

impl Lexer for Haskell {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            inside: Inside::Code,
            open: vec![Open::Block(file())],
            brackets: Vec::new(),
            lets: Vec::new(),
            lost: false,
            ifs: Vec::new(),
            pending: None,
            end: End::Whole,
            let_ended: false,
            base: 0,
            last: 0,
            comment: None,
        }
    }

    fn is_anchor(line: &[u8]) -> bool {
        is_declaration(line)
    }

    fn is_inside(&self) -> bool {
        self.inside != Inside::Code
    }

    fn is_in_comment(&self) -> bool {
        matches!(self.inside, Inside::Comment(_))
    }

    fn line(&mut self, text: &str, indent: usize) {
        let bytes = text.as_bytes();
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let blanks = |byte: &&u8| matches!(byte, b' ' | b'\t');
        let lead = bytes.iter().take_while(blanks).count();
        if lead == bytes.len() {
            return;
        }
        self.last = indent;
        let mut at = lead;
        if self.inside == Inside::Code {
            let rest = &bytes[lead..];
            // The preprocessor's line is of no block.
            if lead == 0 && rest[0] == b'#' && rest.get(1).is_some_and(u8::is_ascii_lowercase) {
                return;
            }
            match next_token(rest) {
                Token::Comment => {
                    self.comment = Some(indent);
                    return;
                }
                Token::OpenComment => self.comment = Some(indent),
                _ => self.begin(indent, rest),
            }
        } else {
            at = self.leave(bytes, lead);
        }
        let columns = Columns::new(text, lead, indent, self.settings.tab_width());
        self.scan(bytes, at, columns);
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        match self.inside {
            Inside::Gap | Inside::Lines => return Some(Answer::Keep),
            Inside::Comment(_) if new => return Some(Answer::Column(self.last)),
            Inside::Comment(_) => return Some(Answer::Keep),
            Inside::Code => {}
        }
        // A blank line starts nothing: Org's `RET` asks about the new line so.
        if !new && !head.text().is_empty() {
            return Some(Answer::Keep);
        }
        (!self.lost).then(|| Answer::Column(self.new_line(head.text())))
    }

    fn after_line_before(settings: Settings, line: &[u8], column: usize, _: &[u8]) -> usize {
        if opens_line_after(line) {
            column.saturating_add(settings.indent_size())
        } else {
            column
        }
    }
}

impl Haskell {
    /// The innermost block.
    fn block(&self) -> Block {
        self.blocks().next().copied().unwrap_or_else(file)
    }

    /// The innermost block, if no bracket is open inside it.
    fn item(&mut self) -> Option<&mut Block> {
        match self.open.last_mut() {
            Some(Open::Block(block)) => Some(block),
            _ => None,
        }
    }

    fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.open.iter().rev().filter_map(|open| match open {
            Open::Block(block) => Some(block),
            Open::Bracket { .. } => None,
        })
    }

    fn push(&mut self, open: Open) {
        if self.open.len() >= MAX_DEPTH {
            self.lost = true;
            return;
        }
        match open {
            Open::Bracket { .. } => self.brackets.push(self.open.len()),
            Open::Block(block) if block.is_let => self.lets.push(self.open.len()),
            Open::Block(_) => {}
        }
        self.open.push(open);
    }

    /// Ends all that is open but the outermost `len`.
    fn end_past(&mut self, len: usize) {
        self.open.truncate(len);
        for places in [&mut self.brackets, &mut self.lets] {
            while places.last().is_some_and(|&at| at >= len) {
                places.pop();
            }
        }
    }

    /// Starts a line of code at `indent` whose text is `rest`: it ends the blocks whose items are
    /// further in, starts an item, or goes on with one.
    fn begin(&mut self, indent: usize, rest: &[u8]) {
        self.base = indent;
        let closes = matches!(rest[0], b')' | b']' | b'}' | b',' | b';');
        let goes_on = ["then", "else", "of", "in"]
            .iter()
            .any(|word| starts_with_word(rest, word.as_bytes()));
        self.let_ended = starts_with_word(rest, b"in");
        if self.let_ended {
            self.end_let();
        }
        let outer = self.block().column;
        if let Some(block) = self.pending.take()
            && indent > outer
            && !closes
        {
            self.push(Open::Block(Block {
                column: indent,
                ..block
            }));
        } else if !closes || self.brackets.is_empty() {
            let further = |open: &Open| matches!(open, Open::Block(block) if block.column > indent);
            if let Some(at) = self.open.iter().position(further) {
                self.end_past(at.max(1));
            }
            let same = |open: &Open| matches!(open, Open::Block(block) if block.column == indent);
            if let Some(at) = self.open.iter().position(same).filter(|_| !goes_on) {
                self.end_past(at + 1);
                if indent == 0 {
                    self.lost = false;
                }
                let is_module = indent == 0 && starts_with_word(rest, b"module");
                if let Some(block) = self.item() {
                    *block = Block {
                        is_module,
                        value: None,
                        equals: None,
                        mark: None,
                        ..*block
                    };
                }
            }
        }
        if rest[0] == b',' {
            self.end_blocks_in_bracket();
        }
        if !matches!(rest[0], b')' | b']' | b'}')
            && let Some(Open::Bracket { line, .. }) = self.open.last_mut()
        {
            *line = Some((indent, rest[0] == b','));
        }
        if !goes_on {
            self.ifs.retain(|&column| column < indent);
        }
        let mark = (rest[0] == b'|' && rest.get(1) != Some(&b'|'))
            || matches!(next_token(rest), Token::Equals);
        if mark && let Some(block) = self.item() {
            block.mark = Some(indent);
        }
    }

    /// Reads on from inside a string or a comment, from byte `at`: where the code after it starts,
    /// or the line's end.
    fn leave(&mut self, bytes: &[u8], at: usize) -> usize {
        match self.inside {
            Inside::Code => at,
            Inside::Gap => {
                // The gap ends with the `\` that starts this line, if one does.
                self.inside = Inside::Code;
                if bytes[at] == b'\\' {
                    self.string(bytes, at + 1)
                } else {
                    at
                }
            }
            Inside::Lines => match words::lines_end(bytes, at) {
                Some(end) => {
                    self.inside = Inside::Code;
                    end
                }
                None => bytes.len(),
            },
            Inside::Comment(depth) => self.comment(bytes, at, depth),
        }
    }

    /// Reads a string from byte `at`, past its opening quote: where it ends.
    fn string(&mut self, bytes: &[u8], at: usize) -> usize {
        let (end, gap) = words::string_end(bytes, at);
        if gap {
            self.inside = Inside::Gap;
        }
        end
    }

    /// Reads a comment `depth` deep from byte `at`: where it ends.
    fn comment(&mut self, bytes: &[u8], at: usize, depth: usize) -> usize {
        let (end, depth) = words::comment_end(bytes, at, depth);
        self.inside = if depth == 0 {
            Inside::Code
        } else {
            Inside::Comment(depth)
        };
        end
    }

    /// Reads the line's code from `at`, and what its end leaves.
    fn scan(&mut self, bytes: &[u8], mut at: usize, mut columns: Columns<'_>) {
        // Whether the first token of a bracket, and of a value, comes next.
        let (mut bare, mut value) = (false, false);
        // Whether the token before was a `\`, after which a `case` opens a block.
        let mut lambda = false;
        while at < bytes.len() {
            if matches!(bytes[at], b' ' | b'\t') {
                at += 1;
                continue;
            }
            let token = next_token(&bytes[at..]);
            match token {
                Token::Comment => break,
                Token::OpenComment => {
                    at = self.comment(bytes, at + 2, 1);
                    continue;
                }
                _ => {}
            }
            let column = columns.at(at);
            self.start_token(token, column, (bare, value));
            (bare, value) = (false, false);
            let after_lambda = std::mem::take(&mut lambda);
            match token {
                Token::Comment | Token::OpenComment => {}
                Token::Word(len) => {
                    let word = &bytes[at..at + len];
                    let qualified = at > 0 && bytes[at - 1] == b'.';
                    if !qualified || matches!(word, b"do" | b"mdo") {
                        self.word(word, column, after_lambda);
                    }
                    at += len;
                }
                Token::Open { .. } => {
                    self.push(Open::Bracket {
                        column,
                        base: self.base,
                        first: None,
                        line: None,
                    });
                    bare = true;
                    at += 1;
                }
                Token::Close => {
                    self.close();
                    at += 1;
                }
                Token::Comma => {
                    self.end_blocks_in_bracket();
                    at += 1;
                }
                Token::Str => at = self.string(bytes, at + 1),
                Token::Lines => match words::lines_end(bytes, at + 3) {
                    Some(end) => at = end,
                    None => {
                        self.inside = Inside::Lines;
                        return;
                    }
                },
                Token::Equals | Token::Arrow => {
                    if matches!(token, Token::Equals)
                        && let Some(block) = self.item()
                    {
                        block.equals.get_or_insert(column);
                    }
                    value = true;
                    self.end = End::Opener;
                    at += if matches!(token, Token::Equals) { 1 } else { 2 };
                }
                Token::Lambda => {
                    lambda = true;
                    at += 1;
                }
                Token::Operator(len) => {
                    self.end = End::Operator;
                    at += len;
                }
                Token::Other(len) => at += len,
            }
        }
    }

    /// Reads that `token` starts at `column`: the first in a bracket if `bare`, or of a value if
    /// `value`, and of the block a word before opened.
    fn start_token(&mut self, token: Token, column: usize, (bare, value): (bool, bool)) {
        self.comment = None;
        self.end = End::Whole;
        if bare && let Some(Open::Bracket { first, .. }) = self.open.last_mut() {
            *first = Some(column);
        }
        if value && let Some(block) = self.item() {
            block.value = Some(column);
        }
        if let Some(block) = self.pending.take()
            && !matches!(token, Token::Open { brace: true })
        {
            self.push(Open::Block(Block { column, ..block }));
        }
    }

    /// What `word`, a word of code at `column`, does to the blocks.
    fn word(&mut self, word: &[u8], column: usize, after_lambda: bool) {
        let block = match word {
            b"do" | b"mdo" | b"rec" => Block::default(),
            b"where" => {
                // A `where` is of what is around a `do`.
                while matches!(self.open.last(), Some(Open::Block(block)) if !block.takes_where) {
                    self.end_past(self.open.len() - 1);
                }
                file()
            }
            b"of" => file(),
            b"case" | b"cases" if after_lambda => file(),
            b"let" => Block {
                is_let: true,
                ..file()
            },
            b"if" => {
                if self.ifs.len() < MAX_DEPTH {
                    self.ifs.push(column);
                }
                return;
            }
            b"else" => {
                self.ifs.pop();
                self.end = End::Opener;
                return;
            }
            b"then" => {
                self.end = End::Opener;
                return;
            }
            b"in" => {
                if !std::mem::take(&mut self.let_ended) {
                    self.end_let();
                }
                self.end = End::Opener;
                return;
            }
            _ => return,
        };
        // The file's items are at the margin, after its `module` line too.
        if word != b"where" || !self.block().is_module {
            self.end = End::Opener;
        }
        self.pending = Some(block);
    }

    /// Ends the innermost `let`, with what is in it.
    fn end_let(&mut self) {
        if let Some(&at) = self.lets.last() {
            self.end_past(at);
        }
    }

    /// Ends the innermost bracket, with the blocks in it.
    fn close(&mut self) {
        if let Some(&at) = self.brackets.last() {
            self.end_past(at);
        }
    }

    /// Ends the blocks a `,` ends: those in the innermost bracket, as in `[do a, b]`.
    fn end_blocks_in_bracket(&mut self) {
        if let Some(&at) = self.brackets.last() {
            self.end_past(at + 1);
        }
    }

    /// One level in from the line before, and inside the innermost block.
    fn level_in(&self) -> usize {
        let from = self.base.max(self.block().column);
        from.saturating_add(self.settings.indent_size())
    }

    /// Where a line that starts with `head` goes in the innermost bracket, if one is open in the
    /// innermost block.
    fn in_bracket(&self, head: &[u8]) -> Option<usize> {
        let Some(&Open::Bracket {
            column,
            base,
            first,
            line,
        }) = self.open.last()
        else {
            return None;
        };
        let comma = head.first() == Some(&b',');
        let closes = comma || matches!(head.first(), Some(b')' | b']' | b'}'));
        Some(match (first, line) {
            // Under the line before, in a list whose lines each start or end with a `,`.
            (_, Some((line, commas))) if !closes || (comma && commas) => line,
            (Some(_), _) if closes => column,
            (Some(first), _) => first,
            (None, _) if closes => base,
            (None, _) => base.saturating_add(self.settings.indent_size()),
        })
    }

    /// Where a new line that starts with `head` goes.
    fn new_line(&self, head: &[u8]) -> usize {
        if let Some(column) = self.comment {
            return column;
        }
        if self.end == End::Opener && !matches!(head.first(), Some(b')' | b']' | b'}')) {
            return self.level_in();
        }
        if let Some(column) = self.in_bracket(head) {
            return column;
        }
        let block = self.block();
        if self.end == End::Whole
            && (head.is_empty() || matches!(next_token(head), Token::Comment | Token::OpenComment))
        {
            return block.column;
        }
        if let Some(&place) = self.preferred(head).first() {
            return place;
        }
        // What is pushed down goes on with its item.
        if self.base > block.column {
            self.base
        } else {
            self.level_in()
        }
    }

    /// The places a line that starts with `head` is the likeliest to take, if its first word says so.
    fn preferred(&self, head: &[u8]) -> Vec<usize> {
        let size = self.settings.indent_size();
        let is = |word: &[u8]| starts_with_word(head, word);
        if is(b"where") {
            let takes = self.blocks().filter(|block| block.takes_where);
            return takes
                .map(|block| block.column.saturating_add(size))
                .collect();
        }
        if is(b"then") || is(b"else") {
            let last = self.ifs.last();
            return last.map_or_else(Vec::new, |&column| {
                vec![column.saturating_add(size), column]
            });
        }
        let mark = head.first() == Some(&b'|')
            || (!head.is_empty() && matches!(next_token(head), Token::Equals));
        if mark || is(b"deriving") {
            let block = self.block();
            let mut places: Vec<usize> = block.mark.into_iter().collect();
            places.push(block.column.saturating_add(size));
            places.extend(block.equals);
            return places;
        }
        Vec::new()
    }

    /// The columns a line that starts with `head` could take, or none inside a string or a comment.
    pub(super) fn places(&self, head: &[u8]) -> Option<Places> {
        if self.inside != Inside::Code || self.lost {
            return None;
        }
        let size = self.settings.indent_size();
        let block = self.block();
        let mut levels = vec![self.level_in(), block.column.saturating_add(size)];
        levels.extend((self.base > block.column).then_some(self.base));
        levels.extend(self.in_bracket(head));
        levels.extend(block.value);
        levels.extend(self.blocks().map(|block| block.column));
        levels.push(0);
        levels.retain(|&column| column <= MAX_COLUMN);
        levels.sort_unstable_by(|a, b| b.cmp(a));
        levels.dedup();
        let mut stops = self.preferred(head);
        stops.extend(self.in_bracket(head));
        stops.extend(&levels);
        let mut seen = Vec::with_capacity(stops.len());
        stops.retain(|&column| {
            let new = column <= MAX_COLUMN && !seen.contains(&column);
            seen.push(column);
            new
        });
        Some(Places {
            stops,
            levels,
            clause: Vec::new(),
        })
    }
}
