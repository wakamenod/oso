//! Tests of a PDF's occur list's search through its pages (ADR 0231, step 6c): the pages in
//! order, each text asked for once it is wanted, the budget an event, the matches with their
//! lines and pages, the most it lists, the pages left, and the match shown marked only on its
//! page in its window.
//!
//! Must not depend on: the viewer or the editor's windows; the texts are made here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, compile_regex};
use oso_view::message::{CharBox, PageText};

use super::super::tests::{buffer, page};
use super::super::texts::Texts;
use super::{Job, List, MOST_HITS, Occurs};

/// A list of `pdf`'s three pages for `pattern`, with its texts: page 1, from 0, has "word"
/// twice on two lines, page 2 once, and page 0 none.
fn three_pages(pdf: BufferId, pattern: &str) -> (Job, Texts) {
    let mut texts = Texts::default();
    let pages = [
        page(&["nothing here"]),
        page(&["a word", "and a Word too"]),
        page(&["the last word"]),
    ];
    for (at, text) in (0..).zip(pages) {
        texts.put((pdf, 1, at), text);
    }
    (Job::new(compile_regex(pattern).unwrap(), 3), texts)
}

/// Each match listed: its page from 0, its line, and the match in it.
fn listed(job: &Job) -> Vec<(u32, &str, &str)> {
    (job.hits.iter())
        .map(|(_, listed)| {
            (
                listed.page,
                listed.line.as_str(),
                &listed.line[listed.mark.clone()],
            )
        })
        .collect()
}

#[test]
fn the_pages_are_searched_in_order_each_text_waited_for_and_matches_listed_with_their_lines() {
    let pdf = buffer();
    let (mut job, mut held) = three_pages(pdf, "word");
    let later = Instant::now() + Duration::from_secs(60);
    // With no text held, it waits for the first page's.
    let mut texts = Texts::default();
    assert!(!job.go_on(&mut texts, (pdf, 1), later));
    assert_eq!((job.next, job.left()), (Some(0), 3));
    // A text that comes in is searched, and it waits for the next.
    texts.put((pdf, 1, 0), held.get(pdf, 1, 0).unwrap());
    assert!(job.go_on(&mut texts, (pdf, 1), later));
    assert_eq!((job.next, job.left(), job.hits.len()), (Some(1), 2, 0));
    // All held: all searched, a lower-case pattern matching either case.
    assert!(job.go_on(&mut held, (pdf, 1), later));
    assert_eq!((job.next, job.left(), job.stopped), (None, 0, false));
    assert_eq!(
        listed(&job),
        [
            (1, "a word", "word"),
            (1, "and a Word too", "Word"),
            (2, "the last word", "word"),
        ]
    );
    // An upper-case letter makes the case count, as query-replace's smart case does.
    let (mut job, mut held) = three_pages(pdf, "Word");
    job.go_on(&mut held, (pdf, 1), later);
    assert_eq!(listed(&job), [(1, "and a Word too", "Word")]);
    // Another revision's texts are none of its.
    let (mut job, mut held) = three_pages(pdf, "word");
    assert!(!job.go_on(&mut held, (pdf, 2), later));
}

#[test]
fn a_page_past_the_budget_waits_for_the_next_event() {
    let pdf = buffer();
    let (mut job, mut texts) = three_pages(pdf, "word");
    // A deadline passed: one page an event.
    assert!(job.go_on(&mut texts, (pdf, 1), Instant::now()));
    assert_eq!(job.next, Some(1));
    assert!(job.go_on(&mut texts, (pdf, 1), Instant::now()));
    assert_eq!((job.next, job.hits.len()), (Some(2), 2));
}

#[test]
fn the_list_stops_at_its_most_matches_and_says_so() {
    let pdf = buffer();
    let mut texts = Texts::default();
    let count = MOST_HITS + 5;
    let text = PageText {
        text: "a".repeat(count),
        boxes: vec![CharBox::from_fractions(0.0, 0.0, 0.01, 0.01); count],
        cut: false,
    };
    texts.put((pdf, 1, 0), Arc::new(text));
    texts.put((pdf, 1, 1), page(&["a"]));
    let mut job = Job::new(compile_regex("a").unwrap(), 2);
    job.go_on(
        &mut texts,
        (pdf, 1),
        Instant::now() + Duration::from_secs(60),
    );
    assert_eq!(
        (job.hits.len(), job.stopped, job.next),
        (MOST_HITS, true, None)
    );
    // A PDF of no pages lists nothing, and waits for none.
    let job = Job::new(compile_regex("a").unwrap(), 0);
    assert_eq!((job.next, job.left()), (None, 0));
}

#[test]
fn the_list_wants_its_next_page_and_marks_its_match_shown_on_its_page_in_its_window() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.pdf", ""));
    let pdf = editor.window().buffer();
    let window = editor.window().id();
    let list = editor.add_buffer(Buffer::from_text("*PDF-Occur*", ""));
    let (mut job, mut texts) = three_pages(pdf, "word");
    let mut occurs = Occurs::default();
    assert_eq!(occurs.wanted(), None);
    occurs.list = Some(List {
        buffer: list,
        window,
        pdf,
        revision: 1,
        job: Job::new(compile_regex("word").unwrap(), 3),
        shown: None,
        written: None,
        changed: true,
    });
    assert_eq!(occurs.wanted(), Some((pdf, 1, 0)));
    job.go_on(
        &mut texts,
        (pdf, 1),
        Instant::now() + Duration::from_secs(60),
    );
    let kept = occurs.list.as_mut().unwrap();
    kept.job = job;
    assert_eq!(occurs.wanted(), None);
    // The second match, on page 1, shown: marked there, in its window, at its revision only.
    occurs.list.as_mut().unwrap().shown = Some((1, false));
    let start = |found: Option<&super::Found>| found.map(super::Found::start);
    let second = occurs.list.as_ref().unwrap().job.hits[1].0.start();
    assert_eq!(start(occurs.shown_on((window, pdf, 1), 1)), Some(second));
    assert_eq!(start(occurs.shown_on((window, pdf, 1), 2)), None);
    assert_eq!(start(occurs.shown_on((window, pdf, 2), 1)), None);
    assert_eq!(start(occurs.shown_on((window, list, 1), 1)), None);
    // A search started: nothing is marked.
    occurs.hide_shown();
    assert_eq!(start(occurs.shown_on((window, pdf, 1), 1)), None);
}
