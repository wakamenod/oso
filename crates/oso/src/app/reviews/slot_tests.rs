//! The review layout (ADR 0160): entered and restored exactly, the slot each jump replaces,
//! found again after the person rearranged the windows, its width beside the browser area
//! (ADR 0234), the key's choices, a zoom inside it,
//! a layout a restart carried, and a property that whatever is done inside it, restoring gives
//! back the tree from before. The session `review-ask` shows below what the slot shows (ADR
//! 0169) is tested in `ask`, a review shown over another's two panes in `panes`.
//!
//! Must not depend on: the app's threads, git or files; these work on an editor made here.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, ReviewId};
use oso_core::frame::{FrameSize, Tiling, Way};
use oso_core::selection::SelectionSet;
use oso_core::window::WindowId;
use proptest::prelude::*;

use super::{
    Key, Shown, back, carried, continue_open, enter, in_slot, jump_slot, press, restore,
    show_asked, show_in_slot, show_laid,
};
use crate::sessions::spaces::kept::{self, Kept};

/// Where a jump's source goes, as `review_jumped` chooses: the slot, else step 3's rule.
fn jump_window(editor: &mut Editor, kept: &mut [Kept], review: ReviewId) -> Result<(), String> {
    if jump_slot(editor, kept) {
        return Ok(());
    }
    super::super::visit::select_source_window(editor, review)
}

/// An editor of a project's file, 120 columns wide, with a second file and a review open.
fn editor() -> (Editor, ReviewId, BufferId, BufferId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let file = editor.tiled().0.buffer();
    // Judged as a load judges it: a file not judged yet may hold secrets.
    let path = std::path::PathBuf::from("/home/me/src/oso/a.rs");
    (editor.buffer_mut(file).unwrap()).judge_secret(Some(std::slice::from_ref(&path)));
    let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let other = editor.add_buffer(Buffer::from_text("b.rs", &text));
    let (review, _) = editor.add_review(project, "*review: uncommitted oso*".into());
    (editor, review, file, other)
}

/// Every tiled window of the tree in its order, with what it shows and its primary cursor.
fn windows(editor: &Editor) -> Vec<(WindowId, BufferId, usize)> {
    let side = editor.side_window();
    (editor.frame().windows().iter())
        .filter(|(id, _)| Some(*id) != side)
        .map(|(id, _)| {
            let window = editor.window_by_id(*id).unwrap();
            (*id, window.buffer(), window.selections.primary().cursor)
        })
        .collect()
}

/// What the frame looks like: its windows, their tree and which one is selected.
fn look(editor: &Editor) -> (Vec<(WindowId, BufferId, usize)>, Tiling, WindowId) {
    (windows(editor), editor.tiling(), editor.window().id())
}

/// The columns window `id` takes, its divider's too.
fn columns(editor: &Editor, id: WindowId) -> usize {
    let (_, regions) = (editor.frame().windows().iter())
        .find(|(window, _)| *window == id)
        .unwrap();
    regions.header.columns + regions.divider.map_or(0, |divider| divider.columns)
}

/// The rows window `id` takes, its modeline's too.
fn rows(editor: &Editor, id: WindowId) -> usize {
    let (_, regions) = (editor.frame().windows().iter())
        .find(|(window, _)| *window == id)
        .unwrap();
    regions.text.rows + regions.header.rows
}

/// A buffer standing for a session's terminal.
fn terminal(editor: &mut Editor, name: &str) -> BufferId {
    editor.add_buffer(Buffer::from_text(name, "> "))
}

/// Two windows side by side, the second showing `other` at its line 30, the first selected.
fn two_windows(editor: &mut Editor, other: BufferId) {
    let second = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(second, other);
    let at = editor.buffer(other).unwrap().text().line_start(30);
    editor.restore_positions_in(
        second,
        SelectionSet::new(at),
        editor.window_by_id(second).unwrap().scroll(),
    );
}

