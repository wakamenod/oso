//! Reading one line of C# (ADR 0390): the brackets it opens and closes, its strings and comments, and what each token
//! leaves for the line after it.
//!
//! Must not depend on: `buffer`; it reads bytes. Every loop moves forward.

use super::super::pass::{Columns, MAX_DEPTH, is_word_byte, starts_with_word};
use super::{CSharp, Inside, Join, Kind, Last, Next, Open, Place, Text};

/// A line as it is read.
struct Line<'a> {
    bytes: &'a [u8],
    columns: Columns<'a>,
    place: Place,
}

/// How many of `byte` `rest` starts with.
fn run(rest: &[u8], byte: u8) -> usize {
    rest.iter().take_while(|&&one| one == byte).count()
}

/// The string that `rest` starts, and how long what opens it is.
fn opens_text(rest: &[u8], from: Place) -> Option<(Text, usize)> {
    let signs = rest.iter().take_while(|byte| b"$@".contains(byte)).count();
    let quotes = run(&rest[signs..], b'"');
    if quotes == 0 {
        return None;
    }
    let dollars = run(rest, b'$').max(usize::from(rest[..signs].contains(&b'$')));
    let verbatim = rest[..signs].contains(&b'@');
    let raw = quotes >= 3 && !verbatim;
    let text = Text {
        quotes: if raw { quotes } else { 1 },
        holes: if raw { dollars } else { dollars.min(1) },
        plain: !raw && !verbatim,
        from,
    };
    Some((text, signs + text.quotes))
}

impl CSharp {
    /// Reads a line, `text` without its line break, past its `lead` bytes of blanks.
    pub(super) fn lex(&mut self, text: &str, lead: usize, place: Place) {
        let bytes = text.as_bytes();
        let mut line = Line {
            bytes,
            columns: Columns::new(text, lead, place.at, self.settings.tab_width()),
            place,
        };
        let mut at = lead;
        while at < bytes.len() {
            at = match self.inside {
                Inside::Comment { .. } => self.comment(bytes, at),
                Inside::Text(text) => self.text(bytes, at, text),
                Inside::Code => self.code(&mut line, at),
            };
        }
        if matches!(self.inside, Inside::Text(Text { plain: true, .. })) {
            self.inside = Inside::Code;
        }
    }

    /// Reads a block comment on from `at`, as far as its end or the line's.
    fn comment(&mut self, line: &[u8], at: usize) -> usize {
        match line[at..].windows(2).position(|pair| pair == b"*/") {
            Some(end) => {
                self.inside = Inside::Code;
                at + end + 2
            }
            None => line.len(),
        }
    }

    /// Reads a string on from `at`, as far as its end, a hole in it or the line's end.
    fn text(&mut self, line: &[u8], mut at: usize, text: Text) -> usize {
        while let Some(&byte) = line.get(at) {
            match byte {
                b'\\' if text.plain => at += 2,
                b'"' => {
                    let quotes = run(&line[at..], b'"');
                    at += quotes;
                    // In a verbatim string, two are a quote.
                    let ends = if text.quotes >= 3 {
                        quotes >= text.quotes
                    } else if text.plain {
                        at -= quotes - 1;
                        true
                    } else {
                        quotes % 2 == 1
                    };
                    if ends {
                        self.inside = Inside::Code;
                        self.opens = text.from;
                        return at;
                    }
                }
                b'{' if text.holes > 0 => {
                    let braces = run(&line[at..], b'{');
                    at += braces;
                    let hole = if text.quotes >= 3 {
                        braces >= text.holes
                    } else {
                        braces % 2 == 1
                    };
                    if hole {
                        self.inside = Inside::Code;
                        self.push(Open::new(Kind::Hole(text), text.from, Last::Operand));
                        return at;
                    }
                }
                _ => at += 1,
            }
        }
        line.len()
    }

