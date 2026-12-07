//! Tests of one window's view of a PDF (ADR 0231, step 5b): its probe, its first page fitted,
//! its refit once a new size settles, its page brought within the count, and its lines; the
//! page keys and their edges, zoom and the fits, the page kept across a revert, the page
//! centred across, and the pages drawn ahead; scrolling on to the next or the previous page at
//! an edge, and turning (step 5c); the history of pages, a register's mark and a saved place
//! (step 5c-2).
//!
//! Must not depend on: the host or the viewer; answers are made here.

use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, ImageScroll, PdfChange};
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::message::{Format, Refusal};

use super::super::super::draw::ImageShows;
use super::super::view::REFIT_AFTER;
use super::{Fit, PdfView, Place, why};

/// A cell of text in device pixels.
const CELL: (u32, u32) = (10, 20);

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

/// Pixels of `page`, drawn at `width` × `height`.
fn page_pixels(page: u32, width: u32, height: u32) -> Answer {
    let Answer::Pixels { rgba, .. } = pixels(width, height) else {
        unreachable!()
    };
    Answer::Pixels {
        width,
        height,
        frame: page,
        delay_ms: 0,
        rgba,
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
    let ImageShows::Picture(picture, shown, ..) = view.shows() else {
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

/// A view of a PDF of `pages` US Letter pages whose first page shows fitted to 800 × 600.
fn shown(pages: u32) -> (PdfView, Instant) {
    let mut view = view();
    let now = Instant::now();
    view.next_ask((800, 600), now);
    view.answered(info(pages), 1);
    view.next_ask((800, 600), now);
    view.answered(pixels(464, 600), 2);
    (view, now)
}

fn page_size(page: u32) -> Answer {
    Answer::Page {
        page,
        width: 612,
        height: 792,
        turns: 0,
    }
}

#[test]
fn pages_go_by_steps_and_stop_at_the_edges_saying_so() {
    let (mut view, now) = shown(3);
    assert_eq!(view.change(PdfChange::Next(1), CELL), Ok(()));
    assert_eq!(view.note(), "P2/3");
    assert_eq!(
        view.next_ask((800, 600), now),
        Some(Ask::Page { page: 1 }),
        "its size first"
    );
    view.answered(page_size(1), 3);
    assert_eq!(
        view.next_ask((800, 600), now),
        Some(Ask::Decode {
            max_width: 800,
            max_height: 600,
            frame: 1,
        })
    );
    assert_eq!(
        view.change(PdfChange::Next(2), CELL),
        Err("Last page".into())
    );
    assert_eq!(
        view.change(PdfChange::Next(-2), CELL),
        Err("First page".into())
    );
    assert_eq!(view.note(), "P2/3", "nothing changed");
    view.change(PdfChange::Last, CELL).unwrap();
    assert_eq!(view.note(), "P3/3");
    view.change(PdfChange::First, CELL).unwrap();
    assert_eq!(view.note(), "P1/3");
    view.change(PdfChange::Goto(3), CELL).unwrap();
    assert_eq!(view.note(), "P3/3");
    for number in [0, 4, -1] {
        assert_eq!(
            view.change(PdfChange::Goto(number), CELL),
            Err(format!("No such page: {number}"))
        );
    }
}

#[test]
fn nothing_changes_before_the_pages_are_counted() {
    let mut view = view();
    assert_eq!(view.change(PdfChange::Next(1), CELL), Ok(()));
    assert_eq!(view.change(PdfChange::Zoom(1.1), CELL), Ok(()));
    assert_eq!((view.page, view.fit), (0, Fit::Page));
}

#[test]
fn a_zoom_goes_from_the_scale_shown_and_fits_ask_their_boxes_at_once() {
    let (mut view, now) = shown(2);
    view.change(PdfChange::Zoom(1.1), CELL).unwrap();
    let Fit::Scale(scale) = view.fit else {
        panic!("a scale: {:?}", view.fit);
    };
    assert!(
        (scale - 600.0 / 792.0 * 1.1).abs() < 1e-9,
        "fit page's, as large as fits"
    );
    assert_eq!(
        view.next_ask((800, 600), now),
        Some(Ask::Decode {
            max_width: 510,
            max_height: 660,
            frame: 0,
        })
    );
    view.answered(pixels(510, 660), 3);
    view.change(PdfChange::Zoom(1.0 / 1.1), CELL).unwrap();
    assert_eq!(view.fit, Fit::Scale(scale / 1.1), "from the scale itself");
    view.answered(Answer::Failed, 4);
    let mut asks = Vec::new();
    for (change, fit) in [
        (PdfChange::FitWidth, Fit::Width),
        (PdfChange::FitHeight, Fit::Height),
        (PdfChange::FitPage, Fit::Page),
    ] {
        let (mut view, now) = shown(2);
        view.change(change, CELL).unwrap();
        assert_eq!(view.fit, fit);
        asks.push(view.next_ask((800, 600), now));
    }
    let decode = |max_width, max_height| {
        Some(Ask::Decode {
            max_width,
            max_height,
            frame: 0,
        })
    };
    assert_eq!(
        asks,
        [decode(800, 16384), decode(16384, 600), None],
        "at once; the page fitted already is not asked again"
    );
    let (mut view, _) = shown(2);
    view.change(PdfChange::Zoom(1.1), CELL).unwrap();
    view.change(PdfChange::Reset, CELL).unwrap();
    assert_eq!(view.fit, Fit::Page, "0 goes back to the first view");
}

#[test]
fn a_scale_does_not_follow_the_window() {
    let (mut view, now) = shown(2);
    view.change(PdfChange::Zoom(1.1), CELL).unwrap();
    view.next_ask((800, 600), now);
    view.answered(pixels(510, 660), 3);
    assert_eq!(view.next_ask((400, 300), now + REFIT_AFTER), None);
    assert_eq!(view.refit_at(), None);
}

#[test]
fn a_revert_keeps_the_page_and_the_fit_within_the_new_count() {
    let (mut view, _) = shown(5);
    view.change(PdfChange::Goto(4), CELL).unwrap();
    view.change(PdfChange::FitWidth, CELL).unwrap();
    let mut again = PdfView::new(view.window, view.buffer, 9, 2).carrying(&view);
    assert_eq!((again.page, again.fit), (3, Fit::Width));
    assert_eq!(again.next_ask((800, 600), Instant::now()), Some(Ask::Probe));
    again.answered(info(2), 3);
    assert_eq!(again.note(), "P2/2");
}

#[test]
fn a_page_narrower_than_the_window_is_centred_across_from_the_top() {
    let (view, _) = shown(1);
    let ImageShows::Picture(_, shown, ..) = view.shows() else {
        panic!("the page shows");
    };
    assert_eq!(shown.inset, (168, 0));
}

#[test]
fn the_pages_after_and_before_are_drawn_ahead_once_its_own_shows() {
    let (mut view, now) = shown(3);
    view.change(PdfChange::Next(1), CELL).unwrap();
    assert_eq!(
        view.next_ahead(|_, _| false),
        None,
        "not before its own page"
    );
    view.next_ask((800, 600), now);
    view.answered(page_size(1), 3);
    view.next_ask((800, 600), now);
    view.answered(pixels(464, 600), 4);
    let decode = |frame| Ask::Decode {
        max_width: 800,
        max_height: 600,
        frame,
    };
    assert_eq!(view.next_ahead(|_, _| false), Some(decode(2)));
    assert_eq!(view.next_ahead(|_, _| false), None, "one at a time");
    let drawn = view.answered_ahead(pixels(464, 600)).unwrap();
    assert_eq!((drawn.0, drawn.1), (((800, 600), 2), (464, 600)));
    assert_eq!(
        view.next_ahead(|_, page| page == 2),
        Some(decode(0)),
        "the cache holds the next"
    );
    assert_eq!(view.answered_ahead(Answer::Failed), None);
    assert_eq!(
        view.next_ahead(|_, page| page == 2),
        None,
        "a page it could not draw is not asked again"
    );
}

#[test]
fn a_scale_draws_ahead_once_it_knows_the_page_s_size() {
    let (mut view, now) = shown(2);
    view.change(PdfChange::Zoom(1.1), CELL).unwrap();
    view.next_ask((800, 600), now);
    view.answered(pixels(510, 660), 3);
    assert_eq!(view.next_ahead(|_, _| false), Some(Ask::Page { page: 1 }));
    assert_eq!(view.answered_ahead(page_size(1)), None);
    assert_eq!(
        view.next_ahead(|_, _| false),
        Some(Ask::Decode {
            max_width: 510,
            max_height: 660,
            frame: 1,
        })
    );
}

#[test]
fn a_zoom_right_after_a_fit_starts_from_that_fit_not_the_picture_still_shown() {
    let (mut view, _) = shown(2);
    view.change(PdfChange::FitWidth, CELL).unwrap();
    // The page drawn at fit page still shows: the zoom goes from fit width's scale.
    view.change(PdfChange::Zoom(1.1), CELL).unwrap();
    assert_eq!(view.fit, Fit::Scale(800.0 / 612.0 * 1.1));
}

/// A view of 3 pages whose first shows drawn at 1000 × 1035, larger than its 800 × 600 window.
fn tall() -> PdfView {
    let (mut view, _) = shown(3);
    view.answered(page_pixels(0, 1000, 1035), 3);
    view
}

#[test]
fn a_page_scrolls_by_lines_columns_and_windows_within_itself() {
    let mut view = tall();
    view.change(PdfChange::Scroll(ImageScroll::Lines(1)), CELL)
        .unwrap();
    assert_eq!(view.scrolled(), (0, 20), "a cell's height");
    view.change(PdfChange::Scroll(ImageScroll::Columns(2)), CELL)
        .unwrap();
    assert_eq!(view.scrolled(), (20, 20));
    view.change(PdfChange::Scroll(ImageScroll::Screens(1)), CELL)
        .unwrap();
    assert_eq!(
        view.scrolled(),
        (20, 435),
        "a window less two lines, to the bottom"
    );
    view.change(PdfChange::Scroll(ImageScroll::Screens(1)), CELL)
        .unwrap();
    assert_eq!(
        (view.scrolled(), view.page),
        ((20, 435), 0),
        "it stays on its page"
    );
    view.change(PdfChange::Scroll(ImageScroll::Right), CELL)
        .unwrap();
    assert_eq!(view.scrolled(), (200, 435));
    let ImageShows::Picture(_, shown, ..) = view.shows() else {
        panic!("the page shows");
    };
    assert_eq!((shown.scroll, shown.inset), ((200, 435), (0, 0)));
}

#[test]
fn at_its_edge_a_page_goes_on_to_the_next_from_its_top_and_back_to_the_previous_from_its_bottom() {
    let mut view = tall();
    view.change(PdfChange::Scroll(ImageScroll::Columns(3)), CELL)
        .unwrap();
    view.change(PdfChange::ScrollOrPage(ImageScroll::Screens(1)), CELL)
        .unwrap();
    assert_eq!(
        (view.page, view.scrolled()),
        (0, (30, 435)),
        "scrolled first"
    );
    view.change(PdfChange::ScrollOrPage(ImageScroll::Screens(1)), CELL)
        .unwrap();
    assert_eq!(view.note(), "P2/3");
    assert_eq!(view.scrolled(), (30, 0), "its top, across as before");
    view.change(PdfChange::LineOrPage(-1), CELL).unwrap();
    assert_eq!(view.note(), "P1/3", "a line back at the top goes back");
    view.answered(page_pixels(0, 1000, 1035), 4);
    assert_eq!(view.scrolled(), (30, 435), "from its bottom once drawn");
    view.change(PdfChange::Goto(1), CELL).unwrap();
    assert_eq!(view.scrolled(), (30, 0), "a page's number shows its top");
}

#[test]
fn past_the_first_or_the_last_page_a_window_s_scroll_says_so_and_a_line_s_does_not() {
    let (mut view, _) = shown(2);
    // The whole page shows: each scroll is at its edge.
    assert_eq!(
        view.change(PdfChange::ScrollOrPage(ImageScroll::Screens(-1)), CELL),
        Err("First page".into())
    );
    assert_eq!(view.change(PdfChange::LineOrPage(-1), CELL), Ok(()));
    view.change(PdfChange::ScrollOrPage(ImageScroll::Lines(2)), CELL)
        .unwrap();
    assert_eq!(view.note(), "P2/2", "a number of lines goes on too");
    assert_eq!(
        view.change(PdfChange::ScrollOrPage(ImageScroll::Screens(1)), CELL),
        Err("Last page".into())
    );
    assert_eq!(view.change(PdfChange::LineOrPage(1), CELL), Ok(()));
    assert_eq!(view.note(), "P2/2");
}

#[test]
fn a_turned_page_is_drawn_upright_in_the_box_turned_and_shown_turned() {
    let (mut view, now) = shown(3);
    view.change(PdfChange::Rotate(1), CELL).unwrap();
    assert_eq!(
        view.next_ask((800, 600), now),
        Some(Ask::Decode {
            max_width: 600,
            max_height: 800,
            frame: 0,
        }),
        "the window's box, turned"
    );
    view.answered(page_pixels(0, 600, 776), 3);
    let ImageShows::Picture(picture, shown, ..) = view.shows() else {
        panic!("the page shows");
    };
    assert_eq!((picture.width, picture.height), (600, 776), "drawn upright");
    assert_eq!(
        (shown.width, shown.height, shown.turns, shown.inset),
        (776, 600, 1, (12, 0)),
        "shown turned, centred across"
    );
    view.change(PdfChange::Rotate(-1), CELL).unwrap();
    view.change(PdfChange::Rotate(-1), CELL).unwrap();
    assert_eq!(view.turns, 3, "anticlockwise past upright");
}

#[test]
fn a_turn_is_kept_across_a_revert_and_made_before_the_pages_are_counted() {
    let mut view = view();
    view.change(PdfChange::Rotate(1), CELL).unwrap();
    assert_eq!(view.turns, 1);
    let again = PdfView::new(view.window, view.buffer, 9, 2).carrying(&view);
    assert_eq!(again.turns, 1);
}

#[test]
fn a_scroll_right_after_a_fit_scrolls_the_page_as_that_fit_will_draw_it() {
    let (mut view, _) = shown(3);
    view.change(PdfChange::FitWidth, CELL).unwrap();
    // The whole page drawn at fit page still shows; fitted to the width it is 1035 high.
    view.change(PdfChange::ScrollOrPage(ImageScroll::Screens(1)), CELL)
        .unwrap();
    assert_eq!((view.note().as_str(), view.scrolled()), ("P1/3", (0, 435)));
}

#[test]
fn the_history_walks_back_and_forward_over_the_pages_shown() {
    let (mut view, _) = shown(5);
    view.change(PdfChange::Goto(4), CELL).unwrap();
    view.change(PdfChange::Last, CELL).unwrap();
    view.change(PdfChange::Back(1), CELL).unwrap();
    assert_eq!(view.note(), "P4/5");
    view.change(PdfChange::Back(1), CELL).unwrap();
    assert_eq!(view.note(), "P1/5");
    assert_eq!(
        view.change(PdfChange::Back(1), CELL),
        Err("End of history".into())
    );
    view.change(PdfChange::Back(-2), CELL).unwrap();
    assert_eq!(view.note(), "P5/5");
    assert_eq!(
        view.change(PdfChange::Back(-1), CELL),
        Err("Beginning of history".into())
    );
}

#[test]
fn a_mark_shows_its_page_fit_and_scroll_again() {
    let mut view = tall();
    view.change(PdfChange::Scroll(ImageScroll::Lines(2)), CELL)
        .unwrap();
    let mark = view.mark();
    view.change(PdfChange::Last, CELL).unwrap();
    view.change(PdfChange::FitWidth, CELL).unwrap();
    view.jump(mark).unwrap();
    assert_eq!((view.note().as_str(), view.fit), ("P1/3", Fit::Page));
    assert_eq!(view.scrolled(), (0, 40));
    view.change(PdfChange::Back(1), CELL).unwrap();
    assert_eq!(view.note(), "P3/3", "a jump goes in the history");
}

#[test]
fn a_saved_place_is_taken_before_the_count_and_brought_within_it() {
    let mut view = view();
    assert!(view.unplaced());
    let place = Place {
        page: 9,
        fit: Fit::Width,
        turns: 1,
    };
    view.take_place(Some(place));
    assert!(!view.unplaced(), "one place only");
    assert_eq!(view.place(), None, "none to keep before the count");
    view.next_ask((800, 600), Instant::now());
    view.answered(info(4), 1);
    assert_eq!(view.note(), "P4/4");
    assert_eq!(
        view.place(),
        Some(Place {
            page: 3,
            fit: Fit::Width,
            turns: 1
        })
    );
    // A view that counted its pages takes no place.
    let (mut counted, _) = shown(3);
    assert!(!counted.unplaced());
    counted.take_place(Some(place));
    assert_eq!(counted.note(), "P1/3");
}
