//! Turns a piece's captures into runs of highlights (ADR 0111): an inner capture paints over
//! an outer one, and of two with the same span the first pattern wins. Line breaks stay plain.
//! What is inside Markdown's strong text, emphasis or a heading takes their looks too, but its
//! marks. Emphasis, Org's too, that holds a letter no font slants keeps a colour (ADR 0351).
//!
//! Must not depend on: `document` or `queries`, nor tree-sitter's types; it sees spans and
//! classes only.
//!
//! - One sweep over the captures sorted by where they start, with a stack of those still open:
//!   O(k log k) for k captures and O(1) a run, however deeply they nest.
//! - The piece's line breaks are read from the rope once, and passed in order.

use std::cmp::Reverse;
use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, OrgClass, OrgLooks, is_upright};

/// A run: its length, and its highlight.
type Run = (usize, Option<Highlight>);

/// One captured span with its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Capture {
    pub(crate) range: Range<usize>,
    /// Which query found it: of two with the same span, a later layer (an injected grammar's)
    /// wins.
    pub(crate) layer: u8,
    /// Its pattern in that query: of two with the same span, the first wins.
    pub(crate) pattern: usize,
    /// None leaves it plain inside what is around it: the code in a string's template.
    pub(crate) class: Option<Highlight>,
}

/// The runs of `piece`, as lengths with what each is, from `captures`, which may reach past it.
pub(crate) fn paint(text: &Rope, piece: Range<usize>, mut captures: Vec<Capture>) -> Vec<Run> {
    captures
        .retain(|capture| capture.range.start.max(piece.start) < capture.range.end.min(piece.end));
    // By their own spans: cut to the piece first, an outer and an inner one could be the same.
    captures.sort_unstable_by_key(|capture| {
        (
            capture.range.start,
            Reverse(capture.range.end),
            capture.layer,
            Reverse(capture.pattern),
        )
    });
    for capture in &mut captures {
        capture.range.start = capture.range.start.max(piece.start);
        capture.range.end = capture.range.end.min(piece.end);
    }
    // The piece's line breaks, read once: the sweep only goes forward.
    let mut breaks = Vec::new();
    // Where its letters no font slants are, read only if it has emphasis.
    let emphasis = (captures.iter()).any(|capture| capture.class.and_then(coloured).is_some());
    let mut upright = Vec::new();
    let mut chunk_start = piece.start;
    for chunk in text.chunks_in_range(piece.clone()) {
        breaks.extend(
            chunk
                .match_indices('\n')
                .map(|(index, _)| chunk_start + index),
        );
        if emphasis {
            upright.extend(
                chunk
                    .char_indices()
                    .filter(|(_, c)| is_upright(*c))
                    .map(|(index, _)| chunk_start + index),
            );
        }
        chunk_start += chunk.len();
    }
    let mut sweep = Sweep {
        breaks,
        next_break: 0,
        at: piece.start,
        open: Vec::new(),
        runs: Vec::new(),
    };
    for capture in captures {
        sweep.advance(capture.range.start);
        let mut class = capture.class;
        if let Some(coloured) = class.and_then(coloured) {
            let next = upright.partition_point(|at| *at < capture.range.start);
            if upright.get(next).is_some_and(|at| *at < capture.range.end) {
                class = Some(coloured);
            }
        }
        sweep.push(capture.range.end, class);
    }
    sweep.advance(piece.end);
    sweep.runs
}

/// What emphasis of `class` is if it holds a letter no font slants; `None` for any other class.
fn coloured(class: Highlight) -> Option<Highlight> {
    match class {
        Highlight::PlainEmphasis => Some(Highlight::Emphasis),
        Highlight::OrgNested {
            class: OrgClass::PlainEmphasis,
            around,
        } => Some(Highlight::OrgNested {
            class: OrgClass::Emphasis,
            around,
        }),
        _ => None,
    }
}

/// The looks what is inside `class` takes from it: none but inside Markdown's strong text,
/// emphasis and headings. Org gives its markup its looks itself, so none is added to them.
fn inside(class: Highlight) -> OrgLooks {
    let look = |strong, emphasis| OrgLooks {
        strong,
        emphasis,
        ..OrgLooks::default()
    };
    match class {
        Highlight::Heading | Highlight::Strong => look(true, false),
        Highlight::PlainEmphasis | Highlight::Emphasis => look(false, true),
        _ => OrgLooks::default(),
    }
}

/// `class` with the looks of what is `around` it. A mark has none, and stays faint and regular.
fn nested(class: Highlight, around: OrgLooks) -> Highlight {
    if around == OrgLooks::default() {
        return class;
    }
    let class = match class {
        Highlight::Strong => OrgClass::Strong,
        Highlight::Emphasis => OrgClass::Emphasis,
        Highlight::PlainEmphasis => OrgClass::PlainEmphasis,
        Highlight::String => OrgClass::InlineCode,
        Highlight::Link => OrgClass::Link,
        other => return other,
    };
    Highlight::OrgNested { class, around }
}