/// A root every absolute path lies under, so that the slot may show any file unasked.
fn anywhere() -> Option<&'static std::path::Path> {
    Some(std::path::Path::new("/"))
}

#[test]
fn the_layout_shows_the_review_beside_the_slot_and_restores_the_windows_exactly() {
    let (mut editor, review, file, other) = editor();
    two_windows(&mut editor, other);
    let before = look(&editor);
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let shown = windows(&editor);
    assert_eq!(shown.len(), 2, "the review and the slot");
    assert_eq!(Some(shown[0].1), editor.review_buffer(review));
    assert_eq!(shown[1].1, file, "the slot shows what the window showed");
    assert_eq!(editor.window().id(), shown[0].0, "the review is selected");
    assert_eq!(
        columns(&editor, shown[1].0),
        48,
        "two fifths of 120 columns"
    );
    assert!(kept::review_in_frame(&kept));
    let old = restore(&mut editor, &mut kept).unwrap();
    assert_eq!(old.len(), 1, "the layout's tree is given back to be freed");
    assert_eq!(look(&editor), before);
    assert!(kept.is_empty());
}

#[test]
fn the_slot_shows_unasked_no_file_but_one_of_the_review_s_source() {
    use std::path::Path;
    let (mut editor, review, file, _) = editor();
    let messages = editor.messages_buffer();
    let slot_shows = |editor: &mut Editor, files: Option<&Path>| {
        let mut kept = Vec::new();
        assert!(enter(editor, &mut kept, review, files));
        let shown = windows(editor)[1].1;
        let laid = kept::review(&kept).unwrap();
        assert_eq!(laid.files.as_deref(), files, "kept for a slot made again");
        drop(restore(editor, &mut kept).unwrap());
        shown
    };
    // A review of this root's work tree: its file.
    let root = Path::new("/home/me/src/oso");
    assert_eq!(slot_shows(&mut editor, Some(root)), file);
    // A review of another checkout: not this one's file, nor one whose root merely starts
    // with the same words.
    let other = Path::new("/home/me/src/oso-worktree");
    assert_eq!(slot_shows(&mut editor, Some(other)), messages);
    assert_eq!(
        slot_shows(&mut editor, Some(Path::new("/home/me/src/os"))),
        messages
    );
    // A review of a commit or the index: no file at all.
    assert_eq!(slot_shows(&mut editor, None), messages);
    // A buffer of no file is shown as before.
    let notes = editor.add_buffer(Buffer::from_text("*notes*", "notes\n"));
    editor.show(notes);
    assert_eq!(slot_shows(&mut editor, None), notes);
}

#[test]
fn a_layout_made_again_shows_no_file_but_one_of_the_review_s_source() {
    use std::path::Path;
    let (mut editor, review, file, _) = editor();
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, None));
    // The person shows the project's file in the review's window: once no window shows the
    // review, the way back lays it out again, and the slot shows no file of a commit's review.
    editor.show(file);
    let shown = windows(&editor);
    assert!(
        shown
            .iter()
            .all(|(_, buffer, _)| Some(*buffer) != editor.review_buffer(review))
    );
    drop(back(&mut editor, &mut kept).unwrap());
    let shown = windows(&editor);
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[1].1, editor.messages_buffer());
    drop(restore(&mut editor, &mut kept).unwrap());
    // Of a review of this root's work tree, the file shown is taken.
    let mut kept = Vec::new();
    assert!(enter(
        &mut editor,
        &mut kept,
        review,
        Some(Path::new("/home/me/src/oso"))
    ));
    editor.show(file);
    drop(back(&mut editor, &mut kept).unwrap());
    assert_eq!(windows(&editor)[1].1, file);
}

