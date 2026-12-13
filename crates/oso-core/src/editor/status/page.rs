//! A web page's modeline after `Page` (ADR 0206, B2c): oso's words, the page's site and path,
//! its title, how far it has loaded, and where the keys go (ADR 0313), fitted to the row.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! - What the site wrote can push off nothing of oso's: its words, written here from
//!   `PageMark`, `PageSecurity` and `PageKeys`, and `loading` stay whole, and the site's
//!   `origin` goes only last, keeping its end, where a host's most telling labels are, so
//!   `accounts.example.com.evil.test` never shows as `accounts.example.com…`.
//! - The title gives way first, then the path, then the buffer's name: beside a site, which
//!   names the host as well, all of it at once, before the site is cut; with none, down to its
//!   least.

use std::fmt::Write;
use std::ops::Range;

use super::note::{LEAST_NAME_CELLS, drop_names};
use super::{GAP, Status, keep_end_from, keep_start_from, push_cut, text_cells};
use crate::buffer::PageLine;

/// The most cells a path takes, so that a title has room in a wide window.
const PATH_CELLS: usize = 48;
/// The fewest cells a cut site, path or title is shown in: one would be the cut's mark alone.
const LEAST_SHOWN: usize = 2;
/// What precedes how far a page has loaded.
const LOADING: &str = "loading ";

impl Status {
    /// [`Self::page`] in five, each with whether the host draws it dim: oso's words, the site
    /// bright, the path and the title dim, as Chromium dims all but the host, so that no title
    /// passes for a site, then how far it has loaded and where the keys go.
    pub fn page_parts(&self) -> [(&str, bool); 5] {
        let [origin, path, title, tail] = self.page_starts;
        // Nothing, rather than a panic, if the text was changed since it was made.
        let part = |range: Range<usize>| self.page.get(range).unwrap_or_default();
        [
            (part(0..origin), false),
            (part(origin..path), false),
            (part(path..title), true),
            (part(title..tail), true),
            (part(tail..self.page.len()), false),
        ]
    }
}

/// Writes `line` into `status.page`, after `Page`, where the modeline's other parts but the
/// buffer's name take `others` of `columns`, the space before the name among them, and gives the
/// cells the name takes, `name` whole, or none, when the space goes too. The space's and the
/// project's names go before the site would be cut.
pub(super) fn fit(
    status: &mut Status,
    line: &PageLine,
    name: &str,
    others: usize,
    columns: usize,
) -> usize {
    // The name's cells as it is drawn, after its space, which a mark at its start joins, in
    // `status.name`, which `push_name` writes over.
    status.name.clear();
    status.name.push(' ');
    status.name.push_str(name);
    let name = text_cells(&status.name) - 1;
    let page = &mut status.page;
    page.clear();
    for word in [line.mark.word(), line.security.word()] {
        if !word.is_empty() {
            page.push_str(GAP);
            page.push_str(word);
        }
    }
    let words = text_cells(page);
    let fixed = words + tail_cells(line);
    // The space between the marker and the name goes with the name.
    let others = others.saturating_sub(1);
    let origin = text_cells(&line.origin);
    let site_cells = if origin == 0 { 0 } else { GAP.len() + origin };
    // The site names the host, as the name does: the name goes, all of it, before the site is
    // cut (the author, 2026-12-07). With no site, the name keeps its least.
    let least = name.min(LEAST_NAME_CELLS);
    let kept = if origin > 0 { 0 } else { 1 + least };
    let others = drop_names(status, others, kept + fixed + site_cells, columns);
    let mut left = columns.saturating_sub(others + kept + fixed);

    let page = &mut status.page;
    let room = left.saturating_sub(GAP.len());
    // A site cut to its mark alone says nothing.
    let site = origin > 0 && (room >= LEAST_SHOWN || origin <= room);
    if site {
        page.push_str(GAP);
    }
    let origin_at = page.len();
    if site {
        page.push_str(&line.origin);
        keep_end_from(page, origin_at, room);
        left -= (GAP.len() + text_cells(&page[origin_at..])).min(left);
    }

    // Beside a site, which names the host too, the name whole or not at all: cut, it would tell
    // less than the site. With no site, its least, and more as there is room.
    let name_cells = if origin == 0 {
        let more = (name - least).min(left);
        left -= more;
        least + more
    } else if site && left > name {
        left -= 1 + name;
        name
    } else {
        0
    };

    let path_at = page.len();
    // The path gives way before the name.
    let path = if site && name_cells > 0 {
        line.path.as_str()
    } else {
        ""
    };
    let path_cells = text_cells(path).min(PATH_CELLS).min(left);
    if path_cells >= LEAST_SHOWN || path_cells == text_cells(path) {
        push_cut(page, path, path_cells);
        left -= text_cells(&page[path_at..]).min(left);
    }

    let title_at = page.len();
    // The title gives way first, so beside a site it goes before the name.
    let title = origin == 0 || name_cells > 0;
    let title_text = line.title.trim();
    if title && !title_text.is_empty() && left >= GAP.len() + LEAST_SHOWN {
        // Cut with the gap, as the title's span is drawn: a mark at the title's start joins the
        // gap's space, and a variation selector after it is then boxed (`U+E0100`).
        page.push_str(GAP);
        page.push_str(title_text);
        keep_start_from(page, title_at, left);
    }
    let tail_at = page.len();
    push_tail(page, line);
    status.page_starts = [origin_at, path_at, title_at, tail_at];
    name_cells
}

