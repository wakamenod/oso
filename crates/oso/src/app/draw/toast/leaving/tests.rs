//! What a frame draws of a toast that goes (ADR 0299, "Motion, as amended").
//!
//! Must not depend on: a clock or the window; frames are built at the times given.

use std::time::{Duration, Instant};

use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize, Way};
use oso_render::{Lift, PaneId};

use super::super::TOAST_PANES;
use super::PANES;
use crate::app::draw::over::Over;
use crate::app::draw::{Cells, statuses_into, with_panes};

fn editor() -> Editor {
    let mut editor = Editor::default();
    editor.set_toasts(true);
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor
}

/// The toast's panels a frame draws: each one's id, cells and how it is drawn.
type Drawn = Vec<(PaneId, CellRect, Lift)>;

/// A frame of `editor` in `cells` at `at`, presented, with motion if `on`.
fn frame(editor: &Editor, cells: &mut Cells, (at, on): (Instant, bool)) -> (Drawn, bool) {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    cells.looks.toasts = true;
    cells.motion.begin_frame(at, on);
    let drawn = with_panes(editor, &statuses, cells, |panes| {
        let ids = [TOAST_PANES, PANES[0], PANES[1]].map(PaneId);
        (panes.iter().filter(|pane| ids.contains(&pane.id)))
            .filter_map(|pane| Some((pane.id, pane.panel.as_ref()?.cells, pane.lift)))
            .collect()
    });
    (drawn, cells.motion.end_frame(at, true))
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn covered(cells: &Cells) -> Vec<CellRect> {
    let toasts = cells.over.iter().filter_map(|over| match over {
        Over::Toast(cells) => Some(*cells),
        _ => None,
    });
    toasts.collect()
}

#[test]
fn a_toast_that_goes_fades_where_it_was_and_still_covers_the_text() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.message("Wrote it");
    frame(&editor, &mut cells, (start, true));
    let (shown, more) = frame(&editor, &mut cells, (start + ms(500), true));
    assert_eq!((shown.len(), more), (1, false));
    assert_eq!(shown[0].2, Lift::NONE);
    drop(editor.keep_echo());
    let (fading, more) = frame(&editor, &mut cells, (start + ms(1000), true));
    assert_eq!(fading.len(), 1);
    assert_eq!((fading[0].0, fading[0].1), (PaneId(PANES[0]), shown[0].1));
    assert!(more && fading[0].2.opacity < 1.0 && fading[0].2.opacity > 0.8);
    assert_eq!(covered(&cells), [shown[0].1]);
    let (gone, more) = frame(&editor, &mut cells, (start + ms(1100), true));
    assert!(gone.is_empty() && !more && covered(&cells).is_empty());
}

/// The keys tell fades with what its prefix is for, though the prefix is over (ADR 0301).
#[test]
fn the_keys_tell_fades_as_wide_as_it_was() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.set_keys_in_progress("C-x-");
    cells.prefix_words = "Files, buffers, windows".to_owned();
    frame(&editor, &mut cells, (start, true));
    let (shown, _) = frame(&editor, &mut cells, (start + ms(500), true));
    assert_eq!(
        shown[0].1.columns,
        "C-x-  Files, buffers, windows".len() + 2
    );
    editor.set_keys_in_progress("");
    cells.prefix_words.clear();
    let (fading, _) = frame(&editor, &mut cells, (start + ms(1000), true));
    assert_eq!((fading.len(), fading[0].1), (1, shown[0].1));
}

#[test]
fn a_notice_whose_while_is_over_fades_as_at_a_key() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.notice("fix-login is done");
    frame(&editor, &mut cells, (start, true));
    let (shown, more) = frame(&editor, &mut cells, (start + ms(500), true));
    assert_eq!((shown.len(), shown[0].2, more), (1, Lift::NONE, false));
    let said = editor.notice_said().unwrap();
    editor.notice_over(said);
    let gone = start + ms(5000);
    let (fading, more) = frame(&editor, &mut cells, (gone, true));
    assert_eq!((fading.len(), fading[0].1, more), (1, shown[0].1, true));
    assert_eq!(fading[0].0, PaneId(PANES[0]));
    let (_, still) = until_still(&editor, &mut cells, gone + ms(20));
    assert!(frame(&editor, &mut cells, (still, true)).0.is_empty());
}

