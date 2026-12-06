//! Tests of Org's visibility commands over an editor's buffer: which folds each makes, keeps
//! and shows, what it says, the state a repeat reads, and the outline asked of the host for a
//! large buffer. Which text each state hides is in `org::visibility`'s tests, against Emacs.
//!
//! Must not depend on: the host or a window system.

use std::ops::Range;

use super::*;
use crate::buffer::{Buffer, Mode, Replacement};
use crate::editor::ReloadOutcome;

/// `* A` with a drawer, a body and `** A1`, then `* B` with a block.
const TEXT: &str = "* A\n:LOG:\nl\n:END:\nbody\n** A1\nx\n* B\n#+begin_src\nc\n#+end_src\n";

fn at(needle: &str) -> usize {
    TEXT.find(needle).unwrap()
}

fn editor(text: &str) -> Editor {
    let mut buffer = Buffer::from_text("notes.org", text);
    assert!(buffer.set_mode(Mode::Org));
    Editor::with_buffer(buffer)
}

fn go(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections.update(|selection| {
        selection.move_to(offset);
        Ok::<(), ()>(())
    });
}

fn cursor(editor: &Editor) -> usize {
    editor.current().0.selections.primary().cursor
}

fn folds(editor: &Editor) -> Vec<Range<usize>> {
    let mut folds = editor.current().1.display().every_fold();
    folds.sort_by_key(|fold| (fold.start, fold.end));
    folds
}

fn run(
    editor: &mut Editor,
    command: OrgCommand,
    prefix: Option<OrgPrefix>,
    repeated: bool,
) -> OrgDone {
    editor
        .org_visibility(OrgCall {
            command,
            prefix,
            repeated,
        })
        .expect("the command runs")
}

fn tab(editor: &mut Editor, repeated: bool) -> OrgDone {
    run(editor, OrgCommand::Cycle, None, repeated)
}

fn said(editor: &Editor) -> &str {
    editor.echo_text()
}

/// A list of one fold.
fn one(fold: Range<usize>) -> Vec<Range<usize>> {
    vec![fold]
}

fn drawer() -> Range<usize> {
    at(":LOG:") + 5..at(":END:") + 5
}

fn block() -> Range<usize> {
    at("#+begin_src") + 11..at("#+end_src") + 9
}

#[test]
fn tab_on_a_heading_folds_shows_its_children_then_all_of_it_and_keeps_the_drawer() {
    let mut editor = editor(TEXT);
    let subtree = 3..at("\n* B");
    go(&mut editor, 1);
    assert_eq!(tab(&mut editor, false), OrgDone::Done);
    assert_eq!(folds(&editor), std::slice::from_ref(&subtree));
    assert_eq!(said(&editor), "FOLDED");
    let placeholders: Vec<String> = editor
        .current()
        .1
        .display()
        .folds_in(0..TEXT.len())
        .map(|fold| fold.placeholder.to_owned())
        .collect();
    assert_eq!(placeholders, [" ▼"]);
    tab(&mut editor, true);
    assert_eq!(said(&editor), "CHILDREN");
    // The body and the drawer show, `** A1`'s body hides.
    assert_eq!(folds(&editor), one(at("** A1") + 5..at("\n* B")));
    tab(&mut editor, true);
    assert_eq!(said(&editor), "SUBTREE");
    assert!(folds(&editor).is_empty());
    // A drawer TAB folded stays folded through the cycle.
    go(&mut editor, at(":LOG:"));
    tab(&mut editor, false);
    assert_eq!(folds(&editor), [drawer()]);
    go(&mut editor, 1);
    tab(&mut editor, false);
    tab(&mut editor, true);
    tab(&mut editor, true);
    assert_eq!(said(&editor), "SUBTREE");
    assert_eq!(folds(&editor), [drawer()]);
}

#[test]
fn a_tab_that_follows_another_command_starts_from_what_shows() {
    let mut editor = editor(TEXT);
    go(&mut editor, 1);
    tab(&mut editor, false);
    tab(&mut editor, true);
    assert_eq!(said(&editor), "CHILDREN");
    // Not right after: CHILDREN shows text, so it folds.
    tab(&mut editor, false);
    assert_eq!(said(&editor), "FOLDED");
}

#[test]
fn a_heading_with_nothing_under_it_and_one_with_no_children_say_so() {
    let mut editor = editor("* A\n* B\nbody\n");
    go(&mut editor, 0);
    tab(&mut editor, false);
    assert_eq!(said(&editor), "EMPTY ENTRY");
    assert!(folds(&editor).is_empty());
    go(&mut editor, 4);
    tab(&mut editor, false);
    assert_eq!(said(&editor), "FOLDED");
    tab(&mut editor, true);
    assert_eq!(said(&editor), "SUBTREE (NO CHILDREN)");
}