#[test]
fn each_jump_replaces_the_slot_s_buffer_and_the_way_back_lands_where_it_was_asked() {
    let (mut editor, review, _, other) = editor();
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let [(left, ..), (slot, ..)] = windows(&editor)[..] else {
        panic!("two windows");
    };
    jump_window(&mut editor, &mut kept, review).unwrap();
    assert_eq!(editor.window().id(), slot);
    assert!(in_slot(&editor, &kept));
    editor.show(other);
    assert_eq!(back(&mut editor, &mut kept).unwrap().map(|_| ()), None);
    assert_eq!(editor.window().id(), left);
    // A side, then the message: still two windows, the slot taking each.
    jump_window(&mut editor, &mut kept, review).unwrap();
    assert_eq!(editor.window().id(), slot);
    editor.select_window(left);
    let message = editor.add_buffer(Buffer::from_text("*review message*", "x"));
    assert!(show_in_slot(&mut editor, &mut kept, message, true));
    assert_eq!(editor.window().id(), slot);
    assert_eq!(windows(&editor).len(), 2);
    assert_eq!(windows(&editor)[1].1, message);
    back(&mut editor, &mut kept).unwrap();
    assert_eq!(editor.window().id(), left);
}

#[test]
fn a_slot_deleted_or_moved_by_hand_is_found_or_made_again_at_the_review_s_right() {
    let (mut editor, review, _, _) = editor();
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let [(left, ..), (slot, ..)] = windows(&editor)[..] else {
        panic!("two windows");
    };
    // Split by hand: the slot keeps its name, and the jump goes there.
    editor.select_window(slot);
    let below = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(left);
    jump_window(&mut editor, &mut kept, review).unwrap();
    assert_eq!(editor.window().id(), slot);
    // Deleted: made again at the review's right, two fifths wide.
    editor.delete_window().unwrap();
    editor.select_window(below);
    editor.delete_window().unwrap();
    assert_eq!(windows(&editor).len(), 1);
    jump_window(&mut editor, &mut kept, review).unwrap();
    let shown = windows(&editor);
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].0, left);
    assert_eq!(editor.window().id(), shown[1].0);
    assert_eq!(columns(&editor, shown[1].0), 48);
    // Outside the layout, a jump goes as before: another window, else one split below.
    let mut none = Vec::new();
    editor.select_window(left);
    jump_window(&mut editor, &mut none, review).unwrap();
    assert_eq!(editor.window().id(), shown[1].0);
}

/// A page shown in the browser area at the right of a frame 200 columns wide, which takes 80
/// of them and leaves the tree 120, as the frame of 120 columns the other tests lay out
/// (ADR 0234). Returns the area's window.
fn page_at_the_right(editor: &mut Editor) -> WindowId {
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 200,
    });
    let page = editor.add_page_buffer("*web: a*");
    let window = editor.place_page(page).expect("a page").window();
    assert_eq!(columns(editor, window), 80);
    window
}

/// The tree's windows in its order, those of the browser area left out.
fn tree_windows(editor: &Editor) -> Vec<WindowId> {
    (windows(editor).into_iter())
        .map(|(id, ..)| id)
        .filter(|id| !editor.in_area(*id))
        .collect()
}

