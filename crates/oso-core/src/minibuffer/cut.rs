//! Cutting a prompt's text to its cells: a label into rows, and a message or a name to a
//! width with `…`, and a passphrase to the `*` that fit (ADR 0072, ADR 0075).
//!
//! Must not depend on: `editor`, `command` or `keymap`; it measures text in cells.

use std::borrow::Cow;
use std::ops::Range;

use super::CUT;
use crate::display_map::text_clusters;
use crate::rope::Rope;

/// The cells of `text` as one row.
pub fn cells_of(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

/// The start and the end of `text` that show when it is cut in its middle to `cells` cells,
/// one of them [`CUT`]'s, which goes between them, or `None` if it fits: half the rest each, or
/// more for the end so that an extension, from the last `.` past the first character that is
/// not a blank, stays whole where it fits, as a buffer's name is cut (ADR 0300). A cluster
/// stays whole. A name that says a web page's site loses that whole, as [`site_in_name`] says.
pub fn cut_middle(text: &str, cells: usize) -> Option<(&str, &str)> {
    let first = text.len() - text.trim_start_matches(' ').len();
    let extension = (text.rfind('.'))
        .filter(|&dot| dot > first)
        .map_or(0, |dot| cells_of(&text[dot..]));
    cut_keeping(text, cells, extension)
}

/// [`cut_middle`] for a path's directories, whose last `.` starts no extension: half the cells
/// for each end, so that both the first and the last of them show (ADR 0330).
pub(crate) fn cut_halves(text: &str, cells: usize) -> Option<(&str, &str)> {
    cut_keeping(text, cells, 0)
}

/// The start and the end of `text` that show when it is cut in its middle to `cells` cells, the
/// end at least `least` cells of them where it fits, or `None` if `text` fits.
fn cut_keeping(text: &str, cells: usize, least: usize) -> Option<(&str, &str)> {
    let all = cells_of(text);
    if all <= cells {
        return None;
    }
    let room = cells.saturating_sub(1);
    if let Some(site) = site_in_name(text) {
        return Some(around_a_site(text, &site, room));
    }
    let tail = least.max(room / 2).min(room);
    let head = room - tail;
    let mut head_end = 0;
    let mut tail_start = text.len();
    for cluster in text_clusters(text, 0) {
        if cluster.column + cluster.cells <= head {
            head_end = cluster.offset + cluster.text.len();
        }
        if cluster.column >= all - tail {
            tail_start = tail_start.min(cluster.offset);
        }
    }
    Some((&text[..head_end], &text[tail_start..]))
}

/// `path` cut at its left to `cells` cells, with [`CUT`] in place of what went, so that its file's
/// name stays: at a `/` where the name fits, else in the name, a cluster whole. All of it when it
/// fits.
pub(crate) fn cut_path(path: &str, cells: usize) -> Cow<'_, str> {
    let all = cells_of(path);
    if all <= cells {
        return Cow::Borrowed(path);
    }
    // What must go, and a cell more for what stands for it.
    let over = all - cells.saturating_sub(1);
    let start = text_clusters(path, 0)
        .find(|cluster| cluster.column >= over)
        .map_or(path.len(), |cluster| cluster.offset);
    let start = path[start..].find('/').map_or(start, |slash| start + slash);
    Cow::Owned(format!("{CUT}{}", &path[start..]))
}

/// `text` cut into rows of at most `width` cells, after the last space that fits, or at a
/// whole cluster where a word is longer than a row, which then starts where it is rather
/// than on a row of its own, and at most `rows` of them. Returns the
/// rows and whether some was left over, in which case the last row leaves a cell for `…`.
pub(super) fn rows_of(text: &str, width: usize, rows: usize) -> (Vec<Range<usize>>, bool) {
    let width = width.max(1);
    let mut out = Vec::new();
    let (mut start, mut used) = (0, 0);
    // Where the row could end after a space, and the cells it would hold then.
    let mut space = None;
    for cluster in text_clusters(text, 0) {
        // What a break after a space carries over can still leave no room for a wide cluster,
        // so this breaks again, before it, until the cluster fits or starts a row.
        while used + cluster.cells > width && used > 0 {
            let (end, kept) = space
                .filter(|&(end, _)| end > start)
                // A word too long for any row is broken here, not moved to the next.
                .filter(|&(_, kept)| used - kept + word_cells(&text[cluster.offset..]) <= width)
                .unwrap_or((cluster.offset, used));
            out.push(start..end);
            if out.len() == rows {
                return (cut_last(text, out, width), true);
            }
            (start, used, space) = (end, used - kept, None);
        }
        used += cluster.cells;
        if cluster.text == " " {
            space = Some((cluster.offset + 1, used));
        }
    }
    out.push(start..text.len());
    (out, false)
}

/// The cells of the word `text` starts with, up to its first space.
fn word_cells(text: &str) -> usize {
    text_clusters(text, 0)
        .take_while(|cluster| cluster.text != " ")
        .map(|cluster| cluster.cells)
        .sum()
}

/// Shortens the last of `rows` so that a `…` fits after it in `width` cells.
fn cut_last(text: &str, mut rows: Vec<Range<usize>>, width: usize) -> Vec<Range<usize>> {
    if let Some(last) = rows.last_mut() {
        let mut used = 0;
        let mut end = last.start;
        for cluster in text_clusters(&text[last.clone()], 0) {
            used += cluster.cells;
            if used >= width {
                break;
            }
            end = last.start + cluster.offset + cluster.text.len();
        }
        last.end = end;
    }
    rows
}