#[test]
fn tab_on_a_drawer_or_block_line_toggles_it_and_elsewhere_indents() {
    let mut editor = editor(TEXT);
    go(&mut editor, at("#+begin_src") + 3);
    tab(&mut editor, false);
    assert_eq!(folds(&editor), [block()]);
    assert_eq!(cursor(&editor), at("#+begin_src") + 3);
    tab(&mut editor, false);
    assert!(folds(&editor).is_empty());
    // From the closing line: the fold hides the cursor, which goes to the first line's start.
    go(&mut editor, at(":END:") + 2);
    tab(&mut editor, false);
    assert_eq!(folds(&editor), [drawer()]);
    assert_eq!(cursor(&editor), at(":LOG:"));
    go(&mut editor, at("body") + 1);
    assert_eq!(tab(&mut editor, false), OrgDone::Indent);
}

#[test]
fn s_tab_cycles_the_overview_the_contents_and_all_keeping_drawers_and_showing_blocks() {
    let mut editor = editor(TEXT);
    go(&mut editor, at(":LOG:"));
    tab(&mut editor, false);
    go(&mut editor, at("#+begin_src"));
    tab(&mut editor, false);
    go(&mut editor, 0);
    let shifttab = |editor: &mut Editor, repeated| {
        run(editor, OrgCommand::ShiftTab, None, repeated);
    };
    shifttab(&mut editor, false);
    assert_eq!(said(&editor), "OVERVIEW");
    assert_eq!(
        folds(&editor),
        [
            3..at("\n* B"),
            drawer(),
            at("* B") + 3..TEXT.len() - 1,
            block()
        ]
    );
    shifttab(&mut editor, true);
    assert_eq!(said(&editor), "CONTENTS...done");
    shifttab(&mut editor, true);
    assert_eq!(said(&editor), "SHOW ALL");
    assert_eq!(folds(&editor), [drawer()]);
    // After another command, the overview again.
    shifttab(&mut editor, true);
    assert_eq!(said(&editor), "OVERVIEW");
    shifttab(&mut editor, false);
    assert_eq!(said(&editor), "OVERVIEW");
}

#[test]
fn prefixes_choose_levels_the_startup_view_the_global_cycle_or_everything() {
    let mut editor = editor(TEXT);
    run(
        &mut editor,
        OrgCommand::ShiftTab,
        Some(OrgPrefix::Number(1)),
        false,
    );
    assert_eq!(said(&editor), "Content view to level: 1");
    // The global cycle goes on from the overview.
    run(&mut editor, OrgCommand::ShiftTab, None, true);
    assert_eq!(said(&editor), "CONTENTS...done");
    run(
        &mut editor,
        OrgCommand::ShiftTab,
        Some(OrgPrefix::Universal(4)),
        false,
    );
    assert_eq!(
        said(&editor),
        "Startup visibility, plus VISIBILITY properties."
    );
    // The content view, with the drawer folded.
    assert_eq!(
        folds(&editor),
        [
            3..at("** A1") - 1,
            drawer(),
            at("** A1") + 5..at("\n* B"),
            at("* B") + 3..TEXT.len() - 1
        ]
    );
    run(
        &mut editor,
        OrgCommand::Cycle,
        Some(OrgPrefix::Universal(4)),
        false,
    );
    assert_eq!(said(&editor), "OVERVIEW");
    run(
        &mut editor,
        OrgCommand::Cycle,
        Some(OrgPrefix::Universal(16)),
        false,
    );
    assert_eq!(
        said(&editor),
        "Startup visibility, plus VISIBILITY properties"
    );
    run(
        &mut editor,
        OrgCommand::Cycle,
        Some(OrgPrefix::Universal(64)),
        false,
    );
    assert_eq!(said(&editor), "Entire buffer visible, including drawers");
    assert!(folds(&editor).is_empty());
}

