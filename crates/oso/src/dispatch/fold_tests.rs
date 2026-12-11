//! Scenario tests of commands on a folded buffer (ADR 0229): those that read buffer lines go
//! where Emacs's go, by the buffer's lines, folds or not; a jump into a fold shows it for
//! good; isearch and query-replace show the folds over their match for now, as Emacs's do
//! (Emacs 32, `emacs -Q --batch`, synthetic text). The `fold-org-*` probes of
//! `emacs_probes/probes.txt` replay Emacs's own results for these in Org (ADR 0273).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::Buffer;
use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
use oso_core::editor::Editor;
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send};

fn on(text: &str) -> (Dispatcher, Editor) {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_view_size(ViewSize::new(10, 60));
    (Dispatcher::new(), editor)
}

fn fold(editor: &mut Editor, range: std::ops::Range<usize>) {
    let id = editor.window().buffer();
    assert!(editor.fold(id, range, " ▼"));
}

/// The outermost folds of the buffer in the tiled window, under any prompt's float, as
/// `(start, end)`.
fn folds(editor: &Editor) -> Vec<(usize, usize)> {
    let buffer = editor.buffer(editor.tiled().0.buffer()).unwrap();
    let len = buffer.text().len();
    buffer
        .display()
        .folds_in(0..len)
        .map(|fold| (fold.range.start, fold.range.end))
        .collect()
}

const NONE: [(usize, usize); 0] = [];

fn text(editor: &Editor) -> String {
    editor
        .buffer(editor.window().buffer())
        .unwrap()
        .text()
        .to_string()
}

#[test]
fn goto_line_counts_the_lines_a_fold_hides() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\nb\n");
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "M-g g 4 RET");
    assert_eq!(cursors(&editor), ["* A\nbody1\nbody2\n".len()]);
    send(&mut d, &mut editor, "M-g g 5 RET");
    assert_eq!(cursors(&editor), ["* A\nbody1\nbody2\n* B\n".len()]);
}

#[test]
fn m_g_n_goes_to_a_diagnostic_past_a_fold() {
    let text = "* A\nbody1\nbody2\n* B err\n";
    let (mut d, mut editor) = on(text);
    let id = editor.window().buffer();
    let at = text.find("err").unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_followed(true);
    buffer.set_server(Some(oso_core::buffer::ServerMark::Ready));
    let new = New {
        range: at..at + 3,
        severity: Severity::Error,
        tags: Tags::default(),
        source: "",
        code: "",
        message: "m",
    };
    let revision = buffer.revision();
    assert!(buffer.take_diagnostics(revision, Diagnostics::new("fake", [new], text.len())));
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "M-g n");
    assert_eq!(cursors(&editor), [at]);
}

/// From text after a fold, on its heading's row, paragraphs are found by buffer lines, as
/// they are with no fold.
#[test]
fn paragraphs_are_of_buffer_lines_under_a_fold() {
    let text = "p\n\n* A\nbody\nmore\n\nq\n";
    let from = text.find("re\n").unwrap();
    let ends = |folded: bool| {
        let (mut d, mut editor) = on(text);
        if folded {
            fold(&mut editor, 5..from);
        }
        let mut out = Vec::new();
        for keys in ["M-{", "M-}"] {
            editor.current_mut().0.selections = SelectionSet::new(from);
            send(&mut d, &mut editor, keys);
            out.extend(cursors(&editor));
        }
        out
    };
    assert_eq!(ends(true), ends(false));
}

#[test]
fn goto_line_into_a_fold_shows_it_for_good() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\nb\n");
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "M-g g 2 RET");
    assert_eq!(cursors(&editor), [4]);
    assert_eq!(folds(&editor), NONE);
    send(&mut d, &mut editor, "C-f");
    assert_eq!(folds(&editor), NONE, "for good");
}

#[test]
fn consult_goto_line_into_a_fold_shows_it_on_ret_and_not_while_it_reads() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\nb\n");
    fold(&mut editor, 3..15);
    let folded = folds(&editor);
    send(&mut d, &mut editor, "M-g M-g 2");
    assert_eq!(
        folds(&editor),
        folded,
        "the preview changes nothing (ADR 0233)"
    );
    send(&mut d, &mut editor, "RET");
    assert_eq!(cursors(&editor), [4]);
    assert_eq!(folds(&editor), NONE);
}