/// The cells of what ends a page's line, which never gives way: `  loading 40%` while it loads,
/// then `  field` or the like where the keys go. ASCII, so its bytes are its cells.
fn tail_cells(line: &PageLine) -> usize {
    let loading = line.loading.map_or(0, |percent| {
        let digits = match percent {
            0..=9 => 1,
            10..=99 => 2,
            _ => 3,
        };
        GAP.len() + LOADING.len() + digits + "%".len()
    });
    let keys = match line.keys.word() {
        "" => 0,
        word => GAP.len() + word.len(),
    };
    loading + keys
}

/// Writes what ends a page's line, as [`tail_cells`] counts it.
fn push_tail(page: &mut String, line: &PageLine) {
    if let Some(percent) = line.loading {
        let _ = write!(page, "{GAP}{LOADING}{percent}%");
    }
    let keys = line.keys.word();
    if !keys.is_empty() {
        page.push_str(GAP);
        page.push_str(keys);
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::super::text_cells;
    use crate::buffer::{PageKeys, PageLine, PageMark, PageSecurity};
    use crate::editor::{Editor, Status};
    use crate::frame::FrameSize;

    /// The status of a page buffer named `name` showing `line`, `columns` wide.
    fn shown(name: &str, line: &PageLine, columns: usize) -> Status {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 10, columns });
        let page = editor.add_page_buffer(name);
        editor.show(page);
        editor.set_page_line(page, line.clone());
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status
    }

    fn github() -> PageLine {
        PageLine {
            security: PageSecurity::Https,
            origin: "github.com".into(),
            path: "/rust-lang/rust/pull/1".into(),
            title: "Fix it".into(),
            ..PageLine::default()
        }
    }

    const NAME: &str = "*web: github.com*";

    #[test]
    fn a_wide_window_shows_the_site_the_path_and_the_title_after_oso_s_words() {
        let status = shown(NAME, &github(), 120);
        assert_eq!(
            status.modeline(),
            "%% *web: github.com*  Page  https  github.com/rust-lang/rust/pull/1  Fix it"
        );
        assert_eq!(
            status.page_parts(),
            [
                ("  https  ", false),
                ("github.com", false),
                ("/rust-lang/rust/pull/1", true),
                ("  Fix it", true),
                ("", false),
            ]
        );
    }

    #[test]
    fn whose_page_it_is_and_how_far_it_loaded_stay_whole() {
        let line = PageLine {
            mark: PageMark::Lent,
            loading: Some(40),
            ..github()
        };
        let wide = shown(NAME, &line, 120);
        assert!(
            wide.modeline().ends_with(
                "Page  lent  https  github.com/rust-lang/rust/pull/1  Fix it  loading 40%"
            ),
            "{}",
            wide.modeline()
        );
        let narrow = shown(NAME, &line, 40);
        assert!(
            narrow.page.starts_with("  lent  https  "),
            "{}",
            narrow.page
        );
        assert!(narrow.page.ends_with("  loading 40%"), "{}", narrow.page);
        let read = PageLine {
            mark: PageMark::Read,
            ..github()
        };
        assert!(
            shown(NAME, &read, 120)
                .modeline()
                .contains("Page  read  https  github.com"),
            "{}",
            shown(NAME, &read, 120).modeline()
        );
    }

    #[test]
    fn where_the_keys_go_comes_last_and_stays_whole() {
        for (keys, word) in [
            (PageKeys::Field, "field"),
            (PageKeys::Page, "page"),
            (PageKeys::Oso, "oso"),
            (PageKeys::Quoted, "C-q"),
        ] {
            let line = PageLine {
                loading: Some(40),
                keys,
                ..github()
            };
            let wide = shown(NAME, &line, 120);
            let end = format!("Fix it  loading 40%  {word}");
            assert!(wide.modeline().ends_with(&end), "{}", wide.modeline());
            assert_eq!(wide.page_parts()[4].0, format!("  loading 40%  {word}"));
            let narrow = shown(NAME, &line, 40);
            let end = format!("  loading 40%  {word}");
            assert!(narrow.page.ends_with(&end), "{}", narrow.page);
            assert!(narrow.page.starts_with("  https  "), "{}", narrow.page);
        }
        let unsaid = shown(NAME, &github(), 120);
        assert!(
            unsaid.modeline().ends_with("Fix it"),
            "{}",
            unsaid.modeline()
        );
    }

    #[test]
    fn narrowed_the_title_goes_first_then_the_path_then_the_whole_name_then_the_site_s_start() {
        let at = |columns| shown(NAME, &github(), columns);
        let whole = text_cells(&at(200).modeline());
        assert_eq!(whole, 75);
        assert_eq!(at(whole).page_parts()[3].0, "  Fix it");
        // One cell less cuts the title, at its end.
        assert_eq!(at(whole - 1).page_parts()[3].0, "  Fix …");
        // Then the title goes, and the path is cut at its end.
        let no_title = at(whole - 9);
        assert_eq!(no_title.page_parts()[3].0, "");
        assert_eq!(no_title.page_parts()[2].0, "/rust-lang/rust/pull…");
        assert_eq!(no_title.name, "%% *web: github.com*  ");
        // Then the path goes, while the name is whole.
        assert_eq!(
            at(45).modeline(),
            "%% *web: github.com*  Page  https  github.com"
        );
        // Then the name, all of it, as the site names the host, and the title does not come back.
        let no_name = at(44);
        assert_eq!(no_name.name, "%%  ");
        assert_eq!(no_name.modeline(), "%%  Page  https  github.com");
        // Then the site keeps its end.
        let least = at(26);
        assert_eq!(least.page_parts()[1].0, "…thub.com");
        assert_eq!(text_cells(&least.modeline()), 26);
    }

    #[test]
    fn a_narrow_browser_area_shows_the_site_not_a_cut_name() {
        let local = PageLine {
            security: PageSecurity::NotSecure,
            origin: "127.0.0.1:8765".into(),
            path: "/docs/rust-lang/rust/pull/12345/files?diff=split#discussion".into(),
            title: "A page with a title that runs on for quite a few words".into(),
            ..PageLine::default()
        };
        let loading = PageLine {
            loading: Some(30),
            ..local.clone()
        };
        let name = "*web: 127.0.0.1*";
        assert_eq!(
            shown(name, &local, 58).modeline(),
            "%% *web: 127.0.0.1*  Page  not secure  127.0.0.1:8765/doc…"
        );
        assert_eq!(
            shown(name, &local, 40).modeline(),
            "%%  Page  not secure  127.0.0.1:8765"
        );
        assert_eq!(
            shown(name, &loading, 40).modeline(),
            "%%  Page  not secure  …8765  loading 30%"
        );
        // A page with no site keeps its name's least, as before.
        let withheld = PageLine {
            origin: String::new(),
            path: String::new(),
            security: PageSecurity::Unsaid,
            ..local
        };
        assert_eq!(
            shown("*web*", &withheld, 40).modeline(),
            "%% *web*  Page  A page with a title tha…"
        );
    }

    #[test]
    fn a_long_host_keeps_its_end_where_its_telling_labels_are() {
        let line = PageLine {
            origin: "accounts.example.com.sign-in.evil.test".into(),
            path: String::new(),
            ..github()
        };
        let status = shown("*web: accounts.example.com.sign-in.evil.test*", &line, 40);
        let site = status.page_parts()[1].0;
        assert!(
            site.starts_with('…') && site.ends_with("evil.test"),
            "{site}"
        );
    }

    #[test]
    fn a_wide_window_cuts_a_long_path_for_the_title() {
        let line = PageLine {
            path: format!("/{}", "a".repeat(100)),
            ..github()
        };
        let status = shown(NAME, &line, 200);
        assert_eq!(text_cells(status.page_parts()[2].0), 48);
        assert_eq!(status.page_parts()[3].0, "  Fix it");
    }

    #[test]
    fn a_page_with_no_line_yet_says_page_alone() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 80,
        });
        let page = editor.add_page_buffer(NAME);
        editor.show(page);
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        assert_eq!(status.modeline(), "%% *web: github.com*  Page");
        assert_eq!(status.page_parts().map(|(text, _)| text), [""; 5]);
    }

    /// What CI's property test found: a title that starts with a mark joins the gap's space, and
    /// the variation selector after it is then boxed (`U+E0100`, 7 cells), more than the title
    /// alone took. Measured alone, it was left whole in 8 cells and drew in 9, so the modeline
    /// took 110 of 109. The title is cut as its span is drawn, so the modeline fits.
    #[test]
    fn a_title_whose_mark_joins_the_gap_is_cut_as_it_is_drawn() {
        let line = PageLine {
            path: "/0aaa0/0aa0aa000aa0/".into(),
            title: "\u{1e023}\u{e0100}".into(),
            loading: None,
            origin: format!("{}.test", "e\u{301}x".repeat(17)),
            mark: PageMark::Agent,
            ..github()
        };
        let status = shown(NAME, &line, 109);
        let title = status.page_parts()[3].0;
        assert_eq!(title, "  \u{1e023}…");
        assert_eq!(text_cells(title), 3);
        let modeline = status.modeline();
        assert!(text_cells(&modeline) <= 109, "{modeline}");
    }

    /// A page's name is measured as it is drawn, after its space, which a mark at its start
    /// joins: beside the site, it is whole or gone at every width, and the modeline fits.
    #[test]
    fn a_name_whose_mark_joins_its_space_is_whole_or_gone_as_it_is_drawn() {
        let name = "\u{1e023}\u{e0100}web";
        for columns in 20..120 {
            let status = shown(name, &github(), columns);
            let modeline = status.modeline();
            assert!(text_cells(&modeline) <= columns, "{columns}: {modeline}");
            assert!(
                status.name == format!("%% {name}  ") || status.name == "%%  ",
                "{columns}: {:?}",
                status.name
            );
        }
    }

    proptest! {
        #[test]
        fn oso_s_words_stay_whole_and_the_site_keeps_its_end(
            columns in 20usize..160,
            title in "\\PC{0,40}",
            path in "/[a-z0-9/]{0,80}",
            loading in proptest::option::of(0u8..=100),
            origin in "[a-z0-9.-]{1,120}|[例え日本語ｗ]{1,12}\\.jp|(e\u{301}x){1,20}\\.test",
        ) {
            let line = PageLine { path, title, loading, origin, mark: PageMark::Agent, ..github() };
            let status = shown(NAME, &line, columns);
            let [words, site, shown_path, _, tail] = status.page_parts();
            prop_assert_eq!(words.0.trim_end(), "  agent  https");
            prop_assert_eq!(tail.0, line.loading.map_or(String::new(), |n| format!("  loading {n}%")));
            // The site is whole, or its end after the cut's mark, in no more cells than it had.
            let kept = site.0.strip_prefix('…').unwrap_or(site.0);
            prop_assert!(line.origin.ends_with(kept), "{:?}", site.0);
            prop_assert!(site.0 == line.origin || site.0.is_empty() || site.0.starts_with('…'));
            prop_assert!(shown_path.0.is_empty() || line.path.starts_with(shown_path.0.trim_end_matches('…')));
            // Below oso's words, `Page` and `loading`, nothing more gives way.
            let least = 2 + 2 + 4 + text_cells(words.0) + text_cells(tail.0);
            prop_assert!(text_cells(&status.modeline()) <= columns.max(least), "{}", status.modeline());
            prop_assert!(!status.page.ends_with(' '), "{:?}", status.page);
            // Beside a site, the name is whole or gone, and the path and the title go before it.
            let name = status.name.as_str();
            prop_assert!(name == "%% *web: github.com*  " || name == "%%  ", "{:?}", name);
            if name == "%%  " {
                prop_assert_eq!(shown_path.0, "");
                prop_assert_eq!(status.page_parts()[3].0, "");
            }
        }
    }
}
