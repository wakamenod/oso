//! A snippet's text read into tokens (ADR 0379), in one pass whatever it holds.
//!
//! Must not depend on: `server`, threads or processes, or how the tokens go together.
//!
//! - A placeholder's and a variable's braces are matched by a stack, so nesting costs no recursion.
//! - A choice or a transform with no end is read once to the end of the text. After one, the next
//!   of its kind is taken as written with no look, so that many of them cost no more than one.

use crate::limits::{SNIPPET_CHOICE_BYTES_MAX, SNIPPET_CHOICES_MAX, SNIPPET_NUMBER_DIGITS_MAX};

/// A piece of a snippet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Token<'a> {
    /// Text, as it goes in.
    Text(&'a str),
    /// A stop with no text of its own: `$1`, `${1}`, or `${1/…/}`, whose transform is left out.
    Bare(u16),
    /// `${1:`, up to its [`Token::Close`]. A choice is one with its first choice inside.
    Open(u16),
    Close,
}

/// What each choice offers, by the token that opens it, ascending.
pub(super) type Choices = Vec<(usize, Vec<String>)>;

/// The variables the protocol names, none of which oso gives a value.
const VARIABLES: [&str; 9] = [
    "TM_SELECTED_TEXT",
    "TM_CURRENT_LINE",
    "TM_CURRENT_WORD",
    "TM_LINE_INDEX",
    "TM_LINE_NUMBER",
    "TM_FILENAME",
    "TM_FILENAME_BASE",
    "TM_DIRECTORY",
    "TM_FILEPATH",
];

/// What a `}` closes: a placeholder, or a variable's text, by the token it opened and how it is
/// written.
struct Brace<'a> {
    token: usize,
    written: &'a str,
}

struct Scan<'a> {
    source: &'a str,
    /// Where the reading is, at a character's edge.
    at: usize,
    /// Where the text not yet in a token starts.
    from: usize,
    tokens: Vec<Token<'a>>,
    braces: Vec<Brace<'a>>,
    choices: Choices,
    /// A choice, or a transform, had no end.
    no_choice: bool,
    no_transform: bool,
}

/// Reads `source` into tokens, with what its choices offer. Every [`Token::Open`] has its [`Token::Close`].
pub(super) fn scan(source: &str) -> (Vec<Token<'_>>, Choices) {
    let mut scan = Scan {
        source,
        at: 0,
        from: 0,
        tokens: Vec::new(),
        braces: Vec::new(),
        choices: Vec::new(),
        no_choice: false,
        no_transform: false,
    };
    while let Some(byte) = scan.byte(scan.at) {
        match byte {
            b'\\' if matches!(scan.byte(scan.at + 1), Some(b'$' | b'}' | b'\\')) => {
                scan.flush();
                // What is escaped starts the next text.
                scan.from = scan.at + 1;
                scan.at += 2;
            }
            b'$' => scan.dollar(),
            b'}' if !scan.braces.is_empty() => {
                scan.flush();
                scan.at += 1;
                scan.from = scan.at;
                if let Some(brace) = scan.braces.pop() {
                    // A variable's text has no token of its own to close.
                    if matches!(scan.tokens.get(brace.token), Some(Token::Open(_))) {
                        scan.tokens.push(Token::Close);
                    }
                }
            }
            // An ASCII byte is never part of another character.
            _ => scan.at += 1,
        }
    }
    scan.flush();
    // What had no `}` is text, as written.
    for brace in &scan.braces {
        if let Some(token) = scan.tokens.get_mut(brace.token) {
            *token = Token::Text(brace.written);
        }
    }
    (scan.tokens, scan.choices)
}