#[test]
fn a_new_message_takes_the_place_of_one_that_fades() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.message("One");
    frame(&editor, &mut cells, (start, true));
    drop(editor.keep_echo());
    frame(&editor, &mut cells, (start + ms(500), true));
    editor.message("Another one");
    let (drawn, _) = frame(&editor, &mut cells, (start + ms(516), true));
    assert_eq!(drawn.len(), 1, "never two");
    assert_eq!(drawn[0].0, PaneId(TOAST_PANES));
    // A message that replaces one in view changes at once.
    frame(&editor, &mut cells, (start + ms(1000), true));
    editor.message("A third");
    let (drawn, more) = frame(&editor, &mut cells, (start + ms(1500), true));
    assert_eq!((drawn.len(), drawn[0].2, more), (1, Lift::NONE, false));
}

#[test]
fn nothing_fades_with_motion_off_or_in_a_frame_of_another_size() {
    let start = Instant::now();
    for (on, columns) in [(false, 80), (true, 60)] {
        let (mut editor, mut cells) = (editor(), Cells::default());
        editor.message("Wrote it");
        frame(&editor, &mut cells, (start, true));
        drop(editor.keep_echo());
        editor.set_frame_size(FrameSize { rows: 24, columns });
        let (drawn, more) = frame(&editor, &mut cells, (start + ms(500), on));
        assert!(drawn.is_empty() && !more, "{on} {columns}");
    }
}

/// Frames of `editor` 20 ms apart from `from`, for as long as each asks for the next: how many
/// there were, and when the last was. A motion that never ends fails.
fn until_still(editor: &Editor, cells: &mut Cells, from: Instant) -> (usize, Instant) {
    let mut at = from;
    for frames in 1..=20 {
        if !frame(editor, cells, (at, true)).1 {
            return (frames, at);
        }
        at += ms(20);
    }
    panic!("a frame is still due");
}

/// `editor` with a message's toast that began to fade at the time given.
fn fades(editor: &mut Editor, cells: &mut Cells) -> Instant {
    let start = Instant::now();
    editor.message("Wrote it");
    frame(editor, cells, (start, true));
    frame(editor, cells, (start + ms(500), true));
    drop(editor.keep_echo());
    let gone = start + ms(1000);
    let (drawn, more) = frame(editor, cells, (gone, true));
    assert!(drawn.len() == 1 && more);
    gone
}

#[test]
fn a_toast_that_comes_mid_fade_goes_on_from_how_faint_the_last_was() {
    let (mut editor, mut cells) = (editor(), Cells::default());
    let gone = fades(&mut editor, &mut cells);
    let (fading, _) = frame(&editor, &mut cells, (gone + ms(40), true));
    let faint = fading[0].2.opacity;
    assert!(faint > 0.4 && faint < 0.6, "{faint}");
    editor.message("Another one");
    let (drawn, more) = frame(&editor, &mut cells, (gone + ms(41), true));
    assert_eq!(
        (drawn.len(), drawn[0].0, more),
        (1, PaneId(TOAST_PANES), true)
    );
    let there = drawn[0].2.opacity;
    assert!(
        (there - faint).abs() < 0.05,
        "no flash: {faint} then {there}"
    );
    let (_, still) = until_still(&editor, &mut cells, gone + ms(60));
    assert_eq!(frame(&editor, &mut cells, (still, true)).0[0].2, Lift::NONE);
}

