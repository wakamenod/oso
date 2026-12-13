//! Tests of a float that shows a buffer (ADR 0193): what it shows and refuses, its window and
//! the one beneath, its fixed size, hiding behind prompts and searches and coming back, following
//! the end, scrolling, and closing.
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::buffer::{Buffer, Mode};
use crate::editor::Quit;
use crate::editor::test_buffers::secret_buffer;
use crate::frame::{Bound, FrameSize, Percent, buffer_float_regions};
use crate::minibuffer::Kind;
use crate::selection::SelectionSet;

/// jejeje's results' place: at most 100 columns and 75%, 30 rows and 60%.
pub(super) const RESULTS: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};

/// An editor of 42 rows by 200 columns on a file's buffer, and an internal buffer holding
/// `text`, in no window yet.
pub(super) fn editor_with(text: &str) -> (Editor, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
    editor.set_internal_text(id, text);
    (editor, id)
}

/// `count` numbered lines.
fn lines(count: usize) -> String {
    (0..count).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn it_is_a_window_of_its_own_over_the_tiled_one_which_it_selects_again_as_it_closes() {
    let (mut editor, id) = editor_with("passed\n");
    let tiled = editor.window().id();
    let count = editor.windows().len();
    editor.open_buffer_float(id, RESULTS).unwrap();
    assert_eq!(editor.buffer_float(), Some(id));
    // Its window is selected and shows the buffer; the tiled one is the window beneath.
    assert_eq!(editor.window().buffer(), id);
    assert_ne!(editor.window().id(), tiled);
    assert_eq!(editor.tiled().0.id(), tiled);
    assert_eq!(editor.windows().len(), count + 1);
    assert!(editor.prompt_windows().next().is_none());
    // It is in no tiled place, so nothing tiled draws it.
    assert!(editor.frame().windows().iter().all(|(w, _)| *w == tiled));
    // At the place its owner gave, its window as large as its text.
    let regions = editor.buffer_float_layout().unwrap();
    assert_eq!(
        regions,
        buffer_float_regions(editor.float_anchor(FloatFamily::View), RESULTS)
    );
    assert_eq!(editor.window().size(), regions.inner.view_size());
    // The agent channel never reads it.
    assert!(editor.buffer(id).unwrap().withheld_from_agents());
    editor.close_buffer_float();
    assert_eq!(editor.buffer_float(), None);
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.window().id(), tiled);
    assert_eq!(editor.windows().len(), count);
    // Its buffer is its owner's, and stays.
    assert!(editor.buffer(id).is_some());
}

#[test]
fn it_shows_no_files_buffer_none_that_may_hold_secrets_and_none_that_is_gone() {
    let (mut editor, id) = editor_with("x\n");
    let file = editor.window().buffer();
    assert_eq!(
        editor.open_buffer_float(file, RESULTS),
        Err(FloatRefused::NotInternal)
    );
    let secret = editor.add_buffer(secret_buffer());
    assert_eq!(
        editor.open_buffer_float(secret, RESULTS),
        Err(FloatRefused::NotInternal)
    );
    let removed = editor.remove_internal_buffer(id);
    assert!(removed.is_some());
    assert_eq!(
        editor.open_buffer_float(id, RESULTS),
        Err(FloatRefused::NoBuffer)
    );
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.window().buffer(), file);
    // An internal buffer a secret was yanked into is refused too.
    let (mut editor, id) = editor_with("x\n");
    editor.buffer_mut(id).unwrap().treat_as_secret();
    assert_eq!(
        editor.open_buffer_float(id, RESULTS),
        Err(FloatRefused::Secret)
    );
    assert_eq!(editor.buffer_float(), None);
}

#[test]
fn one_shows_at_a_time_and_another_replaces_it() {
    let (mut editor, first) = editor_with("first\n");
    let second = editor.add_internal_buffer("*list*", Mode::Fundamental);
    let tiled = editor.window().id();
    let count = editor.windows().len();
    editor.open_buffer_float(first, RESULTS).unwrap();
    editor
        .open_buffer_float(second, FloatPlace::CompletionPlace { rows: 28 })
        .unwrap();
    assert_eq!(editor.buffer_float(), Some(second));
    assert_eq!(editor.windows().len(), count + 1);
    assert_eq!(editor.window().buffer(), second);
    assert_eq!(editor.tiled().0.id(), tiled);
    let regions = editor.buffer_float_layout().unwrap();
    assert_eq!(regions.inner.rows, 28);
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
}