#[test]
fn a_number_shows_the_subtree_levels_up_and_says_when_there_is_none() {
    let mut editor = editor(TEXT);
    run(&mut editor, OrgCommand::ShiftTab, None, false);
    go(&mut editor, 0);
    let err = editor.org_visibility(OrgCall {
        command: OrgCommand::Cycle,
        prefix: Some(OrgPrefix::Number(1)),
        repeated: false,
    });
    assert_eq!(err, Err("Already at top level of the outline".into()));
    // From `** A1`'s line, one level up: all of `* A` shows but its drawer's fold.
    run(
        &mut editor,
        OrgCommand::Cycle,
        Some(OrgPrefix::Universal(64)),
        false,
    );
    go(&mut editor, at(":LOG:"));
    tab(&mut editor, false);
    go(&mut editor, 1);
    tab(&mut editor, false);
    tab(&mut editor, true);
    assert_eq!(folds(&editor), [drawer(), at("** A1") + 5..at("\n* B")]);
    go(&mut editor, at("** A1"));
    run(
        &mut editor,
        OrgCommand::Cycle,
        Some(OrgPrefix::Number(1)),
        false,
    );
    assert_eq!(folds(&editor), [drawer()]);
    let mut before = self::editor("text\n* A\n");
    let err = before.org_visibility(OrgCall {
        command: OrgCommand::Cycle,
        prefix: Some(OrgPrefix::Number(1)),
        repeated: false,
    });
    assert_eq!(
        err,
        Err("Before first headline at position 1 in buffer notes.org".into())
    );
}

#[test]
fn an_archived_subtree_stays_folded_unless_forced() {
    let text = "* A :ARCHIVE:\nbody\n** A1\nx\n";
    let mut editor = editor(text);
    go(&mut editor, 0);
    tab(&mut editor, false);
    tab(&mut editor, true);
    assert_eq!(folds(&editor), one(13..text.len() - 1));
    assert_eq!(said(&editor), ARCHIVED);
    run(&mut editor, OrgCommand::ForceArchived, None, false);
    assert_eq!(said(&editor), "CHILDREN");
    assert_eq!(
        folds(&editor),
        one(text.find("** A1").unwrap() + 5..text.len() - 1)
    );
}

#[test]
fn a_large_buffer_asks_the_host_and_asks_again_once_if_its_text_changed() {
    let body = "x".repeat(ORG_OUTLINE_LIMIT);
    let text = format!("* A\n{body}\n");
    let mut editor = editor(&text);
    go(&mut editor, 0);
    assert_eq!(tab(&mut editor, false), OrgDone::Done);
    assert!(folds(&editor).is_empty());
    let mut asked = editor.take_org_outline_requests();
    assert_eq!(asked.len(), 1);
    let request = asked.remove(0);
    let outline = Outline::new(&request.text);
    // The text changes while it is read: asked once more, then given up.
    let id = editor.current().0.buffer();
    // Typing at the end of the text.
    let typed = |editor: &mut Editor| {
        let end = editor.current().1.text().len();
        let edit = [Replacement {
            range: end..end,
            text: "y",
        }];
        editor.apply_edits(id, &edit).unwrap();
    };
    typed(&mut editor);
    assert_eq!(
        editor.org_outline_read(request, &outline),
        Ok(OrgDone::Done)
    );
    let again = editor.take_org_outline_requests().remove(0);
    assert!(again.retried);
    typed(&mut editor);
    assert_eq!(
        editor.org_outline_read(again, &outline),
        Err("The buffer changed while its outline was read".into())
    );
    // Read on unchanged text, it folds.
    go(&mut editor, 2);
    tab(&mut editor, false);
    let request = editor.take_org_outline_requests().remove(0);
    let outline = Outline::new(&request.text);
    editor.org_outline_read(request, &outline).unwrap();
    assert_eq!(said(&editor), "FOLDED");
    assert_eq!(folds(&editor).len(), 1);
}

#[test]
fn a_buffer_that_goes_takes_its_state_and_requests_with_it() {
    let mut editor = editor(TEXT);
    go(&mut editor, 1);
    tab(&mut editor, false);
    let id = editor.current().0.buffer();
    assert!(editor.org_visibilities.states.contains_key(&id));
    editor.add_buffer(Buffer::new("other"));
    editor.kill_buffer(id);
    assert!(!editor.org_visibilities.states.contains_key(&id));
}

/// `* A` with a `:VISIBILITY: children` property and a drawer, `** A1` with a body, then `* B`
/// with a body: `content` shows the headings, `* A`'s property its children's lines.
const OPENED: &str =
    "* A\n:PROPERTIES:\n:VISIBILITY: children\n:END:\nbody\n** A1\nx\n:LOG:\nl\n:END:\n* B\nb\n";

fn opened_at(needle: &str) -> usize {
    OPENED.find(needle).unwrap()
}