impl<'a> Scan<'a> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.source.as_bytes().get(at).copied()
    }

    /// Puts the text read since the last token in one.
    fn flush(&mut self) {
        if let Some(text) = self.source.get(self.from..self.at)
            && !text.is_empty()
        {
            self.tokens.push(Token::Text(text));
        }
        self.from = self.at;
    }

    /// Puts `token` in for what is written from here to `end`, and goes on there.
    fn take(&mut self, token: Token<'a>, end: usize) {
        self.flush();
        self.tokens.push(token);
        self.at = end;
        self.from = end;
    }

    /// Leaves out what is written from here to `end`, and goes on there.
    fn skip(&mut self, end: usize) {
        self.flush();
        self.at = end;
        self.from = end;
    }

    /// Opens what the `}` to come closes, written from here to `end`: a placeholder of `number`, or
    /// a variable's text.
    fn open(&mut self, number: Option<u16>, end: usize) {
        self.flush();
        self.braces.push(Brace {
            token: self.tokens.len(),
            written: self.source.get(self.at..end).unwrap_or_default(),
        });
        // A variable's holds its place, to be the text it is written as if nothing closes it.
        self.tokens
            .push(number.map_or(Token::Text(""), Token::Open));
        self.at = end;
        self.from = end;
    }

    /// Reads what a `$` starts. The `$` alone is text where nothing of the grammar follows.
    fn dollar(&mut self) {
        let braced = self.byte(self.at + 1) == Some(b'{');
        let start = self.at + 1 + usize::from(braced);
        let end = self.name_end(start);
        let name = self.source.get(start..end).unwrap_or_default();
        let digits = name.bytes().all(|byte| byte.is_ascii_digit());
        let number = (digits && name.len() <= SNIPPET_NUMBER_DIGITS_MAX)
            .then(|| name.parse().ok())
            .flatten();
        let known = number.is_some() || VARIABLES.contains(&name);
        let whole = braced && self.byte(end) == Some(b'}');
        if whole && !known {
            // As written, with its own `}`, which closes nothing around it.
            self.at = end + 1;
        } else if name.is_empty() || digits && number.is_none() {
            self.at += 1;
        } else if braced {
            self.braced(number, end);
        } else if !known {
            self.at = end;
        } else if let Some(number) = number {
            self.take(Token::Bare(number), end);
        } else {
            self.skip(end);
        }
    }

    /// The end of the number or the name at `start`.
    fn name_end(&self, start: usize) -> usize {
        let rest = self.source.as_bytes().get(start..).unwrap_or_default();
        let number = rest.first().is_some_and(u8::is_ascii_digit);
        let len = (rest.iter())
            .take_while(|byte| match number {
                true => byte.is_ascii_digit(),
                false => byte.is_ascii_alphanumeric() || **byte == b'_',
            })
            .count();
        start + len
    }

    /// Reads on after `${1` or `${NAME`, which ends at `end`.
    fn braced(&mut self, number: Option<u16>, end: usize) {
        match self.byte(end) {
            Some(b'}') => match number {
                Some(number) => self.take(Token::Bare(number), end + 1),
                None => self.skip(end + 1),
            },
            Some(b':') => self.open(number, end + 1),
            Some(b'|') if number.is_some() => self.choice(number, end + 1),
            Some(b'/') => match self.transform_end(end + 1) {
                Some(end) => match number {
                    Some(number) => self.take(Token::Bare(number), end),
                    None => self.skip(end),
                },
                None => self.at += 1,
            },
            _ => self.at += 1,
        }
    }

    /// Reads a choice, whose first one starts at `start`, as a placeholder with that one's text.
    fn choice(&mut self, number: Option<u16>, start: usize) {
        let Some((first, end)) = self.choice_end(start) else {
            self.at += 1;
            return;
        };
        let Some(number) = number else { return };
        self.take(Token::Open(number), start);
        let offered = offered(self.source.get(start..end - 2).unwrap_or(""));
        if offered.len() > 1 {
            self.choices.push((self.tokens.len() - 1, offered));
        }
        if first - start <= SNIPPET_CHOICE_BYTES_MAX {
            while self.at < first {
                let escaped = self.byte(self.at) == Some(b'\\')
                    && matches!(
                        self.byte(self.at + 1),
                        Some(b'$' | b'}' | b'\\' | b',' | b'|')
                    );
                if escaped {
                    self.flush();
                    self.from = self.at + 1;
                    self.at += 1;
                }
                self.at += 1;
            }
            self.flush();
        }
        self.take(Token::Close, end);
    }

    /// Where the first choice from `start` ends, and where the whole ends, past its `|}`.
    fn choice_end(&mut self, start: usize) -> Option<(usize, usize)> {
        if self.no_choice {
            return None;
        }
        let mut first = None;
        let mut at = start;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'\\' => at += 1,
                b',' => first = first.or(Some(at)),
                b'|' if self.byte(at + 1) == Some(b'}') => {
                    return Some((first.unwrap_or(at), at + 2));
                }
                _ => {}
            }
            at += 1;
        }
        self.no_choice = true;
        None
    }

    /// Where a transform ends, past its `}`, its regular expression starting at `start`: that, a
    /// `/`, the format, whose own `${…}` may hold a `/`, a `/`, and the options.
    fn transform_end(&mut self, start: usize) -> Option<usize> {
        if self.no_transform {
            return None;
        }
        let mut at = start;
        let mut slashes = 0;
        let mut inner = false;
        while let Some(byte) = self.byte(at) {
            match byte {
                b'\\' => at += 1,
                b'$' if slashes == 1 && self.byte(at + 1) == Some(b'{') => inner = true,
                b'}' if inner => inner = false,
                b'}' if slashes == 2 => return Some(at + 1),
                b'/' if !inner => slashes += 1,
                _ => {}
            }
            at += 1;
        }
        self.no_transform = true;
        None
    }
}

/// The texts between the commas of `written`, a choice's, each once: at most [`SNIPPET_CHOICES_MAX`], and
/// none that is empty or longer than [`SNIPPET_CHOICE_BYTES_MAX`] as it is written.
fn offered(written: &str) -> Vec<String> {
    let mut offered: Vec<String> = Vec::new();
    let (mut one, mut bytes) = (String::new(), 0);
    let mut rest = written.chars().chain([',']).peekable();
    while let Some(c) = rest.next() {
        if offered.len() == SNIPPET_CHOICES_MAX {
            break;
        }
        if c == ',' {
            let one = std::mem::take(&mut one);
            if !one.is_empty() && bytes <= SNIPPET_CHOICE_BYTES_MAX && !offered.contains(&one) {
                offered.push(one);
            }
            bytes = 0;
            continue;
        }
        let escaped = (c == '\\')
            .then(|| rest.next_if(|next| matches!(next, '$' | '}' | '\\' | ',' | '|')))
            .flatten();
        bytes += c.len_utf8() + escaped.map_or(0, char::len_utf8);
        if bytes <= SNIPPET_CHOICE_BYTES_MAX {
            one.push(escaped.unwrap_or(c));
        }
    }
    offered
}