#[test]
fn its_size_is_fixed_whatever_its_text_and_follows_the_frame() {
    let (mut editor, id) = editor_with("one line\n");
    editor.open_buffer_float(id, RESULTS).unwrap();
    let before = editor.buffer_float_layout().unwrap();
    assert_eq!(before.inner.rows, 24);
    editor.set_internal_text(id, &lines(500));
    assert_eq!(editor.buffer_float_layout().unwrap(), before);
    // A smaller frame gives it fewer rows, by the same rule.
    editor.set_frame_size(FrameSize {
        rows: 22,
        columns: 100,
    });
    let after = editor.buffer_float_layout().unwrap();
    assert_eq!(
        after,
        buffer_float_regions(editor.float_anchor(FloatFamily::View), RESULTS)
    );
    assert_eq!(editor.window().size(), after.inner.view_size());
}

#[test]
fn a_prompt_opened_from_it_hides_it_and_it_comes_back_as_it_was() {
    let (mut editor, id) = editor_with(&lines(100));
    let tiled = editor.window().id();
    editor.open_buffer_float(id, RESULTS).unwrap();
    let float = editor.window().id();
    editor.windows[editor.selected].selections = SelectionSet::new(40);
    editor.follow_cursor();
    let scroll = editor.window().scroll();
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    // Hidden, the prompt selected, the tiled window still the one beneath.
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.buffer_float(), Some(id));
    assert_eq!(editor.tiled().0.id(), tiled);
    assert_eq!(editor.prompt_windows().count(), 1);
    assert_eq!(editor.quit(), Quit::Prompt);
    assert!(editor.buffer_float_layout().is_some());
    assert_eq!(editor.window().id(), float);
    assert_eq!(editor.window().selections.primary().cursor, 40);
    assert_eq!(editor.window().scroll(), scroll);
    // The owner may write it before it comes back.
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    editor.set_internal_text(id, &lines(10));
    editor.quit();
    assert_eq!(editor.window().id(), float);
    assert_eq!(editor.window().buffer(), id);
}

#[test]
fn one_opened_while_a_prompt_is_open_waits_beneath_it() {
    let (mut editor, id) = editor_with("passed\n");
    let tiled = editor.window().id();
    editor
        .open_prompt("M-x ", Kind::Text { history: None })
        .unwrap();
    let prompt = editor.window().id();
    editor.open_buffer_float(id, RESULTS).unwrap();
    // The prompt keeps the keys, and the float stays hidden.
    assert_eq!(editor.window().id(), prompt);
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.prompt_windows().count(), 1);
    assert_eq!(editor.tiled().0.id(), tiled);
    // Once it closes, the float shows and is selected.
    editor.quit();
    assert_eq!(editor.window().buffer(), id);
    assert!(editor.buffer_float_layout().is_some());
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
}

#[test]
fn closing_it_beneath_a_prompt_leaves_the_prompt_over_the_tiled_window() {
    let (mut editor, id) = editor_with("passed\n");
    let tiled = editor.window().id();
    editor.open_buffer_float(id, RESULTS).unwrap();
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    let prompt = editor.window().id();
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), prompt);
    assert_eq!(editor.tiled().0.id(), tiled);
    editor.quit();
    assert_eq!(editor.window().id(), tiled);
}

#[test]
fn one_opened_during_isearch_waits_until_the_search_ends() {
    let (mut editor, id) = editor_with("passed\n");
    let tiled = editor.window().id();
    assert!(editor.isearch_begin(false, false));
    editor.open_buffer_float(id, RESULTS).unwrap();
    assert!(editor.isearch().is_some(), "the search goes on");
    assert_eq!(editor.window().id(), tiled);
    assert!(editor.buffer_float_layout().is_none());
    editor.isearch_exit();
    // After the command that ended it.
    editor.follow_cursor();
    assert_eq!(editor.window().buffer(), id);
    assert!(editor.buffer_float_layout().is_some());
}

