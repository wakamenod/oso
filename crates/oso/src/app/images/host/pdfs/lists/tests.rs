//! Tests of what the helper read of a PDF beside its pages (ADR 0231, step 5d): the labels are
//! asked for once the pages are counted and the page is drawn, the outline when wanted and
//! first, a failed read is asked for again when wanted again, a view gone asks again through
//! another, and the labels list each label once with its first page.
//!
//! Must not depend on: the viewer or the editor's windows; answers are made here.

use std::time::Instant;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_view::client::{Answer, Ask};
use oso_view::message::{Format, OutlineEntry};

use super::super::super::super::pages::{List, PdfView};
use super::{Lists, candidates, follow_pdf_for_agents};

/// The text area in device pixels.
const AREA: (u32, u32) = (800, 600);

fn view(slot: u64) -> PdfView {
    let editor = Editor::with_buffer(Buffer::from_text("a.pdf", ""));
    let window = editor.window();
    PdfView::new(window.id(), window.buffer(), slot, 1)
}

/// `view` with its pages counted and its first page drawn, asking nothing more.
fn drawn(mut view: PdfView) -> PdfView {
    let now = Instant::now();
    assert_eq!(view.next_ask(AREA, now), Some(Ask::Probe));
    let info = Answer::Info {
        format: Format::Pdf,
        width: 612,
        height: 792,
        frames: 3,
        orientation: 1,
    };
    view.answered(info, 0);
    let Some(Ask::Decode {
        max_width,
        max_height,
        ..
    }) = view.next_ask(AREA, now)
    else {
        panic!("the first page is asked for");
    };
    let bytes = usize::try_from(max_width * max_height * 4).unwrap();
    let pixels = Answer::Pixels {
        width: max_width,
        height: max_height,
        frame: 0,
        delay_ms: 0,
        rgba: vec![255; bytes].into(),
    };
    view.answered(pixels, 1);
    view
}

fn entry(depth: u8, page: Option<u32>, title: &str) -> OutlineEntry {
    OutlineEntry {
        depth,
        page,
        title: title.into(),
    }
}

#[test]
fn the_labels_are_asked_for_once_the_page_is_drawn_and_listed_by_their_first_page() {
    let mut lists = Lists::default();
    let mut view = view(7);
    lists.give(&mut view);
    assert_eq!(view.wants, None, "not before the pages are counted");
    let mut view = drawn(view);
    lists.give(&mut view);
    assert_eq!(view.wants, Some(List::Labels));
    assert_eq!(view.next_ask(AREA, Instant::now()), Some(Ask::Labels));
    assert_eq!(view.listing, Some(List::Labels));
    lists.give(&mut view);
    assert_eq!(view.wants, None, "one list at a time");
    let labels = vec![
        "i".to_owned(),
        "ii".to_owned(),
        "1".to_owned(),
        "1".to_owned(),
    ];
    lists.answered((view.buffer, 1), List::Labels, Answer::Labels(labels));
    let listed = lists.labels(view.buffer, 1).unwrap();
    let rows: Vec<(&str, &str)> = listed
        .iter()
        .map(|candidate| (candidate.text(), candidate.annotation()))
        .collect();
    assert_eq!(rows, [("i", "1"), ("ii", "2"), ("1", "3")]);
    assert!(lists.labels(view.buffer, 2).is_none(), "another revision's");
}

#[test]
fn the_outline_is_asked_for_when_wanted_before_the_labels_and_shown_once_read() {
    let mut lists = Lists::default();
    let mut view = drawn(view(7));
    let window = view.window;
    lists.want_outline((view.buffer, 1), (window, true));
    lists.give(&mut view);
    assert_eq!(view.wants, Some(List::Outline));
    assert!(lists.take_shown().is_empty(), "nothing read yet");
    let entries = vec![entry(0, Some(0), "One"), entry(1, None, "Nowhere")];
    lists.answered(
        (view.buffer, 1),
        List::Outline,
        Answer::Outline(entries.clone()),
    );
    let shown = lists.take_shown();
    assert_eq!(shown.len(), 1);
    let (buffer, revision, read, show) = &shown[0];
    assert_eq!(
        (*buffer, *revision, *show),
        (view.buffer, 1, (window, true))
    );
    assert_eq!(read.as_deref().unwrap(), entries.as_slice());
    assert!(lists.take_shown().is_empty(), "shown once");
    assert_eq!(lists.outline(view.buffer, 1).unwrap().unwrap().len(), 2);
}

#[test]
fn a_failed_outline_says_so_and_is_asked_for_again_when_wanted_again() {
    let mut lists = Lists::default();
    let mut view = drawn(view(7));
    let window = view.window;
    lists.want_outline((view.buffer, 1), (window, false));
    lists.give(&mut view);
    view.wants = None;
    lists.answered((view.buffer, 1), List::Outline, Answer::Failed);
    let shown = lists.take_shown();
    assert!(matches!(shown.as_slice(), [(_, 1, Err(()), _)]));
    lists.want_outline((view.buffer, 1), (window, false));
    lists.give(&mut view);
    assert_eq!(view.wants, Some(List::Outline));
}

#[test]
fn what_a_gone_view_asked_for_is_asked_for_again_and_old_revisions_go() {
    let mut lists = Lists::default();
    let mut first = drawn(view(7));
    let buffer = first.buffer;
    lists.give(&mut first);
    assert_eq!(first.wants, Some(List::Labels));
    // The view of slot 7 went before it asked.
    lists.forget(|_, revision| revision == 1, |_| true, |_| false);
    let mut second = drawn(view(9));
    lists.give(&mut second);
    assert_eq!(second.wants, Some(List::Labels));
    lists.answered((buffer, 1), List::Labels, Answer::Labels(vec!["1".into()]));
    lists.forget(|_, revision| revision == 2, |_| true, |_| true);
    assert!(lists.labels(buffer, 1).is_none());
}

#[test]
fn no_labels_list_nothing() {
    assert!(candidates(&[]).is_empty());
}

#[test]
fn a_list_of_a_pdf_kept_from_agents_is_kept_from_them_too() {
    let mut editor = Editor::with_buffer(Buffer::from_text("plain.pdf", ""));
    let plain = editor.window().buffer();
    // A file whose path could not be resolved counts as one that may hold secrets.
    let mut secret = Buffer::visiting(std::path::PathBuf::from("/nowhere/.ssh/keys.pdf"));
    secret.judge_secret(None);
    assert!(secret.is_secret());
    let secret = editor.add_buffer(secret);
    let mut withheld = Buffer::from_text("withheld.pdf", "");
    withheld.withhold_from_agents();
    let withheld = editor.add_buffer(withheld);
    let list = editor.add_buffer(Buffer::from_text("*Outline*", ""));
    let kept = |editor: &Editor| editor.buffer(list).unwrap().withheld_from_agents();
    for (pdf, from_agents) in [(secret, true), (plain, false), (withheld, true)] {
        follow_pdf_for_agents(&mut editor, pdf, list);
        assert_eq!(kept(&editor), from_agents);
    }
    // With the PDF's buffer gone, the list stays as it was.
    editor.kill_buffer(withheld);
    follow_pdf_for_agents(&mut editor, withheld, list);
    assert!(kept(&editor));
}