/// The renderer refuses panes of one layer that overlap, and a toast's panel is drawn in all of
/// its anchor.
#[test]
fn toasts_that_show_and_fade_together_are_in_layers_of_their_own() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.set_keys_in_progress("C-x-");
    frame(&editor, &mut cells, (start, true));
    editor.set_keys_in_progress("");
    editor.message("word ".repeat(200));
    let mut statuses = Vec::new();
    statuses_into(&editor, &mut statuses);
    cells.motion.begin_frame(start + ms(500), true);
    let layers = with_panes(&editor, &statuses, &mut cells, |panes| {
        (panes.iter().filter(|pane| pane.id.0 >= TOAST_PANES))
            .filter(|pane| pane.id.0 <= PANES[1] + 1)
            .map(|pane| pane.layer)
            .collect::<Vec<_>>()
    });
    let apart: std::collections::BTreeSet<_> = layers.iter().collect();
    assert_eq!((layers.len(), apart.len()), (4, 4), "{layers:?}");
}

#[test]
fn a_tell_fades_while_the_message_its_key_gave_opens() {
    let (mut editor, mut cells, start) = (editor(), Cells::default(), Instant::now());
    editor.set_keys_in_progress("C-x-");
    frame(&editor, &mut cells, (start, true));
    frame(&editor, &mut cells, (start + ms(500), true));
    editor.set_keys_in_progress("");
    editor.message("Wrote it");
    let (drawn, more) = frame(&editor, &mut cells, (start + ms(1000), true));
    let ids: Vec<PaneId> = drawn.iter().map(|&(id, ..)| id).collect();
    assert!(more && ids.len() == 2, "{ids:?}");
    assert!(ids.contains(&PaneId(TOAST_PANES)) && ids.contains(&PaneId(PANES[1])));
    let (_, still) = until_still(&editor, &mut cells, start + ms(1020));
    assert_eq!(frame(&editor, &mut cells, (still, true)).0.len(), 1);
}

#[test]
fn selecting_a_page_mid_fade_drops_the_toast_and_it_does_not_come_back() {
    let (mut editor, mut cells) = (editor(), Cells::default());
    let text = editor.window().id();
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(right);
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    editor.select_window(text);
    let gone = fades(&mut editor, &mut cells);
    editor.select_window(right);
    let (drawn, more) = frame(&editor, &mut cells, (gone + ms(20), true));
    assert!(drawn.is_empty() && !more && covered(&cells).is_empty());
    editor.select_window(text);
    let (drawn, more) = frame(&editor, &mut cells, (gone + ms(40), true));
    assert!(drawn.is_empty() && !more);
}

#[test]
fn reduce_motion_turned_on_mid_fade_ends_it_at_once() {
    let (mut editor, mut cells) = (editor(), Cells::default());
    let gone = fades(&mut editor, &mut cells);
    let (drawn, more) = frame(&editor, &mut cells, (gone + ms(20), false));
    assert!(drawn.is_empty() && !more && covered(&cells).is_empty());
    let (drawn, more) = frame(&editor, &mut cells, (gone + ms(40), true));
    assert!(drawn.is_empty() && !more, "nor when it is off again");
}

#[test]
fn after_the_last_fade_no_frame_is_due_however_often_one_is_drawn() {
    let (mut editor, mut cells) = (editor(), Cells::default());
    let gone = fades(&mut editor, &mut cells);
    let (frames, still) = until_still(&editor, &mut cells, gone + ms(20));
    assert!(frames <= 5, "{frames} frames for 90 ms");
    // A frame for something else, such as a cursor's blink, starts nothing.
    for later in [1, 20, 150, 250, 5000] {
        let (drawn, more) = frame(&editor, &mut cells, (still + ms(later), true));
        assert!(drawn.is_empty() && !more, "{later} ms later");
    }
}

/// A page selected in a window of its own, and the window beside it.
fn page() -> (Editor, oso_core::window::WindowId) {
    let mut editor = editor();
    let text = editor.window().id();
    let right = editor.split_window(Way::Across, false).unwrap();
    editor.select_window(right);
    let page = editor.add_page_buffer("*web: example.com*");
    editor.show(page);
    (editor, text)
}