    /// Reads code from `at`, one token.
    fn code(&mut self, line: &mut Line<'_>, at: usize) -> usize {
        let bytes = line.bytes;
        let rest = &bytes[at..];
        let byte = rest[0];
        if matches!(byte, b' ' | b'\t' | b'\r') {
            return at + 1;
        }
        if rest.starts_with(b"//") {
            return bytes.len();
        }
        if rest.starts_with(b"/*") {
            let column = line.columns.at(at);
            self.inside = Inside::Comment { column };
            return at + 2;
        }
        if self.deeper == 0 {
            self.begin(rest, line.place);
        }
        if let Some((text, len)) = opens_text(rest, self.opens) {
            self.set_last(Last::Operand);
            self.inside = Inside::Text(text);
            return at + len;
        }
        match byte {
            b'\'' => {
                self.set_last(Last::Operand);
                let escaped = rest.get(1) == Some(&b'\\');
                let from = if escaped { 3 } else { 1 }.min(rest.len());
                let end = rest[from..].iter().position(|&byte| byte == b'\'');
                return end.map_or(bytes.len(), |end| at + from + end + 1);
            }
            b'(' | b'[' | b'{' => {
                self.open_bracket(byte);
                return at + 1;
            }
            b')' | b']' | b'}' => {
                self.close_bracket(byte);
                return at + 1;
            }
            _ => {}
        }
        if is_word_byte(byte) || byte == b'@' {
            let len = 1
                + (rest[1..].iter())
                    .take_while(|&&byte| is_word_byte(byte))
                    .count();
            if self.deeper == 0 {
                self.word(&rest[..len]);
            }
            return at + len;
        }
        if self.deeper > 0 {
            return at + 1;
        }
        for (two, last) in [
            (&b"=>"[..], Last::Arrow),
            (b"::", Last::GoesOn),
            (b"==", Last::GoesOn),
        ] {
            if rest.starts_with(two) {
                if last == Last::Arrow
                    && let Some(top) = self.open.last_mut()
                {
                    (top.value, top.next) = (true, Next::Nothing);
                }
                self.set_last(last);
                return at + 2;
            }
        }
        self.punctuation(byte);
        at + 1
    }

    /// Before a token, the first of `rest`: the first of its line starts or goes on with a statement there, and one after
    /// a statement's end or a header starts one on the same line.
    fn begin(&mut self, rest: &[u8], place: Place) {
        let depth = self.open.len();
        let opens = self.opens;
        let head = !std::mem::replace(&mut self.started, true);
        let Some(top) = self.open.last() else {
            return;
        };
        let label = top.is_label(rest);
        let closer = matches!(rest[0], b'}' | b')' | b']');
        let join = match top.last {
            _ if head => self.join(top, rest),
            _ if closer => return,
            Last::BlockEnd if matches!(rest[0], b';' | b',' | b'=') => return,
            Last::Header if rest[0] == b'{' => return,
            Last::Start | Last::BlockEnd => match self.owner() {
                Some(place) if starts_with_word(rest, b"else") => Join::Else(place),
                _ => Join::Start,
            },
            Last::Header => Join::Body,
            _ => return,
        };
        match join {
            // The statement before ended, and no `else` came: none can any more.
            Join::Start => {
                while self.ifs.last().is_some_and(|&(at, _)| at >= depth) {
                    self.ifs.pop();
                }
            }
            Join::Else(_) => {
                self.ifs.pop();
            }
            _ => {}
        }
        let Some(top) = self.open.last_mut() else {
            return;
        };
        match join {
            Join::Start | Join::Else(_) | Join::Body => {
                let latest = top.latest;
                top.start(if head { place } else { opens }, label);
                // In a `(`, the next element keeps to the lines of those before.
                if !top.is_exact() {
                    top.latest = if head { Some(place) } else { latest };
                }
            }
            Join::In | Join::Brace => top.latest = Some(place),
            Join::Close | Join::With => {}
        }
    }

    fn set_last(&mut self, last: Last) {
        if self.deeper == 0
            && let Some(top) = self.open.last_mut()
        {
            top.last = last;
        }
    }

    fn push(&mut self, open: Open) {
        if self.deeper > 0 || self.open.len() > MAX_DEPTH {
            self.deeper = self.deeper.saturating_add(1);
        } else {
            self.open.push(open);
        }
    }