#[test]
fn beside_the_browser_area_the_slot_is_two_fifths_of_the_tree_s_row_and_the_files_pane_stays() {
    let (mut editor, review, _, _) = editor();
    let area = page_at_the_right(&mut editor);
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let [left, slot] = tree_windows(&editor)[..] else {
        panic!("the review and the slot");
    };
    assert_eq!(windows(&editor).last().unwrap().0, area, "never the slot");
    assert_eq!(kept::review(&kept).unwrap().slot, Some(slot));
    // Two fifths of the tree's 120 columns, not of the 200 the area's are counted in.
    assert_eq!((columns(&editor, left), columns(&editor, slot)), (72, 48));
    assert_eq!(columns(&editor, area), 80, "the area keeps its columns");
    assert_eq!(super::windows::slot_share(&editor, slot), Some(400));
    // The files pane at the review's left, and the slot deleted: the jump makes the slot
    // again at the tree's two fifths, taking from the review, the files pane left as it is.
    let files = editor.show_review_files(review, left).unwrap();
    let pane = columns(&editor, files);
    editor.select_window(slot);
    editor.delete_window().unwrap();
    editor.select_window(left);
    jump_window(&mut editor, &mut kept, review).unwrap();
    let [first, review_window, made] = tree_windows(&editor)[..] else {
        panic!("the files pane, the review and the slot");
    };
    assert_eq!((first, review_window), (files, left));
    assert_eq!(editor.window().id(), made);
    assert_eq!(columns(&editor, made), 48);
    assert_eq!(columns(&editor, files), pane);
    assert_eq!(columns(&editor, left), 72 - pane);
    assert_eq!(columns(&editor, area), 80);
}

#[test]
fn the_key_opens_the_menu_continues_goes_back_and_restores() {
    let (mut editor, review, _, other) = editor();
    let mut kept = Vec::new();
    assert_eq!(press(&mut editor, &mut kept, true).0, Key::Menu, "C-u");
    let before = look(&editor);
    // No layout in front: the review left last is continued (ADR 0184), which the host knows.
    assert_eq!(press(&mut editor, &mut kept, false).0, Key::Continue);
    assert_eq!(look(&editor), before, "the host continues, not the press");
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let left = editor.window().id();
    jump_window(&mut editor, &mut kept, review).unwrap();
    editor.show(other);
    assert_eq!(press(&mut editor, &mut kept, false).0, Key::Back);
    assert_eq!(editor.window().id(), left);
    assert_eq!(
        press(&mut editor, &mut kept, true).0,
        Key::Menu,
        "C-u in the layout"
    );
    assert_eq!(press(&mut editor, &mut kept, false).0, Key::Restored);
    assert_eq!(look(&editor), before);
    // The layout's review closed while it could not restore: the key restores.
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let project = editor.reviews().next().unwrap().1;
    editor.add_review(project, "*review: staged oso*".into());
    editor.remove_review(review);
    assert_eq!(press(&mut editor, &mut kept, false).0, Key::Restored);
    assert_eq!(look(&editor).1, before.1);
    let (other, _) = editor.reviews().next().unwrap();
    editor.remove_review(other);
    // No review open: a saved one may be continued, else the host opens the menu.
    assert_eq!(
        press(&mut editor, &mut kept, false).0,
        Key::Continue,
        "no review open"
    );
}

#[test]
fn a_review_continued_from_memory_is_laid_out_again_or_only_selected_where_it_was() {
    let (mut editor, review, _, other) = editor();
    let mut kept = Vec::new();
    let before = look(&editor);
    // After `q`'s restore, the review comes back in a layout made for it (ADR 0184).
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    restore(&mut editor, &mut kept).unwrap();
    assert_eq!(look(&editor), before);
    let (shown, old) = continue_open(&mut editor, &mut kept, review, anywhere());
    assert_eq!((shown, old.len()), (Shown::Laid, 0));
    assert_eq!(kept::review(&kept).unwrap().review, review);
    let left = editor.window().id();
    // Its layout in front, from the slot: only selected again, the slot left as it was.
    jump_window(&mut editor, &mut kept, review).unwrap();
    editor.show(other);
    let slot = editor.window().id();
    let (shown, _) = continue_open(&mut editor, &mut kept, review, anywhere());
    assert_eq!(shown, Shown::Selected);
    assert_eq!(editor.window().id(), left);
    assert_eq!(editor.window_by_id(slot).unwrap().buffer(), other);
    // Zoomed inside its layout: out of the zoom first.
    editor.select_window(slot);
    kept::zoom(&mut editor, &mut kept).unwrap();
    let (shown, old) = continue_open(&mut editor, &mut kept, review, anywhere());
    assert_eq!((shown, old.len()), (Shown::Selected, 1));
    assert!(kept::review_in_frame(&kept));
    // Beneath a prompt, nothing changes.
    restore(&mut editor, &mut kept).unwrap();
    editor
        .open_prompt("Say: ", oso_core::minibuffer::Kind::Text { history: None })
        .unwrap();
    let (shown, _) = continue_open(&mut editor, &mut kept, review, anywhere());
    assert_eq!(shown, Shown::Not);
    assert!(kept.is_empty());
}

