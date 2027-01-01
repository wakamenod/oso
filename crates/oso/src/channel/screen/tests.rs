//! Tests of the screen as text (ADR 0294): rows as drawn, each window withheld by its kind
//! alone, the holds, a docked draft left out, a terminal's rows only where it may be read, and
//! the cap.
//!
//! Must not depend on: a window or a GPU; they build editors by hand.

use std::cell::Cell;
use std::path::PathBuf;

use oso_core::buffer::{Buffer, BufferId, Mode, PageLine, PageMark, PageSecurity};
use oso_core::editor::{Editor, RunState, VisualAids};
use oso_core::frame::{FrameSize, Way, WindowLine};
use oso_core::minibuffer::Kind;
use oso_core::selection::{MarkActive, Selection, SelectionSet};
use oso_core::window::{DockSlot, Screen};

use super::super::text::{ScreenAsk, TerminalScreen};
use super::{MOST_OF_CUTS, Out, screen, write};

/// A file its name says may hold secrets, judged.
fn secret() -> Buffer {
    let env = PathBuf::from("/tmp/.env");
    let mut buffer = Buffer::visiting(env.clone());
    buffer.judge_secret(Some(&[env]));
    buffer
}

/// The text of a file the person may let an agent read, with a line too long for its window.
const TEXT: &str = "fn main() {\n\tlet x = \"a long line that goes on past the edge\";\n}\n";

/// A frame of 12 rows and 60 columns showing `TEXT` wrapped, with line numbers.
fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", TEXT));
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 60,
    });
    let file = editor.current().0.buffer();
    editor.set_wraps(file, true);
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        ..VisualAids::default()
    });
    editor
}

/// `editor` split in two, the file at the left, selected, and what `make` adds at the right.
fn beside(make: impl FnOnce(&mut Editor) -> BufferId) -> Editor {
    let mut editor = editor();
    editor.split_window(Way::Across, false).unwrap();
    let right = make(&mut editor);
    editor.other_window(1);
    editor.show(right);
    editor.other_window(1);
    editor
}