    fn open_bracket(&mut self, byte: u8) {
        let opens = self.opens;
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let (next, last, statement) = (top.next, top.last, top.statement);
        let open = match byte {
            b'(' => {
                let header = matches!(next, Next::Control | Next::Switch);
                if next == Next::Control {
                    top.next = Next::Nothing;
                }
                Open::new(
                    Kind::Group,
                    opens,
                    if header { Last::Header } else { Last::Operand },
                )
            }
            b'[' => {
                let attribute = matches!(last, Last::Start | Last::Attribute | Last::BlockEnd);
                // An `enum`'s names may have them too.
                let after = if attribute && top.is_exact() {
                    Last::Attribute
                } else {
                    Last::Operand
                };
                Open::new(Kind::Group, opens, after)
            }
            _ => {
                top.next = Next::Nothing;
                let own = top.has_statements() && !top.value && !top.label;
                if own {
                    let kind = if next == Next::Elements {
                        Kind::List
                    } else {
                        Kind::Block
                    };
                    let mut open = Open::new(kind, top.statement, Last::BlockEnd);
                    open.switch = next == Next::Switch;
                    open
                } else {
                    let block = last == Last::Arrow || next == Next::Delegate;
                    let kind = if block { Kind::Block } else { Kind::List };
                    Open::new(kind, opens, Last::Operand)
                }
            }
        };
        self.push(match open.kind {
            Kind::Group => Open { statement, ..open },
            _ => open,
        });
    }

    /// Closes the innermost bracket, or one counted past the depth kept. One with no bracket open, as an anchor's `}`, ends
    /// a block before the text read.
    fn close_bracket(&mut self, byte: u8) {
        if self.deeper > 0 {
            self.deeper -= 1;
            return;
        }
        let mut last = Last::BlockEnd;
        if self.open.len() > 1
            && let Some(open) = self.open.pop()
        {
            if open.from.at < self.opens.at {
                self.opens = open.from;
            }
            last = open.after;
            if let (Kind::Hole(text), b'}') = (open.kind, byte) {
                self.inside = Inside::Text(text);
            }
        }
        let depth = self.open.len();
        while self.ifs.last().is_some_and(|&(at, _)| at > depth) {
            self.ifs.pop();
        }
        self.set_last(last);
    }

    fn word(&mut self, word: &[u8]) {
        let depth = self.open.len();
        let Some(top) = self.open.last_mut() else {
            return;
        };
        let first = matches!(top.last, Last::Start | Last::Attribute) && top.has_statements();
        // `await` may stand before some of these.
        let statement = first || (top.has_statements() && !top.value && top.last == Last::GoesOn);
        top.last = match word {
            b"if" | b"for" | b"foreach" | b"while" | b"using" | b"lock" | b"fixed" if statement => {
                if word == b"if" && self.ifs.len() < MAX_DEPTH {
                    self.ifs.push((depth, top.statement));
                }
                top.using = word == b"using";
                top.next = Next::Control;
                Last::Operand
            }
            b"await" if first => Last::GoesOn,
            b"else" | b"do" if first => Last::Header,
            b"switch" => {
                if first {
                    top.next = Next::Switch;
                }
                Last::Operand
            }
            b"enum" if !top.value => {
                top.next = Next::Elements;
                Last::Operand
            }
            b"delegate" => {
                top.next = Next::Delegate;
                Last::Operand
            }
            b"return" | b"throw" | b"new" | b"yield" => {
                // `new` after a name is a modifier of a member, which has a body of its own.
                let modifier = word == b"new" && matches!(top.last, Last::First | Last::Operand);
                top.value |= !modifier && (word != b"new" || !first);
                if modifier {
                    Last::Operand
                } else {
                    Last::GoesOn
                }
            }
            b"case" if top.label => Last::GoesOn,
            _ if first && !top.label => Last::First,
            _ => Last::Operand,
        };
    }

    fn punctuation(&mut self, byte: u8) {
        let Some(top) = self.open.last_mut() else {
            return;
        };
        top.last = match byte {
            b';' => Last::Start,
            b',' if !top.has_statements() => Last::Start,
            b':' if top.label || top.last == Last::First => {
                top.labelled = std::mem::take(&mut top.label);
                Last::Start
            }
            b'=' => {
                (top.value, top.next) = (true, Next::Nothing);
                Last::GoesOn
            }
            _ => Last::GoesOn,
        };
    }
}
