//! Tests of one window's view of a PDF (ADR 0231, step 5b): its probe, its first page fitted,
//! its refit once a new size settles, its page brought within the count, and its lines.
//!
//! Must not depend on: the host or the viewer; answers are made here.

use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::message::{Format, Refusal};

use super::super::super::draw::ImageShows;
use super::super::view::REFIT_AFTER;
use super::{PdfView, why};

fn view() -> PdfView {
    let editor = Editor::with_buffer(Buffer::from_text("a.pdf", ""));
    let window = editor.window();
    PdfView::new(window.id(), window.buffer(), 7, 1)
}

fn info(pages: u32) -> Answer {
    Answer::Info {
        format: Format::Pdf,
        width: 612,
        height: 792,
        frames: pages,
        orientation: 1,
    }
}

fn pixels(width: u32, height: u32) -> Answer {
    let bytes = usize::try_from(width * height * 4).unwrap();
    Answer::Pixels {
        width,
        height,
        frame: 0,
        delay_ms: 0,
        rgba: vec![255; bytes].into(),
    }
}

fn line(view: &PdfView) -> Option<String> {
    match view.shows() {
        ImageShows::Line(line) => Some(line),
        ImageShows::Picture(..) => None,
    }
}

#[test]
fn it_probes_then_asks_for_its_first_page_fitted_to_the_text_area() {
    let mut view = view();
    let now = Instant::now();
    assert_eq!(view.next_ask((800, 600), now), Some(Ask::Probe));
    assert_eq!(
        view.next_ask((800, 600), now),
        None,
        "one request at a time"
    );
    assert_eq!(view.note(), "", "no count before the probe");
    view.answered(info(12), 1);
    assert_eq!(view.note(), "P1/12");
    assert_eq!(
        view.next_ask((800, 600), now),
        Some(Ask::Decode {
            max_width: 800,
            max_height: 600,
            frame: 0,
        })
    );
    assert_eq!(line(&view).as_deref(), Some("Drawing the page…"));
    view.answered(pixels(464, 600), 2);
    let ImageShows::Picture(picture, shown) = view.shows() else {
        panic!("the page shows");
    };
    assert_eq!(
        (picture.width, picture.height, picture.version),
        (464, 600, 2)
    );
    assert_eq!(
        (shown.width, shown.height, shown.scroll),
        (464, 600, (0, 0))
    );
    assert_eq!(view.next_ask((800, 600), now), None, "nothing more to ask");
}

#[test]
fn a_new_size_is_fitted_once_it_has_settled() {
    let mut view = view();
    let start = Instant::now();
    view.next_ask((800, 600), start);
    view.answered(info(2), 1);
    view.next_ask((800, 600), start);
    view.answered(pixels(464, 600), 2);
    let later = start + Duration::from_millis(100);
    assert_eq!(view.next_ask((400, 600), later), None, "not settled");
    assert_eq!(view.refit_at(), Some(later + REFIT_AFTER));
    assert_eq!(
        view.next_ask((400, 600), later + REFIT_AFTER),
        Some(Ask::Decode {
            max_width: 400,
            max_height: 600,
            frame: 0,
        })
    );
    view.answered(pixels(400, 518), 3);
    assert_eq!(view.refit_at(), None);
}

#[test]
fn an_empty_text_area_asks_nothing() {
    let mut view = view();
    assert_eq!(view.next_ask((0, 600), Instant::now()), None);
}

#[test]
fn a_page_past_the_last_is_brought_back_to_it() {
    let mut view = view();
    view.page = 9;
    view.next_ask((800, 600), Instant::now());
    view.answered(info(3), 1);
    assert_eq!(view.note(), "P3/3");
}

#[test]
fn a_refusal_stops_it_with_the_line_that_says_why() {
    let mut view = view();
    let now = Instant::now();
    view.next_ask((800, 600), now);
    view.answered(Answer::Refused(Refusal::Locked), 1);
    assert_eq!(
        line(&view).as_deref(),
        Some("The PDF needs a password: it is not shown.")
    );
    assert_eq!(
        view.next_ask((800, 600), now),
        None,
        "nothing more is asked"
    );
    assert_eq!(view.refit_at(), None);
}

#[test]
fn each_answer_without_a_page_has_a_line_of_its_own_about_a_pdf() {
    let lines = [
        why(&Answer::Refused(Refusal::TooManyPages)),
        why(&Answer::Refused(Refusal::FileTooLarge)),
        why(&Answer::Refused(Refusal::Unknown)),
        why(&Answer::TimedOut),
        why(&Answer::Unavailable(Unavailable::Mismatch)),
        why(&Answer::Failed),
    ];
    for line in &lines {
        assert!(line.contains("PDF") || line.contains("page"), "{line}");
        assert!(!line.contains("picture"), "{line}");
    }
}
