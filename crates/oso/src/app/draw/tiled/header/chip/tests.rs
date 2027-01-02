//! Tests of the chip that says what waits: what it gives up in a narrow row, its ground, and how it
//! looks blinked off.
//!
//! Must not depend on: a window or a real session; a sign and a status stand for them.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, Status, WaitSign};
use oso_core::frame::FrameSize;
use oso_render::Face;

use super::super::Header;
use super::Chip;

fn text(chip: &Chip<'_>) -> String {
    chip.spans(Face::Text).map(|span| span.text).concat()
}

#[test]
fn it_gives_up_its_word_then_cells_of_its_name_then_the_name() {
    let sign = WaitSign::new("fix-login", "approval", 3);
    let mut chip = Chip::of(&sign);
    let whole = " ⚠  fix-login approval · +2  C-c C-j ";
    assert_eq!((text(&chip).as_str(), chip.cells()), (whole, 37));
    assert_eq!((chip.taken(), chip.ground(5)), (39, Some((5, 37))));
    chip.drop_word();
    assert_eq!(text(&chip), " ⚠  fix-login · +2  C-c C-j ");
    chip.cut_name(2);
    assert_eq!(text(&chip), " ⚠  fix-lo… · +2  C-c C-j ");
    chip.cut_name(4);
    assert_eq!(text(&chip), " ⚠  3  C-c C-j ");
    chip.drop_key();
    assert_eq!(text(&chip), " ⚠  3 ");
}

#[test]
fn blinked_off_it_keeps_its_words_and_cells_and_has_no_ground() {
    let sign = WaitSign::new("fix-login", "approval", 1);
    let dark = sign.clone().blinked(true);
    let (lit, dark) = (Chip::of(&sign), Chip::of(&dark));
    assert_eq!(text(&dark), text(&lit).replace('⚠', " "));
    assert_eq!(dark.ground(5), None);
    let faces = dark.spans(Face::Text).map(|span| span.face);
    assert!(!faces.contains(&Face::Request));
}

/// In a request's form, on another ground, with another mark and another word (ADR 0393).
#[test]
fn what_a_session_told_is_a_chip_on_a_ground_of_its_own() {
    let of = |failed| WaitSign::told("make-dist", failed, 2);
    let (done, failed) = (of(false), of(true));
    let (done, failed) = (Chip::of(&done), Chip::of(&failed));
    assert_eq!(text(&done), " ✓  make-dist tells you · +1  C-c C-j ");
    assert_eq!(text(&failed), " ✗  make-dist failed · +1  C-c C-j ");
    for chip in [&done, &failed] {
        assert_eq!(chip.ground_face(), Face::Tell);
        let faces = chip.spans(Face::Text).map(|span| span.face);
        assert!(!faces.contains(&Face::Request) && !faces.contains(&Face::RequestTitle));
        assert!(!faces.contains(&Face::SessionAlert));
    }
    // A failure is red in its mark and its word alone.
    let red = failed.spans(Face::Text);
    let red: Vec<_> = (red.iter().filter(|span| span.face == Face::TellFailed))
        .map(|span| span.text)
        .collect();
    assert_eq!(red, ["✗ ", "failed"]);
    let waits = WaitSign::new("fix-login", "approval", 1);
    assert_eq!(Chip::of(&waits).ground_face(), Face::Request);
}

#[test]
fn with_nothing_waiting_it_takes_no_cells() {
    let none = WaitSign::default();
    let mut chip = Chip::of(&none);
    chip.cut_name(3);
    assert_eq!((chip.taken(), chip.ground(5)), (0, None));
}

/// What waits stands left of the state while the window is selected. A narrow row keeps its mark, count and
/// key, and cuts the window's own name only after its name is gone. The key goes where that name would be cut past
/// reading.
#[test]
fn what_waits_is_a_chip_that_a_narrow_row_shortens() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a-long-name.txt", "text\n"));
    editor.set_frame_size(FrameSize {
        rows: 10,
        columns: 200,
    });
    editor.set_wait_sign(WaitSign::new("fix-login", "approval", 3));
    let mut status = Status::default();
    editor.drawn_status_into(editor.window().id(), &mut status);
    let header =
        |columns| super::super::header(&status, (None, false, None), (columns, None, None));
    let text = |header: &Header<'_>| header.spans.iter().map(|s| s.text).collect::<String>();
    let wide = header(120);
    let shown = text(&wide);
    assert!(
        shown.ends_with(" ⚠  fix-login approval · +2  C-c C-j   1:0 "),
        "{shown}"
    );
    let (start, cells) = wide.chip.expect("its ground");
    assert_eq!(start + cells + "  1:0 ".len(), 120);
    for columns in (24..120).rev() {
        let laid = header(columns);
        let shown = text(&laid);
        assert_eq!(shown.chars().count(), columns.max(24), "{shown}");
        let key = shown.contains("C-c C-j");
        assert_eq!(key, columns >= 28, "{columns}: {shown}");
        let named = shown.contains("fix-");
        assert!(named || shown.contains("⚠  3 "), "{shown}");
        assert!(named || key || shown.contains(".txt"), "{shown}");
        assert!(!named || shown.contains("a-long-name.txt"), "{shown}");
        let (start, cells) = laid.chip.expect("its ground");
        let ground: String = shown.chars().skip(start).take(cells).collect();
        assert!(
            ground.starts_with(" ⚠") && ground.ends_with(if key { "C-c C-j " } else { "3 " }),
            "{shown}"
        );
    }
}
