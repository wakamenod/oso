//! A language server's Markdown description (ADR 0138, Hover), drawn as a reply of a native
//! session's conversation is, by the same code: its marks hidden, its fences' code in their
//! languages' colours. Here only what a float wants otherwise is done: no indent, as there is
//! no row's mark before it, a rule in a table's dim colour, and no mark on a word shaped like a
//! path, as nothing opens here (ADR 0138, as amended).
//!
//! Must not depend on: the editor, the syntax threads or the theme; the host shows the text,
//! has the Markdown parsed and puts the runs in the buffer.

use std::ops::Range;
use std::path::Path;

use oso_core::syntax::{Highlight, Highlights};

use super::markdown::{plain_marked, project_marked};
use super::marks::Marker;
use super::render::render;
use super::rows::{Kind, Row};

/// The cells it is drawn for, its tables and its indent among them: the float's most.
const CELLS: usize = 80;
/// The indent of every line of a reply's that holds anything.
const INDENT: &str = "  ";

/// A run: a length in bytes and what those bytes are.
pub type Run = (usize, Option<Highlight>);

/// A description, as the reply it is drawn as.
pub struct Description {
    row: Row,
}

impl Description {
    /// The description `markdown` holds.
    pub fn new(markdown: &str) -> Self {
        Self {
            row: Row {
                kind: Kind::Reply {
                    text: markdown.to_owned(),
                    streaming: false,
                    cut: false,
                },
                depth: 0,
                folded: false,
                gap: false,
                hidden: false,
                worked: None,
                unread: None,
            },
        }
    }

    /// Its text as drawn, and the runs over it before its Markdown is parsed.
    pub fn drawn(&self) -> (String, Vec<Run>) {
        self.outdented(&plain_marked(&self.row, CELLS, Marker::addresses()).unwrap_or_default())
    }

    /// The lines of its text as drawn that are a fence's code, which the band is behind (ADR 0351).
    /// Its last line has no break to say so ([`Rendered::runs`](super::render::Rendered::runs)), and
    /// a description is often one block of code.
    pub fn code(&self) -> Vec<Range<usize>> {
        let runs = plain_marked(&self.row, CELLS, Marker::addresses()).unwrap_or_default();
        let reply = render(&self.row, Path::new(""), CELLS).text;
        let mut highlights = Highlights::new(reply.len());
        highlights.replace(0..reply.len(), runs);
        let (mut code, mut at): (Vec<Range<usize>>, usize) = (Vec::new(), 0);
        for line in kept(reply.trim_end_matches('\n')) {
            let (start, end) = (at, at + line.len());
            at = end;
            // The break is the last byte the line keeps, but the last line's, which is after it.
            let last = !reply[line.clone()].ends_with('\n');
            if highlights.at(line.end - usize::from(!last)) != Some(Highlight::SessionCode) {
                continue;
            }
            match code.last_mut() {
                Some(block) if block.end == start => block.end = end,
                _ => code.push(start..end),
            }
        }
        code
    }

    /// The runs over its text as drawn with `highlights`, its Markdown's; `None` when they are
    /// not this text's, or too many ([`project`]).
    pub fn highlighted(&self, highlights: &Highlights) -> Option<Vec<Run>> {
        let runs = project_marked(&self.row, highlights, CELLS, Marker::addresses())?;
        Some(self.outdented(&runs).1)
    }

    /// The reply's text without its indent and the break at its end, and `runs`, which are over
    /// the reply as drawn, over that text.
    fn outdented(&self, runs: &[Run]) -> (String, Vec<Run>) {
        // Nothing of it is a path of a tool's, which alone reads the directory.
        let reply = render(&self.row, Path::new(""), CELLS).text;
        let lines = kept(reply.trim_end_matches('\n'));
        let text = lines.iter().map(|line| &reply[line.clone()]).collect();
        let (mut out, mut lines, mut at) = (Vec::with_capacity(runs.len()), lines.iter(), 0);
        let mut line = lines.next();
        for &(len, highlight) in runs {
            let end = at + len;
            while let Some(kept) = line.filter(|kept| kept.start < end) {
                let part = kept.start.max(at)..kept.end.min(end);
                if !part.is_empty() {
                    out.push((part.len(), dim_rule(&reply[part], highlight)));
                }
                if kept.end > end {
                    break;
                }
                line = lines.next();
            }
            at = end;
        }
        (text, out)
    }
}

/// What stays of each line of `reply`, its break with it: all past its indent.
fn kept(reply: &str) -> Vec<Range<usize>> {
    let mut at = 0;
    (reply.split_inclusive('\n'))
        .map(|line| {
            let indent = line.strip_prefix(INDENT).map_or(0, |_| INDENT.len());
            let kept = at + indent..at + line.len();
            at += line.len();
            kept
        })
        .collect()
}