#[test]
fn opening_another_review_in_the_layout_shows_it_at_the_left_even_from_the_slot() {
    let (mut editor, review, _, _) = editor();
    let project = editor.reviews().next().unwrap().1;
    let (second, buffer) = editor.add_review(project, "*review: staged oso*".into());
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let [(left, ..), (slot, ..)] = windows(&editor)[..] else {
        panic!("two windows");
    };
    editor.select_window(slot);
    assert!(show_laid(&mut editor, &mut kept, second, anywhere()).0);
    assert_eq!(editor.window().id(), left);
    assert_eq!(editor.window().buffer(), buffer);
    assert_eq!(kept::review(&kept).unwrap().review, second);
    assert_eq!(
        windows(&editor).len(),
        2,
        "the tree from before is kept, not taken again"
    );
    assert!(matches!(&kept[..], [Kept::Review(_)]));
}

#[test]
fn a_zoom_inside_the_layout_nests_and_the_restore_drops_it() {
    let (mut editor, review, _, other) = editor();
    two_windows(&mut editor, other);
    let before = look(&editor);
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    let left = editor.window().id();
    jump_window(&mut editor, &mut kept, review).unwrap();
    kept::zoom(&mut editor, &mut kept).unwrap();
    assert!(!kept::review_in_frame(&kept));
    // From the zoomed slot, the key zooms out and goes back to the review, giving the zoomed
    // tree back to be freed off the UI thread.
    let (key, old) = press(&mut editor, &mut kept, false);
    assert_eq!((key, old.len()), (Key::Back, 1));
    assert_eq!(editor.window().id(), left);
    assert!(kept::review_in_frame(&kept));
    // Zoomed on the review, the key restores the windows from before, the zoom dropped.
    // The layout's tree, kept by the zoom, and the zoomed tree both go to be freed.
    kept::zoom(&mut editor, &mut kept).unwrap();
    let (key, old) = press(&mut editor, &mut kept, false);
    assert_eq!((key, old.len()), (Key::Restored, 2));
    assert_eq!(look(&editor), before);
    assert!(kept.is_empty());
}

#[test]
fn a_layout_a_restart_carried_restores_to_the_review_s_window_burying_the_review() {
    let (mut editor, review, file, _) = editor();
    let buffer = editor.review_buffer(review).unwrap();
    let left = editor.tiled().0.id();
    editor.show_in(left, buffer);
    let slot = editor.split_window(Way::Across, false).unwrap();
    editor.show_in(slot, file);
    let mut kept = Vec::new();
    carried(&editor, &mut kept, review, left, slot, (None, None), None);
    assert!(kept::review_in_frame(&kept));
    jump_window(&mut editor, &mut kept, review).unwrap();
    assert_eq!(editor.window().id(), slot);
    editor.select_window(left);
    assert!(restore(&mut editor, &mut kept).unwrap().is_empty());
    let shown = windows(&editor);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, left);
    assert_eq!(shown[0].1, file, "what it showed behind the review");
    // A second carried layout is not taken over the first.
    let mut held = Vec::new();
    carried(&editor, &mut held, review, left, slot, (None, None), None);
    assert!(held.is_empty(), "the slot is gone");
}