#[test]
fn a_jump_into_nested_folds_shows_every_one_over_it() {
    let (mut d, mut editor) = on("* A\nbody1\n** B\nbody2\n* C\n");
    fold(&mut editor, 14..20);
    fold(&mut editor, 3..20);
    send(&mut d, &mut editor, "M-g g 4 RET");
    assert_eq!(cursors(&editor), [15]);
    assert_eq!(folds(&editor), NONE);
}

#[test]
fn a_mark_inside_a_fold_shows_nothing() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\n");
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "C-f C-f C-f C-f C-f C-SPC M-<");
    fold(&mut editor, 3..15);
    send(&mut d, &mut editor, "C-l");
    assert_eq!(folds(&editor), [(3, 15)]);
}

/// A fold made over a cursor takes it to the fold's end, as Emacs's point adjustment does
/// for point that did not move, so the next command does not show it.
#[test]
fn a_fold_over_a_cursor_takes_it_to_the_folds_end() {
    let (mut d, mut editor) = on("* A\nbody1\nbody2\n* B\n");
    editor.current_mut().0.selections = SelectionSet::new(6);
    fold(&mut editor, 3..15);
    assert_eq!(cursors(&editor), [15]);
    send(&mut d, &mut editor, "C-l");
    assert_eq!(folds(&editor), [(3, 15)]);
}

// Each match inside its fold, off its edges.
const TWO: &str = "* A\nx tgt z\n* B\ny tgt z\n* C\n";

fn two_folded() -> (Dispatcher, Editor) {
    let (d, mut editor) = on(TWO);
    fold(&mut editor, 3..11);
    fold(&mut editor, 15..23);
    editor.current_mut().0.selections = SelectionSet::new(0);
    (d, editor)
}

/// As Emacs's isearch with `search-invisible` `open`: the fold over the match shows while
/// it is current, closes when the search moves on, and the one with point stays at `RET`.
#[test]
fn isearch_shows_the_fold_over_its_match_while_it_is_current() {
    let (mut d, mut editor) = two_folded();
    send(&mut d, &mut editor, "C-s t g t");
    assert_eq!(cursors(&editor), [9]);
    assert_eq!(folds(&editor), [(15, 23)]);
    send(&mut d, &mut editor, "C-s");
    assert_eq!(cursors(&editor), [21]);
    assert_eq!(folds(&editor), [(3, 11)]);
    send(&mut d, &mut editor, "RET");
    assert_eq!(folds(&editor), [(3, 11)]);
    send(&mut d, &mut editor, "C-f");
    assert_eq!(folds(&editor), [(3, 11)], "for good");
}

#[test]
fn quitting_isearch_folds_again_and_goes_back() {
    let (mut d, mut editor) = two_folded();
    send(&mut d, &mut editor, "C-s t g t C-s C-g");
    assert_eq!(cursors(&editor), [0]);
    assert_eq!(folds(&editor), [(3, 11), (15, 23)]);
}

#[test]
fn deleting_back_to_an_earlier_match_shows_its_fold_again() {
    let (mut d, mut editor) = two_folded();
    send(&mut d, &mut editor, "C-s t g t C-s DEL");
    assert_eq!(cursors(&editor), [9]);
    assert_eq!(folds(&editor), [(15, 23)]);
}

/// Point at a fold's very end holds it, as Emacs's `isearch-open-necessary-overlays` counts.
#[test]
fn a_match_ending_at_a_folds_end_keeps_it_shown() {
    let (mut d, mut editor) = on("* A\nbody\n* B\n");
    fold(&mut editor, 3..8);
    send(&mut d, &mut editor, "C-s b o d y RET");
    assert_eq!(cursors(&editor), [8]);
    assert_eq!(folds(&editor), NONE);
}