/// What `text`, drawn as `highlight`, is here: a rule is dim, as a table's are, where a
/// conversation draws it as its bullets.
fn dim_rule(text: &str, highlight: Option<Highlight>) -> Option<Highlight> {
    let rule = highlight == Some(Highlight::SessionBullet) && text.chars().all(|c| c == '─');
    if rule {
        Some(Highlight::SessionTable)
    } else {
        highlight
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKDOWN: &str = "```rust\nfn push()\n```\n\n---\n\nAppends to *it*.\n\n# Panics\n\n- never\n  - nor `here`\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";

    /// Each part of `text` a run covers, with what it is.
    fn parts<'a>(text: &'a str, runs: &[Run]) -> Vec<(&'a str, Option<Highlight>)> {
        let mut at = 0;
        let parts = (runs.iter())
            .map(|&(len, highlight)| {
                let part = &text[at..at + len];
                at += len;
                (part, highlight)
            })
            .collect();
        assert_eq!(at, text.len(), "the runs cover the text");
        parts
    }

    #[test]
    fn it_is_drawn_as_a_reply_with_no_indent_and_no_marks() {
        let description = Description::new(MARKDOWN);
        let (text, runs) = description.drawn();
        assert!(text.starts_with("fn push()\n"), "{text}");
        assert!(!text.contains("```") && !text.contains('#'), "{text}");
        assert!(text.contains("\nAppends to it.\n"), "{text}");
        assert!(!text.ends_with('\n'));
        // What a nested item is indented by stays.
        assert!(text.contains("\n• never\n  "), "{text}");
        let parts = parts(&text, &runs);
        let of = |wanted: &str| {
            (parts.iter())
                .find(|(part, _)| *part == wanted)
                .unwrap_or_else(|| panic!("{wanted} in {parts:?}"))
                .1
        };
        assert_eq!(of("Panics"), Some(Highlight::SessionHeading));
        assert_eq!(of("it"), Some(Highlight::PlainEmphasis));
        assert_eq!(of("here"), Some(Highlight::SessionCode));
    }

    #[test]
    fn a_word_shaped_like_a_path_is_text_and_a_link_is_a_link() {
        let markdown = "In java.base, src/a/b.rs:3 and `util.rs`; \
            see [the docs](https://a.b/c) or https://d.e/f.\n";
        let description = Description::new(markdown);
        let highlighted = description.highlighted(&Highlights::new(markdown.len()));
        let (text, runs) = description.drawn();
        for runs in [runs, highlighted.unwrap()] {
            let marked: Vec<_> = (parts(&text, &runs).into_iter())
                .filter(|(_, highlight)| highlight.is_some())
                .collect();
            assert_eq!(
                marked,
                [
                    ("util.rs", Some(Highlight::SessionCode)),
                    ("the docs", Some(Highlight::SessionLink)),
                    ("https://a.b/c", Some(Highlight::Link)),
                    ("https://d.e/f", Some(Highlight::Link)),
                ],
                "{text}"
            );
        }
    }

    /// The text of the lines that have the band.
    fn code(markdown: &str) -> Vec<String> {
        let description = Description::new(markdown);
        let (text, _) = description.drawn();
        (description.code().into_iter())
            .map(|lines| text[lines].to_owned())
            .collect()
    }

    #[test]
    fn it_says_which_of_its_lines_are_a_fences_code() {
        assert_eq!(code(MARKDOWN), ["fn push()\n"]);
        // A description that is one block: its last line has no break.
        assert_eq!(
            code("```rust\nfn a()\n\nfn b()\n```\n"),
            ["fn a()\n\nfn b()"]
        );
        // Two blocks stay apart, and one that is never closed goes to the end.
        assert_eq!(code("```\na\n```\nb\n```\nc\n"), ["a\n", "c"]);
        assert!(code("Text, `code` and\n\n    more\n").is_empty());
        assert!(code("").is_empty());
    }

    #[test]
    fn a_rule_is_dim_and_a_bullet_is_a_conversations() {
        let (text, runs) = Description::new(MARKDOWN).drawn();
        let parts = parts(&text, &runs);
        let rule = (parts.iter()).find(|(part, _)| part.starts_with("───") && !part.contains('┬'));
        assert_eq!(rule.unwrap().1, Some(Highlight::SessionTable));
        let bullet = parts.iter().find(|(part, _)| part.contains('•'));
        assert_eq!(bullet.unwrap().1, Some(Highlight::SessionBullet));
    }

    #[test]
    fn its_code_takes_the_parses_colours_where_they_are_drawn() {
        let description = Description::new(MARKDOWN);
        let mut highlights = Highlights::new(MARKDOWN.len());
        let at = MARKDOWN.find("fn").unwrap();
        highlights.replace(at..at + 2, [(2, Some(Highlight::Keyword))]);
        let runs = description.highlighted(&highlights).unwrap();
        let (text, _) = description.drawn();
        assert_eq!(
            parts(&text, &runs)[0],
            ("fn", Some(Highlight::Keyword)),
            "with no indent before it"
        );
        // Another text's are refused.
        assert!(description.highlighted(&Highlights::new(3)).is_none());
    }
}