/// What the person may do with the windows inside the layout.
#[derive(Clone, Debug)]
enum Act {
    Split(Way),
    Delete,
    Other,
    Show(bool),
    Jump,
    Back,
    Resize(i8),
    Zoom,
    Ask,
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        Just(Act::Split(Way::Down)),
        Just(Act::Split(Way::Across)),
        Just(Act::Delete),
        Just(Act::Other),
        any::<bool>().prop_map(Act::Show),
        Just(Act::Jump),
        Just(Act::Back),
        (-8i8..8).prop_map(Act::Resize),
        Just(Act::Zoom),
        Just(Act::Ask),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn whatever_is_done_inside_the_layout_restoring_gives_back_the_tree_from_before(
        split in any::<bool>(),
        acts in prop::collection::vec(act(), 0..24),
    ) {
        let (mut editor, review, file, other) = editor();
        if split {
            two_windows(&mut editor, other);
        }
        let before = look(&editor);
        let mut kept = Vec::new();
        prop_assert!(enter(&mut editor, &mut kept, review, anywhere()));
        let buffer = editor.review_buffer(review).unwrap();
        let session = terminal(&mut editor, "*claude: repo*");
        for act in acts {
            match act {
                Act::Split(way) => {
                    let _ = editor.split_window(way, false);
                }
                Act::Delete => {
                    let _ = editor.delete_window();
                }
                Act::Other => editor.other_window(1),
                Act::Show(review_buffer) => {
                    editor.show(if review_buffer { buffer } else { file });
                }
                Act::Jump => {
                    if kept::review_in_frame(&kept) {
                        let _ = jump_window(&mut editor, &mut kept, review);
                    }
                }
                Act::Back => {
                    let _ = back(&mut editor, &mut kept);
                }
                Act::Resize(cells) => {
                    let _ = editor.resize_window(Way::Across, isize::from(cells));
                }
                Act::Zoom => {
                    let _ = kept::zoom(&mut editor, &mut kept);
                }
                Act::Ask => {
                    show_asked(&mut editor, &mut kept, session);
                }
            }
        }
        restore(&mut editor, &mut kept).unwrap();
        prop_assert_eq!(look(&editor), before);
        prop_assert!(kept.is_empty());
    }
}

#[test]
fn the_slot_never_brings_back_a_buffer_that_may_hold_secrets() {
    let (mut editor, review, file, _) = editor();
    let env = editor.add_buffer(Buffer::visiting(std::path::PathBuf::from("/home/me/.env")));
    assert!(editor.buffer(env).unwrap().is_secret());
    // The window showed a.rs, then `.env`, then the review: `.env` is the last it showed.
    editor.show(env);
    editor.show(editor.review_buffer(review).unwrap());
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    assert_eq!(windows(&editor)[1].1, file, "a.rs, not .env");
    // A slot made again by a jump passes over it too.
    let slot = windows(&editor)[1].0;
    editor.select_window(slot);
    editor.delete_window().unwrap();
    let left = windows(&editor)[0].0;
    editor.select_window(left);
    jump_window(&mut editor, &mut kept, review).unwrap();
    assert_ne!(editor.window().buffer(), env);
}

/// ADR 0356, step 7: a library's class is the person's alone, so no review's layout holds it.
#[test]
fn the_slot_never_brings_back_a_library_s_class() {
    let (mut editor, review, file, _) = editor();
    let class = editor.add_side_buffer("A.java (m.jar)", oso_core::buffer::Mode::Java);
    editor.buffer_mut(class).unwrap().withhold_from_agents();
    editor.show(class);
    editor.show(editor.review_buffer(review).unwrap());
    let mut kept = Vec::new();
    assert!(enter(&mut editor, &mut kept, review, anywhere()));
    assert_eq!(windows(&editor)[1].1, file, "a.rs, not the class");
}

#[path = "slot_ask_tests.rs"]
mod ask;

#[path = "slot_panes_tests.rs"]
mod panes;

#[path = "slot_laid_tests.rs"]
mod laid;

#[path = "slot_session_tests.rs"]
mod session;