/// `message` cut at a whole cluster to fit, with the brackets around it, in `columns` cells,
/// and `…` if it was cut: what a prompt's message row shows.
pub fn fit_message(message: &str, columns: usize) -> (&str, &'static str) {
    cut_to(message, columns.saturating_sub(3))
}

/// `text` cut at a whole cluster to fit in `cells` cells with a `…` after it, and the `…`,
/// or `text` whole and nothing if it fits. A name an untrusted file gives is cut this way
/// before a question says it, so that it cannot push the question's own words out of view.
pub fn cut_to(text: &str, cells: usize) -> (&str, &'static str) {
    if cells_of(text) <= cells {
        return (text, "");
    }
    let mut used = 0;
    let mut end = 0;
    for cluster in text_clusters(text, 0) {
        used += cluster.cells;
        if used >= cells {
            break;
        }
        end = cluster.offset + cluster.text.len();
    }
    if let Some(site) = site_in_name(text)
        && (site.start..site.end).contains(&end)
    {
        end = site.start;
    }
    (&text[..end], CUT)
}

/// Where `text`, a buffer's name after any blanks, says the site of a web page: `example.com` in
/// `*web: example.com*<2>` and in `*Page: example.com*`, as the browser names a page's buffer and
/// its text's. A part of a site can read as another site, so a name cut to its cells shows it
/// whole or not at all (ADR 0313, "A site is never cut, as amended"). A name after a title of
/// more than one word, as an extension's page has, says no site.
fn site_in_name(text: &str) -> Option<Range<usize>> {
    let name = text.trim_start_matches(' ');
    let rest = (name.strip_prefix("*web: ")).or_else(|| name.strip_prefix("*Page: "))?;
    let start = text.len() - rest.len();
    let site = &rest[..rest.rfind('*')?];
    let plain =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']');
    (!site.is_empty() && site.chars().all(plain)).then(|| start..start + site.len())
}

/// What shows of `text` in `room` cells beside the cut's own: what is around `site`, or only
/// what of its start fits.
fn around_a_site<'a>(text: &'a str, site: &Range<usize>, room: usize) -> (&'a str, &'a str) {
    let (before, after) = (&text[..site.start], &text[site.end..]);
    if cells_of(before) + cells_of(after) <= room {
        return (before, after);
    }
    let mut end = 0;
    for cluster in text_clusters(before, 0) {
        if cluster.column + cluster.cells <= room {
            end = cluster.offset + cluster.text.len();
        }
    }
    (&before[..end], "")
}

/// How many `*` a passphrase of `text` shows in `columns` cells with its cursor at `cursor`,
/// and the cursor's column among them: one per character, with the cursor in view, at the
/// last column at most. O(log n), from the rope's summaries.
pub fn mask(text: &Rope, cursor: usize, columns: usize) -> (usize, usize) {
    let shown = columns.max(1);
    let typed = text.char_count();
    let before = text.slice(0..cursor).char_count();
    let start = before.saturating_sub(shown - 1);
    (typed.saturating_sub(start).min(shown), before - start)
}

#[cfg(test)]
mod tests {
    use super::{cells_of, cut_middle, cut_to};

    const SITE: &str = "bank.example.evil.example";

    /// A page's buffer and its text's, each beside another of its name, and after the blank a
    /// modeline has before a name.
    const NAMES: [&str; 5] = [
        "*web: bank.example.evil.example*",
        "*web: bank.example.evil.example*<12>",
        "*Page: bank.example.evil.example*",
        "*Page: bank.example.evil.example*<2>",
        " *web: bank.example.evil.example*",
    ];

    #[test]
    fn a_page_s_name_says_its_site_whole_or_not_at_all_at_every_width() {
        for name in NAMES {
            for cells in 0..cells_of(name) + 3 {
                let middle = cut_middle(name, cells)
                    .map_or_else(|| name.to_owned(), |(head, tail)| format!("{head}…{tail}"));
                let (start, mark) = cut_to(name, cells);
                let start = format!("{start}{mark}");
                for shown in [middle, start] {
                    assert!(cells_of(&shown) <= cells.max(1), "{cells}: {shown}");
                    assert!(
                        shown.contains(SITE) || !shown.contains("ba") && !shown.contains("le"),
                        "{cells}: {shown}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_page_s_cut_name_keeps_what_it_is_and_its_number() {
        let name = NAMES[1];
        let (head, tail) = cut_middle(name, 20).unwrap();
        assert_eq!((head, tail), ("*web: ", "*<12>"));
        let (head, tail) = cut_middle(name, 9).unwrap();
        assert_eq!((head, tail), ("*web: ", ""), "the number has no room");
        assert_eq!(cut_middle(name, 4).unwrap(), ("*we", ""));
        assert_eq!(cut_to(name, 20).0, "*web: ");
        // With room for the site, only what is after it goes.
        let room = "*web: ".len() + SITE.len() + 1;
        assert_eq!(cut_to(name, room).0, &name[..room - 1]);
    }

    /// Other names are cut as they were: a file's, and one after a title.
    #[test]
    fn a_name_that_says_no_site_is_cut_as_any_other() {
        assert_eq!(cut_middle("a-long-name.rs", 9), Some(("a-lo", "e.rs")));
        assert_eq!(
            cut_middle("*web: an extension's page*", 11),
            Some(("*web:", "page*"))
        );
        assert_eq!(cut_to("*web: an extension's page*", 12).0, "*web: an ex");
        assert_eq!(cut_middle("*web*", 4), Some(("*w", "*")));
    }
}