#[test]
fn isearch_shows_nested_folds_and_keeps_them() {
    let (mut d, mut editor) = on("* A\nbody1\n** B\nbody2 tgt\n* C\n");
    fold(&mut editor, 14..24);
    fold(&mut editor, 3..24);
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "C-s t g t");
    assert_eq!(folds(&editor), NONE);
    send(&mut d, &mut editor, "RET");
    assert_eq!(folds(&editor), NONE);
}

#[test]
fn isearch_closes_nested_folds_in_their_nesting() {
    let (mut d, mut editor) = on("* A\nbody1\n** B\nbody2 tgt\n* C\n");
    fold(&mut editor, 14..24);
    fold(&mut editor, 3..24);
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "C-s t g t C-g");
    assert_eq!(folds(&editor), [(3, 24)]);
    send(&mut d, &mut editor, "M-g g 2 RET");
    assert_eq!(folds(&editor), [(14, 24)], "the inner one stays inside");
}

/// query-replace shows each match's fold while it asks; `C-g` keeps point and its fold, as
/// Emacs's does, and the fold whose match it replaced folds again around the new text.
#[test]
fn query_replace_shows_each_matchs_fold_and_c_g_keeps_points() {
    let (mut d, mut editor) = two_folded();
    send(&mut d, &mut editor, "M-% t g t RET X RET");
    assert_eq!(folds(&editor), [(15, 23)]);
    send(&mut d, &mut editor, "y");
    assert_eq!(text(&editor), "* A\nx X z\n* B\ny tgt z\n* C\n");
    assert_eq!(folds(&editor), [(3, 9)]);
    send(&mut d, &mut editor, "C-g");
    assert_eq!(cursors(&editor), [19]);
    assert_eq!(folds(&editor), [(3, 9)]);
}

/// A replacement that takes all of a fold's text leaves nothing to fold, as the emptied
/// overlay in Emacs hides nothing.
#[test]
fn a_fold_query_replace_empties_folds_nothing_again() {
    let (mut d, mut editor) = on("head\nAAA\nmid\nAAA\nend\n");
    fold(&mut editor, 5..8);
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "M-% A A A RET RET");
    send(&mut d, &mut editor, "y C-g");
    assert_eq!(text(&editor), "head\n\nmid\nAAA\nend\n");
    assert_eq!(folds(&editor), NONE);
}

/// `mc/edit-lines` steps with `next-logical-line`, which goes over the lines a fold hides
/// (Emacs 32, `emacs -Q --batch`): cursors on lines 1, 2, 5 and 6.
#[test]
fn edit_lines_puts_no_cursor_on_a_hidden_line() {
    let text = "l1 aaaa\nl2 bbbb\nl3 hidden\nl4 hidden\nl5 cccc\nl6 dddd\n";
    let (mut d, mut editor) = on(text);
    fold(&mut editor, 15..34);
    editor.current_mut().0.selections = SelectionSet::new(3);
    send(&mut d, &mut editor, "C-SPC M-g g 6 RET C-f C-f C-f C-x SPC");
    assert_eq!(cursors(&editor), [3, 11, 39, 47]);
    assert_eq!(folds(&editor), [(15, 34)]);
}

/// query-replace replaces as Emacs's `replace-match`: a fold whose whole text it replaced
/// folds again over the new text when the session moves on (Emacs 32, `emacs -Q --batch`).
#[test]
fn query_replace_of_a_folds_whole_text_folds_the_new_text_again() {
    let (mut d, mut editor) = on("head\nAAA\nmid\nAAA\nend\n");
    fold(&mut editor, 5..8);
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "M-% A A A RET Q RET y C-g");
    assert_eq!(text(&editor), "head\nQ\nmid\nAAA\nend\n");
    assert_eq!(folds(&editor), [(5, 6)]);
}

#[test]
fn replacing_all_at_once_folds_the_new_text_again() {
    let (mut d, mut editor) = on("head\nAAA\nmid\nAAA\nend\n");
    fold(&mut editor, 5..8);
    editor.current_mut().0.selections = SelectionSet::new(0);
    send(&mut d, &mut editor, "M-% A A A RET Q RET !");
    assert_eq!(text(&editor), "head\nQ\nmid\nQ\nend\n");
    assert_eq!(folds(&editor), [(5, 6)]);
}
