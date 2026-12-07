//! Tests of a PDF search's finder (ADR 0231, step 6b): the first match from the window's
//! corner, the pages' texts asked for one at a time, steps within a page and on through the
//! pages, failing past the last and going round after, turning round, a longer string kept
//! where it was, what the prompt says, and the time a page's matching takes at the limits.
//!
//! Must not depend on: the viewer or the editor's prompts; the texts are made here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, PageFind};
use oso_view::limits::MAX_PAGE_TEXT;
use oso_view::message::{CharBox, PageText};

use super::Finder;
use super::found::matches;
use super::texts::Texts;

/// A page whose text is `lines`, each character 1/100 of the page wide, the line `n` at a
/// height of `n / 10`, with a line break drawn nowhere between lines.
pub(super) fn page(lines: &[&str]) -> Arc<PageText> {
    let mut page = PageText::default();
    for (row, line) in lines.iter().enumerate() {
        if row > 0 {
            page.text.push('\n');
            page.boxes.push(CharBox::default());
        }
        let top = row as f64 / 10.0;
        for (column, c) in line.chars().enumerate() {
            let left = column as f64 / 100.0;
            page.text.push(c);
            page.boxes
                .push(CharBox::from_fractions(left, top, left + 0.01, top + 0.05));
        }
    }
    Arc::new(page)
}

fn regex(string: &str) -> Option<regex::Regex> {
    PageFind {
        strings: vec![string.into()],
        ignore_case: true,
    }
    .regex()
}

pub(super) fn buffer() -> BufferId {
    Editor::with_buffer(Buffer::from_text("a.pdf", ""))
        .window()
        .buffer()
}