#[test]
fn it_follows_the_end_while_its_cursor_is_at_the_end() {
    let (mut editor, id) = editor_with("");
    editor.open_buffer_float(id, RESULTS).unwrap();
    let rows = editor.window().size().rows;
    editor.set_internal_text(id, &lines(100));
    let end = editor.buffer(id).unwrap().text().len();
    assert_eq!(editor.window().selections.primary().cursor, end);
    let display = editor.buffer(id).unwrap().display();
    assert!(
        editor.window().top_row(&display) + rows > 100,
        "the end in view"
    );
    // Moved off the end, it stays where the person put it as more comes.
    editor.windows[editor.selected].selections = SelectionSet::new(0);
    editor.follow_cursor();
    editor.set_internal_text(id, &lines(200));
    editor.follow_cursor();
    assert_ne!(
        editor.window().selections.primary().cursor,
        editor.buffer(id).unwrap().text().len()
    );
}

#[test]
fn it_scrolls_while_it_shows() {
    let (mut editor, id) = editor_with(&lines(100));
    assert!(!editor.scroll_buffer_float(3), "none open");
    editor.open_buffer_float(id, RESULTS).unwrap();
    let display = editor.buffer(id).unwrap().display();
    assert!(editor.scroll_buffer_float(3));
    assert_eq!(editor.window().top_row(&display), 3);
    assert!(editor.scroll_buffer_float(-2));
    assert_eq!(editor.window().top_row(&display), 1);
    // Not while a prompt hides it.
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    assert!(!editor.scroll_buffer_float(3));
}

#[test]
fn it_closes_once_its_buffer_is_gone() {
    let (mut editor, id) = editor_with("passed\n");
    let tiled = editor.window().id();
    editor.open_buffer_float(id, RESULTS).unwrap();
    let _ = editor.remove_internal_buffer(id);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(editor.window().id(), tiled);
}

#[test]
fn its_screen_is_its_window_s_rows_while_it_shows() {
    let (mut editor, id) = editor_with(&lines(100));
    let mut screen = Screen::default();
    editor.buffer_float_screen(&mut screen);
    assert!(screen.rows().is_empty());
    editor.open_buffer_float(id, RESULTS).unwrap();
    editor.buffer_float_screen(&mut screen);
    assert_eq!(screen.rows().len(), 24);
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    editor.buffer_float_screen(&mut screen);
    assert!(screen.rows().is_empty());
}

#[test]
fn a_float_that_shows_holds_the_wrap_budget_first() {
    use crate::display_map::wrap_map::COMMAND_BUDGET;
    let (mut editor, id) = editor_with(&lines(100));
    editor.open_buffer_float(id, RESULTS).unwrap();
    assert!(editor.set_wraps(id, true) || editor.buffer(id).unwrap().wraps());
    editor.follow_cursor();
    editor.refill_wraps();
    let selected = editor.selected;
    let wrap = editor.windows[selected].wrap_map().expect("it wraps");
    assert_eq!(wrap.budget_left(), COMMAND_BUDGET);
}

#[test]
fn a_search_in_it_keeps_it_shown_and_one_beneath_hides_it() {
    let (mut editor, id) = editor_with("passed\nfailed\n");
    editor.open_buffer_float(id, RESULTS).unwrap();
    // Its owner's keys may search it.
    assert!(editor.isearch_begin(false, false));
    assert_eq!(editor.window().buffer(), id);
    assert!(editor.buffer_float_layout().is_some());
    editor.isearch_exit();
    editor.follow_cursor();
    assert!(editor.buffer_float_layout().is_some());
}

#[test]
fn it_shows_none_of_the_buffers_the_editor_shows_by_its_own_rules() {
    let (mut editor, _) = editor_with("x\n");
    let messages = editor.messages_buffer;
    assert_eq!(
        editor.open_buffer_float(messages, RESULTS),
        Err(FloatRefused::NotInternal)
    );
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    let prompt = editor.window().buffer();
    assert_eq!(
        editor.open_buffer_float(prompt, RESULTS),
        Err(FloatRefused::NotInternal)
    );
    assert!(!editor.buffer(messages).unwrap().withheld_from_agents());
}