/// A capture open where the sweep is.
struct Open {
    end: usize,
    class: Option<Highlight>,
    /// The looks what is inside it takes.
    looks: OrgLooks,
    /// Whether it is, or is inside, emphasis no font slants, whose colour what is inside keeps.
    upright: bool,
}

/// The runs of `piece` as [`paint`] gives them, but with the host's captures alone, layer 0's, in
/// `kept`, which is in order: a Makefile's `$(CC)` keeps its colours inside Bash's (ADR 0349).
pub(crate) fn paint_around(
    text: &Rope,
    piece: Range<usize>,
    captures: Vec<Capture>,
    kept: &[Range<usize>],
) -> Vec<Run> {
    if kept.is_empty() {
        return paint(text, piece, captures);
    }
    let host = captures.iter().filter(|c| c.layer == 0).cloned().collect();
    let host = paint(text, piece.clone(), host);
    let all = paint(text, piece.clone(), captures);
    let mut runs = Vec::new();
    let (mut at, mut kept) = (piece.start, kept.iter().peekable());
    let (mut all, mut host) = (all.into_iter(), host.into_iter());
    let (mut over, mut under) = (all.next(), host.next());
    while let (Some((over_left, over_class)), Some((under_left, under_class))) =
        (&mut over, &mut under)
    {
        while kept.next_if(|range| range.end <= at).is_some() {}
        let (own, until) = match kept.peek() {
            Some(range) if range.start <= at => (true, range.end - at),
            Some(range) => (false, range.start - at),
            None => (false, usize::MAX),
        };
        let len = until.min(*over_left).min(*under_left);
        push(&mut runs, len, if own { *under_class } else { *over_class });
        at += len;
        *over_left -= len;
        *under_left -= len;
        if *over_left == 0 {
            over = all.next();
        }
        if *under_left == 0 {
            under = host.next();
        }
    }
    runs
}

struct Sweep {
    /// The piece's line breaks, ascending, and the first not yet passed.
    breaks: Vec<usize>,
    next_break: usize,
    at: usize,
    /// The captures open at `at`, the innermost last.
    open: Vec<Open>,
    runs: Vec<Run>,
}

impl Sweep {
    /// Opens a capture of `class`, or a plain one, to `end`, at `at`.
    fn push(&mut self, end: usize, class: Option<Highlight>) {
        self.close();
        let (around, upright) = (self.open.last()).map_or((OrgLooks::default(), false), |open| {
            (open.looks, open.upright)
        });
        let Some(class) = class else {
            self.open.push(Open {
                end,
                class: None,
                looks: around,
                upright,
            });
            return;
        };
        let own = inside(class);
        let held = upright
            || matches!(
                class,
                Highlight::Emphasis
                    | Highlight::OrgNested {
                        class: OrgClass::Emphasis,
                        ..
                    }
            );
        let looks = OrgLooks {
            strong: around.strong || own.strong,
            emphasis: around.emphasis || own.emphasis,
            ..around
        };
        let class = match class {
            Highlight::Strong if upright => Highlight::OrgNested {
                class: OrgClass::Emphasis,
                around: looks,
            },
            // Org's, which has its looks already.
            Highlight::OrgNested {
                class: OrgClass::Strong,
                around,
            } if upright => Highlight::OrgNested {
                class: OrgClass::Emphasis,
                around: OrgLooks {
                    strong: true,
                    ..around
                },
            },
            class => nested(class, around),
        };
        self.open.push(Open {
            end,
            class: Some(class),
            looks,
            upright: held,
        });
    }

    /// Closes the captures that end at `at` or before it.
    fn close(&mut self) {
        while self.open.last().is_some_and(|open| open.end <= self.at) {
            self.open.pop();
        }
    }

    /// Paints from `at` to `to` with the innermost open capture, closing those that end.
    fn advance(&mut self, to: usize) {
        while self.at < to {
            self.close();
            let (end, class) = match self.open.last() {
                Some(open) => (open.end.min(to), open.class),
                None => (to, None),
            };
            match class {
                Some(class) => self.highlighted(self.at..end, class),
                None => push(&mut self.runs, end - self.at, None),
            }
            self.at = end;
        }
    }

    /// Paints `range` with `class`, leaving its line breaks plain.
    fn highlighted(&mut self, range: Range<usize>, class: Highlight) {
        let mut painted = range.start;
        while let Some(&line_break) = self.breaks.get(self.next_break) {
            if line_break >= range.end {
                break;
            }
            self.next_break += 1;
            if line_break < painted {
                continue;
            }
            push(&mut self.runs, line_break - painted, Some(class));
            push(&mut self.runs, 1, None);
            painted = line_break + 1;
        }
        push(&mut self.runs, range.end - painted, Some(class));
    }
}

/// Adds a run, joining the last one if it has the same highlight.
fn push(runs: &mut Vec<Run>, len: usize, class: Option<Highlight>) {
    if len == 0 {
        return;
    }
    match runs.last_mut() {
        Some((last, highlight)) if *highlight == class => *last += len,
        _ => runs.push((len, class)),
    }
}

#[cfg(test)]
mod tests;