/// The chips over the page after a frame at `at`, and whether another frame is due.
fn chips(editor: &Editor, cells: &mut Cells, at: Instant) -> ([Option<Lift>; 2], bool) {
    let (drawn, more) = frame(editor, cells, (at, true));
    assert!(drawn.is_empty(), "no toast of the frame's own: {drawn:?}");
    (cells.leaving.chips(), more)
}

#[test]
fn a_chip_over_a_page_opens_and_fades_as_a_toast_does() {
    let ((mut editor, _), mut cells, start) = (page(), Cells::default(), Instant::now());
    assert_eq!(chips(&editor, &mut cells, start), ([None; 2], false));
    let at = start + ms(500);
    editor.message("Copied the page's address");
    let ([message, tell], more) = chips(&editor, &mut cells, at);
    let first = message.expect("the message's");
    assert!(more && tell.is_none());
    assert!(first.opacity > 0.0 && first.opacity < 0.5 && first.down > 0.0);
    let there = chips(&editor, &mut cells, at + ms(120));
    assert_eq!(there, ([Some(Lift::NONE), None], false));
    drop(editor.keep_echo());
    let ([message, _], more) = chips(&editor, &mut cells, at + ms(500));
    let fading = message.expect("it fades");
    assert!(more && fading.opacity > 0.8 && fading.opacity < 1.0 && fading.down == 0.0);
    let gone = chips(&editor, &mut cells, at + ms(600));
    assert_eq!(gone, ([None; 2], false));
}

#[test]
fn a_page_s_tell_fades_while_a_message_opens_over_it() {
    let ((mut editor, _), mut cells, start) = (page(), Cells::default(), Instant::now());
    editor.echo_as_tell("Hint: AB");
    chips(&editor, &mut cells, start);
    let shown = chips(&editor, &mut cells, start + ms(500));
    assert_eq!(shown, ([None, Some(Lift::NONE)], false));
    editor.message("No such hint");
    let ([message, tell], more) = chips(&editor, &mut cells, start + ms(1000));
    assert!(more && message.unwrap().opacity < 0.5 && tell.unwrap().opacity > 0.8);
}

#[test]
fn a_chip_does_not_fade_once_its_page_is_not_selected_or_the_frame_changed_size() {
    for resize in [false, true] {
        let ((mut editor, text), mut cells, start) = (page(), Cells::default(), Instant::now());
        editor.message("Copied");
        chips(&editor, &mut cells, start);
        chips(&editor, &mut cells, start + ms(500));
        drop(editor.keep_echo());
        assert!(chips(&editor, &mut cells, start + ms(1000)).0[0].is_some());
        if resize {
            editor.set_frame_size(FrameSize {
                rows: 30,
                columns: 90,
            });
        } else {
            editor.select_window(text);
        }
        let gone = chips(&editor, &mut cells, start + ms(1020));
        assert_eq!(gone, ([None; 2], false));
    }
}

/// The next frame of a motion never comes for a window that shows none.
#[test]
fn a_frame_not_presented_leaves_no_chip_half_there() {
    let ((mut editor, _), mut cells, start) = (page(), Cells::default(), Instant::now());
    editor.message("Copied");
    chips(&editor, &mut cells, start);
    cells.leaving.settle();
    assert_eq!(cells.leaving.chips(), [Some(Lift::NONE), None]);
    chips(&editor, &mut cells, start + ms(500));
    drop(editor.keep_echo());
    assert!(chips(&editor, &mut cells, start + ms(1000)).0[0].is_some());
    cells.leaving.settle();
    assert_eq!(cells.leaving.chips(), [None; 2]);
}

#[test]
fn with_motion_off_a_chip_shows_and_goes_at_once() {
    let ((mut editor, _), mut cells, start) = (page(), Cells::default(), Instant::now());
    editor.message("Copied");
    frame(&editor, &mut cells, (start, false));
    assert_eq!(cells.leaving.chips(), [Some(Lift::NONE), None]);
    drop(editor.keep_echo());
    let (_, more) = frame(&editor, &mut cells, (start + ms(500), false));
    assert_eq!((cells.leaving.chips(), more), ([None; 2], false));
}