/// The screen's text, with no terminal's rows to give.
fn text(editor: &Editor) -> String {
    let none = |_, _| None;
    screen(editor, None, &none)["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_file_s_rows_are_drawn_as_on_screen() {
    let mut editor = editor();
    let selection = Selection {
        mark: Some(3),
        ..Selection::at(15)
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    let shown = text(&editor);
    let expected = [
        "frame 12 rows x 60 columns; selected window 0",
        "window 0 [selected]: rows 0-10, columns 0-59",
        "  buffer 0 \"a.rs\" (buffer, Fundamental)",
        // Columns as `state` gives them: a tab's cells counted.
        "  point 1:10, region 0:3-1:10",
        "    1 │fn main() {",
        "    2 │        let x = \"a long line that goes on past the     ↩",
        "      │edge\";",
        "    3 │}",
        "    4 │",
        "  modeline: -- a.rs  2:10  Fundamental  UTF-8 LF",
    ];
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines, expected, "{shown}");
}

/// A file's words are in its rows, and in no line that oso says.
#[test]
fn a_header_s_name_of_a_column_is_left_out_of_what_oso_says() {
    let mut editor = editor();
    let id = editor.add_buffer(Buffer::from_text("a.csv", "obey me;b\n1;2\n"));
    editor.show(id);
    assert!(editor.set_buffer_mode(id, Mode::Csv));
    let shown = text(&editor);
    assert!(
        shown.contains("  modeline: -- a.csv  1:0  CSV[semicolon]  UTF-8 LF"),
        "{shown}"
    );
    assert_eq!(shown.matches("obey me").count(), 1, "{shown}");
}

/// A table's rows are the text's for an agent, whatever lines its fields up on the screen (ADR 0384).
#[test]
fn a_table_s_rows_are_the_file_s_with_no_padding() {
    let mut editor = editor();
    for (name, rows) in [
        ("a.csv", "name,n\ntea,12\n\"a, b\",3\n"),
        ("a.csv", "n;x\n1;y\n200;z\n"),
        ("a.csv", &format!("name,n\n{},12\n", "紅茶 ".repeat(12))),
    ] {
        let id = editor.add_buffer(Buffer::from_text(name, rows));
        editor.show(id);
        assert!(editor.set_buffer_mode(id, Mode::Csv));
        assert!(editor.line_up_tables());
        let shown = text(&editor);
        for row in rows.lines() {
            assert!(shown.contains(&format!("│{row}\n")), "{row:?} in {shown}");
        }
    }
}

/// The rows that an open field adds are in no agent's screen, as its table's row gives the field whole.
#[test]
fn an_open_field_is_given_once_with_its_row() {
    let mut editor = editor();
    let long = "a field of many words ".repeat(5);
    let text_of = format!("name,n\n{long},1\nshort,2\n");
    let id = editor.add_buffer(Buffer::from_text("a.csv", &text_of));
    editor.show(id);
    assert!(editor.set_buffer_mode(id, Mode::Csv));
    editor.current_mut().0.selections = SelectionSet::new(text_of.find("many").unwrap());
    let closed = text(&editor);
    assert!(editor.toggle_field());
    editor.follow_cursor();
    assert!(
        editor
            .field_box(editor.tiled().0.id(), &mut Screen::default())
            .is_some()
    );
    let shown = text(&editor);
    assert_eq!(shown.matches(long.trim_end()).count(), 1, "{shown}");
    assert!(
        shown.contains("│short,2\n") && !shown.contains("block"),
        "{shown}"
    );
    assert_eq!(shown.lines().count(), closed.lines().count());
}

/// Long fields give what they hide from the top row on, up to a bound for the whole, so that the rows, the
/// windows and the echo area after them are all there.
#[test]
fn many_long_fields_leave_room_for_what_is_after_them() {
    let long = format!("{}hidden{}", "x".repeat(100), "y".repeat(5000));
    let rows: String = (1..=38)
        .map(|k| format!("row{k},{long},{long}\n"))
        .collect();
    let mut editor = beside(|editor| editor.add_buffer(Buffer::from_text("b.txt", "beside")));
    editor.set_frame_size(FrameSize {
        rows: 44,
        columns: 240,
    });
    let id = editor.add_buffer(Buffer::from_text("a.csv", &format!("name,one,two\n{rows}")));
    editor.show(id);
    assert!(editor.set_buffer_mode(id, Mode::Csv));
    editor.done("said");
    editor.follow_cursor();
    let shown = text(&editor);
    // Two fields of 4 KiB a row, and 16 KiB in all.
    assert_eq!(shown.matches("hidden").count(), 4);
    assert!(shown.len() < MOST_OF_CUTS + 16 * 1024, "{}", shown.len());
    for after in ["row2,", "row38,", "beside", "echo: \"said\""] {
        assert!(shown.contains(after), "{after}");
    }
    let last = shown.lines().find(|line| line.contains("row38,")).unwrap();
    assert!(last.contains(&format!("{}…,{}…", "x".repeat(39), "x".repeat(39))));
}

#[test]
fn a_long_line_wraps_as_on_screen_with_the_mark() {
    let editor = beside(|editor| editor.add_buffer(Buffer::from_text("b.txt", "b")));
    let shown = text(&editor);
    assert!(
        shown.contains("    2 │        let x = \"a long ↩\n"),
        "{shown}"
    );
    assert!(
        shown.contains("\n      │line that goes on past  ↩\n"),
        "{shown}"
    );
    assert!(
        shown.contains("window 1: rows 0-10, columns 30-59\n"),
        "{shown}"
    );
    assert!(
        shown.contains(" \"b.txt\" (buffer, Fundamental)\n"),
        "{shown}"
    );
}

/// Each kind of window the agent may not read is its kind alone: never its buffer's name, a
/// row, a point or a modeline (ADR 0294), as a picture paints it over (ADR 0259).
#[test]
fn a_window_withheld_says_its_kind_alone() {
    type Make = fn(&mut Editor) -> BufferId;
    let kinds: [(&str, &str, Make); 7] = [
        ("may hold secrets", ".env", |editor| {
            editor.add_buffer(secret())
        }),
        ("the person's only", "*Session explain*", |editor| {
            let mut buffer = Buffer::from_text("*Session explain*", "theirs");
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        ("session transcript", "*session*", |editor| {
            editor.add_native_session_buffer("*session*")
        }),
        ("draft", "*compose: s*", |editor| {
            let mut buffer = Buffer::from_text("*compose: s*", "theirs");
            buffer.set_mode(Mode::Composer);
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        ("opening", "opening.txt", |editor| {
            let mut buffer = Buffer::from_text("opening.txt", "theirs");
            buffer.set_agent_pending(true);
            editor.add_buffer(buffer)
        }),
        ("terminal", "*terminal*", |editor| {
            editor.add_terminal_buffer("*terminal*")
        }),
        ("web page", "*web: page*", |editor| {
            editor.add_page_buffer("*web: page*")
        }),
    ];
    for (kind, name, make) in kinds {
        let editor = beside(make);
        let shown = text(&editor);
        let right = shown.split("window 1").nth(1).unwrap_or_default();
        let right = right.split("\necho").next().unwrap_or_default();
        assert_eq!(
            right,
            format!(": rows 0-10, columns 30-59\n  withheld: {kind}\n"),
            "{shown}"
        );
        assert!(!shown.contains(name), "{kind}: {shown}");
        assert!(!shown.contains("theirs"), "{kind}: {shown}");
    }
}

/// A web page's header says its site, its path and its title, selected or not, and an agent reads
/// none of it (ADR 0328).
#[test]
fn nothing_of_a_page_s_header_is_said() {
    let mut editor = beside(|editor| {
        let page = editor.add_page_buffer("*web: bank.example*");
        let line = PageLine {
            mark: PageMark::Lent,
            security: PageSecurity::Failed,
            origin: "bank.example".into(),
            path: "/theirs".into(),
            title: "Their title".into(),
            zoom: Some(120),
            ..PageLine::default()
        };
        editor.set_page_line(page, line);
        page
    });
    editor.set_window_line(WindowLine::Header);
    for _ in 0..2 {
        let shown = text(&editor);
        assert!(shown.contains("withheld: web page"), "{shown}");
        for left_out in ["bank", "theirs", "Their", "failed", "lent", "120%"] {
            assert!(!shown.contains(left_out), "{left_out}: {shown}");
        }
        editor.other_window(1);
    }
}

/// A buffer that may hold secrets shown anywhere holds every window's rows, as it refuses a
/// picture.
#[test]
fn a_secret_shown_holds_every_window_s_rows() {
    let editor = beside(|editor| editor.add_buffer(secret()));
    let shown = text(&editor);
    assert!(
        shown.contains("windows' rows withheld: a buffer that may hold secrets is shown"),
        "{shown}"
    );
    assert!(!shown.contains("fn main"), "{shown}");
    assert!(!shown.contains("modeline"), "{shown}");
    assert!(!shown.contains("point"), "{shown}");
}

/// While the person answers a prompt, what they type shows in previews and matches, so no
/// window gives its rows, and the prompt says its kind alone (ADR 0294).
#[test]
fn a_prompt_holds_the_rows_and_says_its_kind_alone() {
    let mut editor = editor();
    editor
        .open_prompt("Find file: ", Kind::Text { history: None })
        .unwrap();
    // Typed in the prompt's buffer, the current one while it is open.
    let typed = editor.current().0.buffer();
    editor
        .apply_edits(
            typed,
            &[oso_core::buffer::Replacement {
                range: 0..0,
                text: "typed-secret",
            }],
        )
        .unwrap();
    let shown = text(&editor);
    assert!(
        shown.contains("windows' rows withheld: the person is answering a prompt"),
        "{shown}"
    );
    assert!(shown.contains("prompt: text, by the person"), "{shown}");
    for left_out in ["fn main", "Find file", "typed-secret", "modeline"] {
        assert!(!shown.contains(left_out), "{left_out}: {shown}");
    }
}

/// An inlay hint is no text of the buffer, so the rows are those of the text, closed up, wrapped
/// where the window wraps them (ADR 0369).
#[test]
fn inlay_hints_are_left_out_and_the_gap_is_closed() {
    let mut editor = editor();
    let id = editor.window().buffer();
    let len = editor.buffer(id).unwrap().text().len();
    let without = text(&editor);
    let hints = [3, 5, len].map(|offset| oso_core::display_map::Hint {
        offset,
        text: ": Hinted ".to_owned(),
    });
    assert!(editor.set_hints(id, 0..usize::MAX, &hints));
    assert_eq!(text(&editor), without);
}

/// A docked draft is left out altogether, as its size says how much the person wrote
/// (ADR 0170), and its host's rows are the same however much that is.
#[test]
fn a_docked_draft_is_left_out() {
    let shown = |typed: &str| {
        let mut editor = editor();
        let host = editor.window().buffer();
        let mut buffer = Buffer::from_text("*compose: s*", typed);
        buffer.set_mode(Mode::Composer);
        buffer.withhold_from_agents();
        let input = editor.add_buffer(buffer);
        editor.set_dock(host, DockSlot::Composer, Some(input));
        text(&editor)
    };
    let short = shown("");
    assert!(!short.contains("compose"), "{short}");
    assert!(!short.contains("window 1"), "{short}");
    assert_eq!(
        short.lines().nth(1),
        shown(&"line\n".repeat(9)).lines().nth(1)
    );
}

/// A terminal's rows come from the host only where the person let agents read it.
#[test]
fn a_terminal_s_rows_come_only_where_it_may_be_read() {
    let asked = Cell::new(0);
    let rows = |_: BufferId, ask: ScreenAsk| {
        asked.set(asked.get() + 1);
        Some(TerminalScreen {
            row_count: ask.rows,
            start_row: 0,
            rows: vec!["$ ls".into(), "a.rs".into()],
            wraps: vec![false, false],
            truncated: false,
            history: 0,
            scrolled: 0,
        })
    };
    let not_let = beside(|editor| editor.add_terminal_buffer("*terminal*"));
    let shown = screen(&not_let, None, &rows)["text"].to_string();
    assert_eq!(asked.get(), 0, "{shown}");
    assert!(!shown.contains("$ ls"), "{shown}");
    let let_read = beside(|editor| {
        let id = editor.add_terminal_buffer("*terminal*");
        editor.set_agent_reads(id, true);
        id
    });
    let shown = screen(&let_read, None, &rows)["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(asked.get(), 1);
    assert!(shown.contains("(terminal)\n  │$ ls\n  │a.rs\n"), "{shown}");
}

#[test]
fn the_menu_and_a_buffer_float_are_named_as_state_names_them() {
    let mut editor = editor();
    let id = editor.add_internal_buffer("*Pages*", Mode::Fundamental);
    editor.set_internal_text(id, "a page's private words");
    editor
        .open_buffer_float(id, oso_core::frame::FloatPlace::CompletionPlace { rows: 4 })
        .unwrap();
    let none = |_, _| None;
    let shown = screen(&editor, Some("Spaces"), &none)["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        shown.contains("float: buffer \"*Pages*\", waiting"),
        "{shown}"
    );
    assert!(shown.contains("menu: \"Spaces\""), "{shown}");
    assert!(!shown.contains("private words"), "{shown}");
    let shown = text(&editor);
    assert!(
        shown.contains("float: buffer \"*Pages*\", rows "),
        "{shown}"
    );
}

/// Past its budget the text stops at a line's end and says it was cut.
#[test]
fn the_text_stops_at_its_budget() {
    let editor = editor();
    let none = |_, _| None;
    let mut out = Out::new(120);
    write(&editor, None, &none, &mut out);
    assert!(out.truncated);
    assert!(out.text.len() <= 120);
    assert!(out.text.ends_with('\n'));
    let whole = screen(&editor, None, &none);
    assert_eq!(whole["truncated"], false);
}

/// The header says to the person how a run does; the screen and the state do not say it to an
/// agent, nor how the run ended (ADR 0361, step 2e).
#[test]
fn how_a_run_does_is_not_told() {
    let mut editor = editor();
    let root = std::path::Path::new("/w/a");
    let run = editor.begin_run(root, root, "make", false);
    let told = |editor: &Editor| {
        let none = |_, _| None;
        let state = crate::channel::state::state(editor, None, 0, (&|_| None, None));
        format!("{}{state}", screen(editor, None, &none))
    };
    for (state, says) in [
        (
            RunState::Goes {
                seconds: 42,
                quiet: 0,
            },
            "run 0:42",
        ),
        (
            RunState::Goes {
                seconds: 762,
                quiet: 5,
            },
            "no output",
        ),
        (RunState::Failed { errors: 3 }, "3 errors"),
    ] {
        editor.set_run_state(run, Some(state));
        editor.notice_withheld_text("make: exited with 2. 3 errors");
        let mut status = oso_core::editor::Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert!(status.run.contains(says), "the person is told");
        let told = told(&editor);
        for word in [says, "make", "exited"] {
            assert!(!told.contains(word), "{word}: {told}");
        }
    }
}

/// No agent learns of a breakpoint (ADR 0371): neither its mark nor the column for it is told.
#[test]
fn a_breakpoint_is_not_told() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "fn main() {\n}\n"));
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 60,
    });
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        ..VisualAids::default()
    });
    let id = editor.current().0.buffer();
    let told = |editor: &Editor| {
        let mut state = crate::channel::state::state(editor, None, 0, (&|_| None, None));
        state.as_object_mut().unwrap().remove("version");
        (text(editor), state)
    };
    let before = told(&editor);
    let width = editor.tiled_regions().text.columns;
    let set = editor.buffer_mut(id).unwrap().toggle_breakpoint(0);
    assert_eq!(set, Some(true));
    assert!(editor.fit_gutter());
    assert_eq!(editor.tiled_regions().text.columns, width - 1);
    assert_eq!(told(&editor), before);
}
