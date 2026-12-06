//! Org's tables and horizontal rules as org-modern draws them, in box drawing a cell a
//! character (ADR 0240): which `|` and `+` of a table row are its bars, as org-modern's search
//! finds them, and what each is drawn as.
//!
//! Must not depend on: the WrapMap, windows or the renderer.
//!
//! - A table row is a line of blanks, `|`, anything, `|`, then blanks. A bar is a `|` with the
//!   line's start, a space or a `-` before it and its end, a space or a `-` after it, or a `+`
//!   between dashes. org-modern finds them one after another, each from where the last one's
//!   match ended, so a space or a dash one took is not another's: in `| |` the second `|` is
//!   no bar. A bar is drawn as `│`.
//! - A separator row starts with `|-` past its blanks. While a line that starts with a `|` past
//!   its blanks follows it, its bars are `├` at its first `|`, `┤` at its last and `┼`
//!   between; as a table's last line, Emacs draws no vertical line there, and they are `─`.
//!   Every other character from the line's start to its last `|`, its leading blanks too, but
//!   a `|` or `+` that is no bar, is `─`; a tab among them stays one (ADR 0240).
//! - A rule is blanks, then five dashes or more, then a newline: its dashes are `─`.
//! - A line longer than [`MOST_LINE`] bytes is drawn as typed (ADR 0240).

use super::{DisplaySnapshot, LineGlyphs};

/// The longest line read for its bars: org-modern's search runs from the line's start, so a
/// longer one is drawn as typed, so that a row of a crafted line costs no more.
pub(super) const MOST_LINE: usize = 16 * 1024;

/// A row's bar.
const BAR: &str = "│";
/// A separator row's line, and its bars on a table's last line.
const LINE: &str = "─";

impl DisplaySnapshot {
    /// The glyphs of the line that starts at `start` if it is a table row or a rule; `None`
    /// if it is neither. Reads the line, at most [`MOST_LINE`] bytes, and the next one's
    /// first blanks.
    pub(super) fn table_glyphs(&self, start: usize) -> LineGlyphs {
        let mut pieces = self.text_in(start..self.len());
        let mut line = String::new();
        let mut rest = None;
        for piece in pieces.by_ref() {
            if let Some(end) = piece.find('\n') {
                line.push_str(&piece[..end]);
                rest = Some(&piece[end + 1..]);
                break;
            }
            line.push_str(piece);
            let head = line.trim_start_matches([' ', '\t']);
            if line.len() > MOST_LINE || !(head.is_empty() || head.starts_with(['|', '-'])) {
                return LineGlyphs::None;
            }
        }
        if line.len() > MOST_LINE {
            return LineGlyphs::None;
        }
        let cells = match rest {
            Some(_) if is_rule(&line) => line
                .match_indices('-')
                .map(|(at, _)| (start + at, LINE))
                .collect(),
            _ => {
                // Whether a line that starts with a `|` past its blanks follows.
                let mut next = rest.into_iter().chain(pieces).flat_map(str::chars);
                let followed = || {
                    next.by_ref()
                        .take(MOST_LINE)
                        .find(|c| !matches!(c, ' ' | '\t'))
                        == Some('|')
                };
                row_cells(&line, start, followed)
            }
        };
        if cells.is_empty() {
            LineGlyphs::None
        } else {
            LineGlyphs::Cells(cells)
        }
    }
}

/// Whether `line` is a rule's: blanks, then five dashes or more.
fn is_rule(line: &str) -> bool {
    let dashes = line.trim_start_matches([' ', '\t']);
    dashes.len() >= 5 && dashes.bytes().all(|byte| byte == b'-')
}

/// The glyphs of table row `line`, which starts at offset `start`, by their offsets; none if
/// it is no row. `followed` says whether a row follows, asked of a separator only.
fn row_cells(
    line: &str,
    start: usize,
    followed: impl FnOnce() -> bool,
) -> Vec<(usize, &'static str)> {
    let bytes = line.as_bytes();
    let first = line.len() - line.trim_start_matches([' ', '\t']).len();
    let last = line.trim_end_matches([' ', '\t']).len().saturating_sub(1);
    if bytes.get(first) != Some(&b'|') || bytes.get(last) != Some(&b'|') || last <= first {
        return Vec::new();
    }
    let separator = bytes.get(first + 1) == Some(&b'-');
    let inner = separator && followed();
    let bars = bars(bytes);
    let mut cells: Vec<(usize, &'static str)> = bars
        .iter()
        .map(|&at| {
            let glyph = match (separator, inner) {
                (false, _) => BAR,
                (true, false) => LINE,
                (true, true) if at == first => "├",
                (true, true) if at == last => "┤",
                (true, true) => "┼",
            };
            (start + at, glyph)
        })
        .collect();
    if separator {
        let fill = line[..=last]
            .char_indices()
            .filter(|&(_, c)| !matches!(c, '|' | '+'))
            .map(|(at, _)| (start + at, LINE));
        cells.extend(fill);
        cells.sort_unstable_by_key(|&(at, _)| at);
    }
    cells
}

/// The offsets in `line` of its bars, as org-modern's search finds them: from the line's start,
/// each next match after the end of the last, a `+` between dashes or a `|` with the line's
/// start, a space or a dash before it and its end, a space or a dash after it, in that order
/// at each offset.
fn bars(line: &[u8]) -> Vec<usize> {
    let len = line.len();
    let mut found = Vec::new();
    let mut at = 0;
    // The end of the run of dashes `at` is in, once read.
    let mut dashes = 0;
    while at < len {
        if line[at] == b'-' {
            if dashes <= at {
                dashes = at + line[at..].iter().take_while(|&&byte| byte == b'-').count();
            }
            if line.get(dashes) == Some(&b'+') && line.get(dashes + 1) == Some(&b'-') {
                found.push(dashes);
                at = dashes + 2;
                continue;
            }
        }
        let bar = if at == 0 && line[0] == b'|' {
            Some(0)
        } else if matches!(line[at], b'-' | b' ') && line.get(at + 1) == Some(&b'|') {
            Some(at + 1)
        } else {
            None
        };
        if let Some(bar) = bar {
            match line.get(bar + 1) {
                None => {
                    found.push(bar);
                    break;
                }
                Some(b'-' | b' ') => {
                    found.push(bar);
                    at = bar + 2;
                    continue;
                }
                Some(_) => {}
            }
        }
        at += 1;
    }
    found
}