/// A finder of a five-page PDF whose pages 1 and 3, from 0, have "word" twice and once.
fn five_pages() -> (Finder, Texts) {
    let buffer = buffer();
    let mut texts = Texts::default();
    let pages = [
        page(&["nothing here"]),
        page(&["a word", "and a word"]),
        page(&["none"]),
        page(&["last word"]),
        page(&["the end"]),
    ];
    for (at, text) in pages.into_iter().enumerate() {
        texts.put((buffer, 1, at as u32), text);
    }
    (Finder::new(buffer, 1, false), texts)
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

#[test]
fn typing_finds_the_first_match_on_then_steps_go_on_through_the_pages_and_round() {
    let (mut finder, mut texts) = five_pages();
    finder.retype("word".into(), regex("word"), (0, (0.0, 0.0)));
    finder.go_on(&mut texts, 5, far());
    assert_eq!(finder.current, Some((1, 0)));
    assert!(finder.reveal);
    assert_eq!(finder.says(), "");
    let steps = |finder: &mut Finder, texts: &mut Texts, backward| {
        finder.step(texts, backward, 5);
        finder.go_on(texts, 5, far());
        finder.current
    };
    assert_eq!(steps(&mut finder, &mut texts, false), Some((1, 1)));
    assert_eq!(steps(&mut finder, &mut texts, false), Some((3, 0)));
    // Past the last: failing, where it was; then round from the first page.
    assert_eq!(steps(&mut finder, &mut texts, false), Some((3, 0)));
    assert!(finder.failing);
    assert_eq!(finder.says(), "Failing");
    assert_eq!(steps(&mut finder, &mut texts, false), Some((1, 0)));
    assert_eq!(finder.says(), "Wrapped");
    // The first step back only turns round; the next goes back, past the first to failing.
    assert_eq!(steps(&mut finder, &mut texts, true), Some((1, 0)));
    assert_eq!(steps(&mut finder, &mut texts, true), Some((1, 0)));
    assert!(finder.failing);
    assert_eq!(steps(&mut finder, &mut texts, true), Some((3, 0)));
}

#[test]
fn a_page_s_text_not_read_is_wanted_and_the_walk_waits_for_it() {
    let buffer = buffer();
    let mut texts = Texts::default();
    texts.put((buffer, 1, 0), page(&["nothing"]));
    let mut finder = Finder::new(buffer, 1, false);
    finder.retype("word".into(), regex("word"), (0, (0.0, 0.0)));
    finder.go_on(&mut texts, 3, far());
    assert_eq!((finder.current, finder.wanted), (None, Some(1)));
    // A step asked meanwhile waits for the walk.
    finder.steps.push(false);
    texts.put((buffer, 1, 1), page(&["word word"]));
    finder.go_on(&mut texts, 3, far());
    assert_eq!((finder.current, finder.wanted), (Some((1, 1)), None));
    assert!(finder.steps.is_empty());
}

#[test]
fn a_search_starts_from_the_window_s_corner_and_a_longer_string_stays_where_it_was() {
    let (mut finder, mut texts) = five_pages();
    // From below the first line of page 1: its second line's match.
    finder.retype("w".into(), regex("w"), (1, (0.0, 0.07)));
    finder.go_on(&mut texts, 5, far());
    assert_eq!(finder.current, Some((1, 1)));
    // "wo" then "word" keep it; a string found nowhere fails, and found again, comes back
    // from the window's corner.
    for typed in ["wo", "word"] {
        finder.retype(typed.into(), regex(typed), (1, (0.0, 0.0)));
        finder.go_on(&mut texts, 5, far());
        assert_eq!(finder.current, Some((1, 1)), "{typed}");
    }
    finder.retype("wordy".into(), regex("wordy"), (1, (0.0, 0.0)));
    finder.go_on(&mut texts, 5, far());
    assert_eq!(finder.current, None);
    assert_eq!(finder.says(), "Failing");
    // Backward, from the bottom right of page 3: its match.
    let mut back = Finder::new(finder.buffer, 1, true);
    back.retype("word".into(), regex("word"), (3, (1.0, 1.0)));
    back.go_on(&mut texts, 5, far());
    assert_eq!(back.current, Some((3, 0)));
    // Nothing typed finds nothing and says nothing.
    back.retype(String::new(), None, (3, (1.0, 1.0)));
    back.go_on(&mut texts, 5, far());
    assert_eq!((back.current, back.says()), (None, ""));
    back.retype("x".into(), None, (3, (1.0, 1.0)));
    assert_eq!(back.says(), "The string is too long to search");
}

#[test]
fn a_walk_past_eight_pages_says_it_is_searching() {
    let buffer = buffer();
    let mut texts = Texts::default();
    for at in 0..20 {
        texts.put((buffer, 1, at), page(&["none"]));
    }
    let mut finder = Finder::new(buffer, 1, false);
    finder.retype("word".into(), regex("word"), (0, (0.0, 0.0)));
    // A deadline gone stops it after each page.
    for _ in 0..9 {
        finder.go_on(&mut texts, 30, Instant::now());
    }
    assert_eq!(finder.says(), "Searching…");
    assert_eq!(finder.wanted, None);
    finder.go_on(&mut texts, 30, far());
    assert_eq!(finder.wanted, Some(20));
}

/// The longest a page's matching may take, at the limits: a page of [`MAX_PAGE_TEXT`] bytes,
/// and a migemo string's pattern of 2048 words. Past it,
/// matching moves to a thread of its own.
#[test]
fn matching_a_page_at_the_limits_is_quick() {
    let words: Vec<Box<str>> = (0..2048)
        .map(|at| format!("w{at:04}x").into_boxed_str())
        .collect();
    let find = PageFind {
        strings: words,
        ignore_case: true,
    };
    let Some(regex) = find.regex() else {
        panic!("the pattern is within the limits");
    };
    let line = "lorem ipsum w1234x dolor sit amet, ";
    let mut lines = Vec::new();
    let mut length = 0;
    while length + line.len() < MAX_PAGE_TEXT as usize {
        lines.push(line);
        length += line.len() + 1;
    }
    // Every line drawn within the page.
    let mut page = (*page(&lines)).clone();
    let height = 1.0 / lines.len() as f64;
    let mut row = 0;
    for (char_box, c) in page.boxes.iter_mut().zip(page.text.chars()) {
        if c == '\n' {
            row += 1;
            continue;
        }
        let top = f64::from(row) * height;
        let left = f64::from(char_box.left) / f64::from(CharBox::UNIT);
        *char_box = CharBox::from_fractions(left, top, left + 0.01, top + height);
    }
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let started = Instant::now();
        let found = matches(&regex, &page);
        best = best.min(started.elapsed());
        assert_eq!(found.len(), lines.len());
    }
    let most = if cfg!(debug_assertions) {
        Duration::from_millis(20)
    } else {
        Duration::from_millis(2)
    };
    assert!(best < most, "{best:?}");
}