#[test]
fn the_wheel_stops_with_its_last_row_at_the_bottom() {
    let (mut editor, id) = editor_with(&lines(30));
    editor.open_buffer_float(id, RESULTS).unwrap();
    // 31 rows, 24 in view: 7 to scroll at most.
    assert!(editor.scroll_buffer_float(100));
    let display = editor.buffer(id).unwrap().display();
    assert_eq!(editor.window().top_row(&display), 7);
    assert!(!editor.scroll_buffer_float(1));
}

#[test]
fn an_append_splices_only_at_the_end_with_its_runs_and_the_float_follows() {
    use crate::syntax::Highlight;
    let (mut editor, _) = editor_with("");
    let id = editor.add_internal_buffer("*jejeje*", Mode::Jejeje);
    editor.open_buffer_float(id, RESULTS).unwrap();
    let first = "a: AC\n";
    editor.append_internal_text(id, first, &[(3, None), (2, Some(Highlight::JejejeAc))]);
    let revision = editor.buffer(id).unwrap().revision();
    editor.append_internal_text(id, &lines(100), &[(4, Some(Highlight::JejejeDetail))]);
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.text().to_string(), format!("{first}{}", lines(100)));
    assert!(buffer.revision() > revision);
    // The old text keeps its runs; the new takes the ones given, the rest none.
    let highlights = buffer.highlights().expect("generated");
    assert_eq!(highlights.at(0), None);
    assert_eq!(highlights.at(3), Some(Highlight::JejejeAc));
    assert_eq!(highlights.at(first.len()), Some(Highlight::JejejeDetail));
    assert_eq!(highlights.at(first.len() + 5), None);
    assert_eq!(highlights.len(), buffer.text().len());
    // The float's cursor was at the end, and stays there.
    let end = buffer.text().len();
    assert_eq!(editor.window().selections.primary().cursor, end);
    // Moved off the end, it stays.
    editor.windows[editor.selected].selections = SelectionSet::new(0);
    editor.follow_cursor();
    editor.append_internal_text(id, "more\n", &[]);
    assert_eq!(editor.window().selections.primary().cursor, 0);
}

#[test]
fn an_append_leaves_a_buffer_that_is_not_its_owner_s_alone() {
    let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
    let file = editor.window().buffer();
    editor.append_internal_text(file, "x", &[]);
    assert_eq!(
        editor.buffer(file).unwrap().text().to_string(),
        "fn main() {}\n"
    );
    let messages = editor.messages_buffer;
    let before = editor.buffer(messages).unwrap().text().to_string();
    editor.append_internal_text(messages, "forged\n", &[]);
    assert_eq!(editor.buffer(messages).unwrap().text().to_string(), before);
}

/// The floating terminal's place (ADR 0202): 62% of each, at least 100 columns, at the top.
const TERMINAL_TOP: FloatPlace = FloatPlace::Top {
    columns: Bound {
        max: usize::MAX,
        share: Percent::new(62),
        least: 100,
    },
    rows: Bound {
        max: usize::MAX,
        share: Percent::new(62),
        least: 0,
    },
};

#[test]
fn only_a_terminal_shows_in_the_floating_terminal_and_a_terminal_in_no_other_float() {
    let (mut editor, id) = editor_with("passed\n");
    assert_eq!(
        editor.open_terminal_float(id, RESULTS),
        Err(FloatRefused::NotTerminal)
    );
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.kill_buffer(terminal);
    assert_eq!(
        editor.open_terminal_float(terminal, RESULTS),
        Err(FloatRefused::NoBuffer)
    );
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    assert_eq!(
        editor.open_buffer_float(terminal, RESULTS),
        Err(FloatRefused::NotInternal)
    );
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(
        FloatRefused::NotTerminal.to_string(),
        "Only a terminal shows in the floating terminal"
    );
}