#[test]
fn opening_folds_as_org_opens_a_file_over_no_fold_it_had() {
    let mut editor = editor(OPENED);
    let id = editor.current().0.buffer();
    // A fold from before, and a cycle under way: both go.
    go(&mut editor, opened_at("* B"));
    tab(&mut editor, false);
    editor.org_opened(id);
    let properties = opened_at(":PROPERTIES:") + 12..opened_at(":END:") + 5;
    let a1 = opened_at("** A1") + 5..opened_at("\n* B");
    // The drawer in `** A1`'s folded body is folded too.
    let log = opened_at(":LOG:") + 5..opened_at("l\n:END:") + 7;
    let b = opened_at("* B") + 3..OPENED.len() - 1;
    assert_eq!(folds(&editor), [properties, a1, log, b]);
    assert_eq!(said(&editor), "FOLDED", "opening says nothing");
    assert!(editor.org_visibilities.states[&id].subtree.is_none());
    // `#+STARTUP: showeverything` folds nothing.
    let text = format!("#+STARTUP: showeverything\n{OPENED}");
    let mut editor = self::editor(&text);
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    assert!(folds(&editor).is_empty());
    // Another mode is left alone.
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", OPENED));
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    assert!(folds(&editor).is_empty());
}

#[test]
fn a_visibility_property_before_the_first_heading_stops_opening_with_orgs_error() {
    let text = ":PROPERTIES:\n:VISIBILITY: folded\n:END:\n* A\n:LOG:\nl\n:END:\n* B\nb\n";
    let mut editor = editor(text);
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    assert_eq!(
        said(&editor),
        "Before first headline at position 14 in buffer notes.org"
    );
    // The contents view is made, the top drawer folded as it folds it; the drawers under
    // the headings are not, nor is the last line break shown, as Org's last steps do.
    let at = |needle: &str| text.find(needle).unwrap();
    assert_eq!(
        folds(&editor),
        [
            at(":PROPERTIES:") + 12..at(":END:") + 5,
            at("* A") + 3..at("\n* B"),
            at("* B") + 3..text.len()
        ]
    );
    let err = editor.org_visibility(OrgCall {
        command: OrgCommand::Cycle,
        prefix: Some(OrgPrefix::Universal(16)),
        repeated: false,
    });
    assert_eq!(
        err,
        Err("Before first headline at position 14 in buffer notes.org".into())
    );
}

#[test]
fn m_x_org_mode_and_a_revert_fold_as_org_opens_and_a_reload_keeps_the_folds() {
    use crate::display_map::TabWidth;
    use crate::load::decode_all;

    let path = std::path::PathBuf::from("/nowhere/notes.org");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.judge_secret(Some(std::slice::from_ref(&path)));
    buffer.apply_load(decode_all(OPENED.as_bytes(), TabWidth::default()));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.current().0.buffer();
    assert!(editor.set_buffer_mode(id, Mode::Org));
    assert_eq!(folds(&editor).len(), 4);
    let read_again = |editor: &Editor, new: &str| {
        let buffer = editor.buffer(id).unwrap();
        let reloaded = decode_all(new.as_bytes(), TabWidth::default()).compared_with(buffer.text());
        (reloaded, buffer.content_id())
    };
    // A reload, as a file changed on disk, keeps what shows.
    let everything = Some(OrgPrefix::Universal(64));
    run(&mut editor, OrgCommand::Cycle, everything, false);
    let changed = format!("{OPENED}more\n");
    let (reloaded, from) = read_again(&editor, &changed);
    assert_eq!(editor.reload(id, reloaded, from).0, ReloadOutcome::Reloaded);
    assert!(folds(&editor).is_empty());
    // A revert to the same text folds again.
    let (reloaded, from) = read_again(&editor, &changed);
    assert_eq!(editor.revert(id, reloaded, from).0, ReloadOutcome::Same);
    assert_eq!(folds(&editor).len(), 4);
}

#[test]
fn a_large_buffer_opens_once_the_host_has_read_its_outline() {
    let body = "x".repeat(ORG_OUTLINE_LIMIT);
    let text = format!("* A\n{body}\n* B\nb\n");
    let mut editor = editor(&text);
    let id = editor.current().0.buffer();
    editor.org_opened(id);
    editor.org_opened(id);
    let mut asked = editor.take_org_outline_requests();
    assert_eq!(asked.len(), 1, "one opening asked for at a time");
    let request = asked.remove(0);
    assert_eq!(request.call.command, OrgCommand::Startup);
    let outline = Outline::new(&request.text);
    // The text changes while it is read, and another buffer is shown: asked again all the
    // same, as opening is not at a cursor.
    let end = text.len();
    let edit = [Replacement {
        range: end..end,
        text: "y",
    }];
    editor.apply_edits(id, &edit).unwrap();
    editor.add_buffer(Buffer::new("other"));
    assert_eq!(
        editor.org_outline_read(request, &outline),
        Ok(OrgDone::Done)
    );
    let again = editor.take_org_outline_requests().remove(0);
    let outline = Outline::new(&again.text);
    editor.org_outline_read(again, &outline).unwrap();
    let folds = editor.buffer(id).unwrap().display().every_fold();
    assert_eq!(folds.len(), 2);
}
