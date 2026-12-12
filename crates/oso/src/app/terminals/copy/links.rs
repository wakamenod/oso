//! A terminal's OSC 8 links in its copy (ADR 0120, "OSC 52 writes and links, as amended"):
//! underlined as the terminal draws them, point on one shows its target, `C-c RET` from the
//! terminal puts point on the newest the view showed, and `C-c RET` in the copy opens the one at
//! point.
//!
//! Must not depend on: how a link opens; `terminals::links` opens and copies it.

use std::ops::Range;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_term::{Look, Underline};

use super::super::super::App;

/// A copy's links: byte ranges of its text in order, with their targets.
type Links = [(Range<usize>, Arc<str>)];

impl App {
    /// The selected window's copy and its terminal, if it shows one, and the link at its point.
    fn copy_link_at_point(&self) -> Option<(BufferId, Option<usize>)> {
        let window = self.editor.current().0;
        let copy = window.buffer();
        let (terminal, copying) = (self.terminals.copies.by_terminal.iter())
            .find(|(_, copying)| copying.buffer == Some(copy))?;
        let point = window.selections.primary().cursor;
        Some((*terminal, link_at(&copying.links, point)))
    }

    /// After each event: point in the selected window's copy that came onto a link shows its
    /// target, once until it leaves it.
    pub(super) fn show_copy_link(&mut self) {
        let Some((terminal, at)) = self.copy_link_at_point() else {
            return;
        };
        let Some(copying) = self.terminals.copies.by_terminal.get_mut(&terminal) else {
            return;
        };
        if copying.link_shown == at {
            return;
        }
        copying.link_shown = at;
        if let Some(at) = at {
            let target = Arc::clone(&copying.links[at].1);
            self.show_terminal_link(terminal, &target);
        }
    }

    /// The target of the link at point in the selected window's copy, and its terminal, or why
    /// there is none: `Ok(None)` when no copy shows.
    pub(in crate::app) fn copy_link(&self) -> Result<Option<(BufferId, Arc<str>)>, &'static str> {
        let Some((terminal, at)) = self.copy_link_at_point() else {
            return Ok(None);
        };
        let at = at.ok_or("No link at point")?;
        let copying = &self.terminals.copies.by_terminal[&terminal];
        Ok(Some((terminal, Arc::clone(&copying.links[at].1))))
    }
}

/// The index of the link of `links` that holds byte `at`.
fn link_at(links: &Links, at: usize) -> Option<usize> {
    let after = links.partition_point(|(range, _)| range.start <= at);
    let index = after.checked_sub(1)?;
    links[index].0.contains(&at).then_some(index)
}

/// Where the last link of `links` that starts within `shown` starts.
pub(super) fn newest_in(links: &Links, shown: Range<usize>) -> Option<usize> {
    (links.iter().rev())
        .map(|(range, _)| range.start)
        .find(|start| shown.contains(start))
}

/// `looks`, runs of the copy's text in order, with each link's bytes underlined where no
/// look underlines them already: runs split where a link starts or ends.
pub(super) fn underlined(
    looks: &[(Range<usize>, Look)],
    links: &Links,
) -> Vec<(Range<usize>, Look)> {
    if links.is_empty() {
        return looks.to_vec();
    }
    let mut edges: Vec<usize> = (looks.iter().map(|(range, _)| range))
        .chain(links.iter().map(|(range, _)| range))
        .flat_map(|range| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let (mut look_at, mut link_at) = (0, 0);
    let mut out: Vec<(Range<usize>, Look)> = Vec::with_capacity(looks.len() + links.len());
    for pair in edges.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        while looks
            .get(look_at)
            .is_some_and(|(range, _)| range.end <= start)
        {
            look_at += 1;
        }
        while links
            .get(link_at)
            .is_some_and(|(range, _)| range.end <= start)
        {
            link_at += 1;
        }
        let covers = |range: &Range<usize>| range.start <= start && end <= range.end;
        let mut look = (looks.get(look_at))
            .filter(|(range, _)| covers(range))
            .map_or_else(Look::default, |(_, look)| *look);
        if links.get(link_at).is_some_and(|(range, _)| covers(range))
            && look.underline == Underline::None
        {
            look.underline = Underline::Single;
        }
        if look == Look::default() {
            continue;
        }
        match out.last_mut() {
            Some((last, was)) if last.end == start && *was == look => last.end = end,
            _ => out.push((start..end, look)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oso_term::{Color, Look, Underline};

    use super::{link_at, newest_in, underlined};

    fn links() -> Vec<(std::ops::Range<usize>, Arc<str>)> {
        vec![
            (2..5, Arc::from("https://a/")),
            (8..10, Arc::from("https://b/")),
        ]
    }

    #[test]
    fn the_link_at_a_byte_and_the_newest_shown() {
        let links = links();
        assert_eq!(link_at(&links, 1), None);
        assert_eq!(link_at(&links, 2), Some(0));
        assert_eq!(link_at(&links, 4), Some(0));
        assert_eq!(link_at(&links, 5), None);
        assert_eq!(link_at(&links, 9), Some(1));
        assert_eq!(newest_in(&links, 0..20), Some(8));
        assert_eq!(newest_in(&links, 0..8), Some(2));
        assert_eq!(newest_in(&links, 5..8), None);
    }

    #[test]
    fn links_are_underlined_over_the_looks_split_where_they_meet() {
        let red = Look {
            fg: Color::Indexed(1),
            ..Look::default()
        };
        let line = |look: Look| Look {
            underline: Underline::Single,
            ..look
        };
        let double = Look {
            underline: Underline::Double,
            ..Look::default()
        };
        let runs = underlined(&[(0..4, red), (9..12, double)], &links());
        assert_eq!(
            runs,
            [
                (0..2, red),
                (2..4, line(red)),
                (4..5, line(Look::default())),
                (8..9, line(Look::default())),
                (9..12, double),
            ],
            "a program's own underline stays"
        );
        assert_eq!(underlined(&[(0..4, red)], &[]), [(0..4, red)]);
    }
}