#[test]
fn the_floating_terminal_is_selected_and_keeps_its_terminal_s_rules() {
    let (mut editor, _) = editor_with("");
    let tiled = editor.window().id();
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.set_agent_reads(terminal, true);
    editor.open_terminal_float(terminal, RESULTS).unwrap();
    assert_eq!(editor.buffer_float(), Some(terminal));
    assert_eq!(editor.current().0.buffer(), terminal);
    assert!(editor.current().1.is_terminal());
    assert_eq!(editor.tiled().0.id(), tiled);
    // What the person let agents read stays as it was.
    assert!(editor.buffer(terminal).unwrap().agent_reads());
    // A password prompt keeps it open, as the terminal's rules then withhold its rows.
    editor.set_echo_off(terminal, true);
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(terminal));
    assert!(editor.buffer_float_layout().is_some());
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
}

#[test]
fn the_floating_terminal_opened_again_elsewhere_moves_and_keeps_the_window_beneath() {
    let (mut editor, _) = editor_with("");
    let tiled = editor.window().id();
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    editor.open_terminal_float(terminal, TERMINAL_TOP).unwrap();
    let top = editor.buffer_float_layout().unwrap();
    // 40 text rows by 200 columns: 24 rows, 124 columns, a row from the top.
    assert_eq!(
        (top.outer.row, top.inner.rows, top.inner.columns),
        (1, 24, 124)
    );
    let FloatPlace::Top { columns, rows } = TERMINAL_TOP else {
        unreachable!()
    };
    editor
        .open_terminal_float(terminal, FloatPlace::Bottom { columns, rows })
        .unwrap();
    let bottom = editor.buffer_float_layout().unwrap();
    assert_eq!(bottom.outer.row + bottom.outer.rows, 39);
    assert_eq!(bottom.inner.columns, top.inner.columns);
    assert_eq!(editor.window().size(), top_view(&top));
    assert_eq!(editor.tiled().0.id(), tiled);
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
}

fn top_view(regions: &crate::frame::FloatRegions) -> ViewSize {
    ViewSize::new(regions.inner.rows, regions.inner.columns)
}

#[test]
fn only_a_page_shows_in_a_page_s_float() {
    let (mut editor, id) = editor_with("passed\n");
    assert_eq!(
        editor.open_page_float(id, PAGE_CENTRE),
        Err(FloatRefused::NotPage)
    );
    let terminal = editor.add_terminal_buffer("*float-terminal*");
    assert_eq!(
        editor.open_page_float(terminal, PAGE_CENTRE),
        Err(FloatRefused::NotPage)
    );
    let page = editor.add_page_buffer("*web: calendar.example*");
    editor.kill_buffer(page);
    assert_eq!(
        editor.open_page_float(page, PAGE_CENTRE),
        Err(FloatRefused::NoBuffer)
    );
    assert_eq!(editor.buffer_float(), None);
    assert_eq!(
        FloatRefused::NotPage.to_string(),
        "Only a web page shows in a page's float"
    );
}

#[test]
fn a_page_s_float_is_selected_centred_and_hides_under_a_prompt() {
    let (mut editor, _) = editor_with("");
    let tiled = editor.window().id();
    let page = editor.add_page_buffer("*web: calendar.example*");
    editor.open_page_float(page, PAGE_CENTRE).unwrap();
    assert_eq!(editor.buffer_float(), Some(page));
    assert_eq!(editor.current().0.buffer(), page);
    assert_eq!(editor.tiled().0.id(), tiled);
    // It stays after a command.
    editor.follow_cursor();
    assert_eq!(editor.buffer_float(), Some(page));
    // 40 text rows by 200 columns: 62% of each, centred.
    let regions = editor.buffer_float_layout().unwrap();
    assert_eq!((regions.inner.rows, regions.inner.columns), (24, 124));
    // A prompt hides it, and it comes back once the prompt closes.
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    assert!(editor.buffer_float_layout().is_none());
    assert_eq!(editor.quit(), Quit::Prompt);
    assert!(editor.buffer_float_layout().is_some());
    assert_eq!(editor.window().buffer(), page);
    editor.close_buffer_float();
    assert_eq!(editor.window().id(), tiled);
    // Its buffer stays, as the calendar's does while hidden.
    assert!(editor.buffer(page).is_some());
}

/// The calendar's place (ADR 0253): the floating terminal's size, centred.
const PAGE_CENTRE: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: usize::MAX,
        share: Percent::new(62),
        least: 100,
    },
    rows: Bound {
        max: usize::MAX,
        share: Percent::new(62),
        least: 0,
    },
};
