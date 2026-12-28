//! Tests of an open menu's panes (ADR 0117): its panel and chips, a pane for each part that
//! overlaps no other, the marked default head, and no float under a prompt.
//!
//! Must not depend on: the GPU; panes are plain data.

use oso_core::buffer::Buffer;
use oso_core::editor::{DebugRequest, Editor};
use oso_core::frame::{CellRect, FloatFamily, FrameSize};
use oso_core::key::KeySequence;
use oso_core::keymap::Keymap;
use oso_core::menu::{self, Definition, Head, HeadAction, Menus, Note, Notes, Open, Stay};
use oso_render::{Face, FloatFill, Layer, PaneContent};

use super::super::{Cells, statuses_into, with_frame};
use crate::dispatch::Dispatcher;
use crate::{bindings, commands};

/// Head 1 noted, head 2 unavailable, head 0 the default.
fn describe(_: &Editor, _: &Open) -> Notes {
    Notes {
        line: Some("a line".to_owned()),
        ret_head: Some(0),
        heads: vec![
            (
                1,
                Note {
                    text: "12 files".to_owned(),
                    ..Note::default()
                },
            ),
            (
                2,
                Note {
                    unavailable: Some("Not now".to_owned()),
                    ..Note::default()
                },
            ),
        ],
    }
}

/// A dispatcher whose `C-c m` opens a menu of an exit head, a stay head, an unavailable head
/// and a switch, and an editor of 30 rows by 100 columns.
fn opened() -> (Dispatcher, Editor) {
    let registry = commands::registry();
    let id = |name| registry.lookup(name).unwrap();
    let head = |keys: &str, label: &str, action, stay| Head {
        keys: keys.parse().unwrap(),
        label: label.to_owned(),
        action,
        stay,
        count: None,
    };
    let mut menu = Definition::new("test", "Test").unwrap();
    menu.set_describe(describe);
    menu.add_group(Some("Move"), 1).unwrap();
    let heads = [
        head("e", "end", HeadAction::Command(id("end-of-buffer")), None),
        head(
            "f",
            "forward",
            HeadAction::Command(id("forward-char")),
            Some(Stay::Stay),
        ),
        head("b", "back", HeadAction::Command(id("backward-char")), None),
    ];
    for head in heads {
        menu.add_head(head).unwrap();
    }
    menu.add_group(Some("Switches"), 1).unwrap();
    menu.add_head(head(
        "- f",
        "files",
        HeadAction::Switch("files".into()),
        None,
    ))
    .unwrap();
    let mut menus = Menus::new();
    let test = menus.id("test").unwrap();
    menus.define(test, menu).unwrap();
    let global = bindings::global_keymap(&registry);
    let mut d = Dispatcher::with(registry, global);
    d.set_menus(Some(menus));
    let mut user = Keymap::new();
    user.bind_menu(&"C-c m".parse::<KeySequence>().unwrap().0, test)
        .unwrap();
    d.set_user_keymap(user);
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 100,
    });
    let keys: KeySequence = "C-c m - f".parse().unwrap();
    d.handle_keys(&mut editor, keys.0);
    (d, editor)
}

/// Each float pane's id, layer, region, and its rows' text and faces, and the panel's chips
/// and marked row.
type Drawn = (
    Vec<(u32, Layer, CellRect, Vec<Vec<(String, Face)>>)>,
    Vec<(CellRect, Face)>,
    Option<CellRect>,
);

fn drawn(d: &Dispatcher, editor: &Editor) -> Drawn {
    let mut statuses = Vec::new();
    statuses_into(editor, &mut statuses);
    let menu = d.menu();
    let terminals = crate::terminal::hosted::Terminals::default();
    with_frame(
        (
            editor,
            &terminals,
            &crate::sessions::list::SpaceBands::default(),
            None,
        ),
        menu.as_ref(),
        &statuses,
        &mut Cells::default(),
        |panes| {
            let mut chips = Vec::new();
            let mut marked = None;
            let floats = panes
                .iter()
                .filter(|pane| pane.layer != Layer::TILED)
                .map(|pane| {
                    if let Some(panel) = pane.panel.as_ref().filter(|_| pane.id.0 == super::PANEL) {
                        chips.extend_from_slice(panel.keys);
                        marked = panel.marked;
                        assert_eq!(panel.fill, FloatFill::Surface, "a list's panel");
                    }
                    let rows = match &pane.content {
                        PaneContent::Lines(lines) => lines
                            .iter()
                            .map(|spans| {
                                spans
                                    .iter()
                                    .map(|span| (span.text.to_owned(), span.face))
                                    .collect()
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    (pane.id.0, pane.layer, pane.region, rows)
                })
                .collect();
            (floats, chips, marked)
        },
    )
}

#[test]
fn a_menus_float_has_its_panel_its_parts_each_in_a_pane_and_no_chips() {
    let (d, editor) = opened();
    let (floats, chips, marked) = drawn(&d, &editor);
    let content: Vec<_> = floats
        .iter()
        .filter(|(_, layer, ..)| *layer == Layer::FLOAT_CONTENT)
        .collect();
    // Title, line, two columns and `q quit`.
    assert_eq!(content.len(), 5, "{content:?}");
    for (i, a) in content.iter().enumerate() {
        for b in &content[i + 1..] {
            let (a, b) = (a.2, b.2);
            let apart = a.row + a.rows <= b.row
                || b.row + b.rows <= a.row
                || a.column + a.columns <= b.column
                || b.column + b.columns <= a.column;
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
    let move_column = content
        .iter()
        .find(|(.., rows)| rows.first().is_some_and(|row| row[0].0 == "Move"))
        .unwrap();
    let rows = &move_column.3;
    assert_eq!(rows[1][0].1, Face::MenuNote, "the rule");
    let faces = |row: &Vec<(String, Face)>| -> Vec<Face> {
        row.iter()
            .filter(|(t, _)| !t.trim().is_empty())
            .map(|(_, f)| *f)
            .collect()
    };
    assert_eq!(rows[0][0].1, Face::KeyListGroup, "a title");
    assert_eq!(faces(&rows[2]), [Face::KeyListKey, Face::Text]);
    assert_eq!(
        faces(&rows[3]),
        [Face::KeyListKey, Face::Text, Face::MenuNote],
        "a key that keeps the menu open has no mark"
    );
    assert_eq!(rows[3].last().unwrap().0, "12 files");
    assert_eq!(
        faces(&rows[4]),
        [Face::MenuNote, Face::MenuNote],
        "unavailable: dim"
    );
    // The switch that is on: its key and its `[x]` are in one face.
    let switch = (content.iter())
        .find(|(.., rows)| rows.iter().flatten().any(|(text, _)| text == "[x]"))
        .unwrap();
    assert_eq!(
        faces(switch.3.last().unwrap()),
        [Face::KeyListKey, Face::KeyListKey, Face::Text]
    );
    assert!(chips.is_empty(), "no chips: {chips:?}");
    // The default head's row is marked.
    let first_row = CellRect {
        rows: 1,
        ..move_column.2
    };
    assert_eq!(marked.map(|m| m.row), Some(first_row.row + 2));
}

#[test]
fn no_float_is_drawn_under_a_prompt_nor_once_the_menu_closes() {
    let (mut d, mut editor) = opened();
    let keys: KeySequence = "C-g".parse().unwrap();
    d.handle_keys(&mut editor, keys.0);
    assert!(drawn(&d, &editor).0.is_empty());
    let (d, mut editor) = opened();
    editor
        .open_prompt("Say: ", oso_core::minibuffer::Kind::Text { history: None })
        .unwrap();
    let (floats, chips, _) = drawn(&d, &editor);
    assert!(chips.is_empty());
    assert!(floats.iter().all(|(id, ..)| *id < super::MENU_PANES));
}

#[test]
fn a_label_of_controls_and_invisible_characters_stays_in_its_columns_pane() {
    let crafted = "\u{202e}ab\u{200b}\n\u{1b}[31m\u{2066}cd";
    let registry = commands::registry();
    let id = registry.lookup("forward-char").unwrap();
    let head = |keys: &str, label: &str| Head {
        keys: keys.parse().unwrap(),
        label: label.to_owned(),
        action: HeadAction::Command(id),
        stay: None,
        count: None,
    };
    let mut menu = Definition::new("odd", "Odd").unwrap();
    menu.add_group(Some("One"), 1).unwrap();
    menu.add_head(head("a", crafted)).unwrap();
    menu.add_group(Some("Two"), 1).unwrap();
    menu.add_head(head("b", "plain")).unwrap();
    let mut menus = Menus::new();
    let odd = menus.id("odd").unwrap();
    menus.define(odd, menu).unwrap();
    let global = bindings::global_keymap(&registry);
    let mut d = Dispatcher::with(registry, global);
    d.set_menus(Some(menus));
    let mut user = Keymap::new();
    user.bind_menu(&"C-c o".parse::<KeySequence>().unwrap().0, odd)
        .unwrap();
    d.set_user_keymap(user);
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 100,
    });
    d.handle_keys(&mut editor, "C-c o".parse::<KeySequence>().unwrap().0);
    let (floats, ..) = drawn(&d, &editor);
    let content: Vec<_> = floats
        .iter()
        .filter(|(_, layer, ..)| *layer == Layer::FLOAT_CONTENT)
        .collect();
    for (i, a) in content.iter().enumerate() {
        for b in &content[i + 1..] {
            let (a, b) = (a.2, b.2);
            let apart = a.row + a.rows <= b.row
                || b.row + b.rows <= a.row
                || a.column + a.columns <= b.column
                || b.column + b.columns <= a.column;
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
    // The label goes to the renderer whole, as a span of its column's pane only, which boxes
    // what it cannot show and cuts what passes the pane's region.
    let holding: Vec<_> = content
        .iter()
        .filter(|(.., rows)| rows.iter().flatten().any(|(text, _)| text == crafted))
        .collect();
    assert_eq!(holding.len(), 1, "{content:?}");
    assert_eq!(holding[0].3[0][0].0, "One");
}

#[test]
fn the_toggles_float_shows_each_toggles_state_and_the_theme() {
    let mut d = Dispatcher::new();
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 100,
    });
    editor.set_themes(vec![("dusk", "dark"), ("light", "light")], 0);
    d.handle_keys(&mut editor, "C-c t".parse::<KeySequence>().unwrap().0);
    let (floats, ..) = drawn(&d, &editor);
    // Each column's rows as text.
    let rows: Vec<String> = floats
        .iter()
        .filter(|(_, layer, ..)| *layer == Layer::FLOAT_CONTENT)
        .flat_map(|(.., rows)| rows.iter())
        .map(|row| row.iter().map(|(text, _)| text.as_str()).collect())
        .collect();
    let row = |label: &str| {
        rows.iter()
            .find(|row| row.contains(label))
            .unwrap_or_else(|| panic!("no {label} in {rows:?}"))
    };
    assert!(rows.iter().any(|row| row.contains("Toggles")));
    for (label, check) in [
        ("whitespace", "[x]"),
        ("line numbers", "[ ]"),
        ("truncate lines", "[x]"),
        ("syntax", "[x]"),
    ] {
        assert!(row(label).contains(check), "{label}: {:?}", row(label));
    }
    assert!(!row("whitespace cleanup").contains('['));
    // The theme's note, in a column of its own, names the theme drawn now, padded.
    assert!(rows.iter().any(|row| row.contains("dusk ")), "{rows:?}");
}

/// The rows of the debugger's menu as `d` draws it, and where its panel is.
fn debug_menu(d: &Dispatcher, editor: &Editor) -> (Vec<String>, CellRect) {
    let (floats, ..) = drawn(d, editor);
    let rows = (floats.iter())
        .filter(|(_, layer, ..)| *layer == Layer::FLOAT_CONTENT)
        .flat_map(|(.., rows)| rows.iter())
        .map(|row| row.iter().map(|(text, _)| text.as_str()).collect())
        .collect();
    let layout = d.menu().map(|menu| {
        let area = editor.float_anchor(FloatFamily::List);
        let definition = menu.open().definition();
        if menu.open().is_strip() {
            menu::strip(definition, area).outer
        } else {
            menu::layout(definition, &oso_core::menu::Notes::default(), &[], 0, area).outer
        }
    });
    (rows, layout.unwrap())
}

/// Once one steps, the debugger's menu is one line at the bottom; `?` makes it whole, and it stays so for the
/// next step (ADR 0371).
#[test]
fn the_debuggers_menu_is_one_line_once_one_steps_until_asked_for_whole() {
    let mut d = Dispatcher::new();
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 100,
    });
    let mut keys = |editor: &mut Editor, keys: &str| {
        d.handle_keys(editor, keys.parse::<KeySequence>().unwrap().0);
        debug_menu(&d, editor)
    };
    let (rows, whole) = keys(&mut editor, "C-c b");
    assert!(rows.iter().any(|row| row.contains("next line")), "{rows:?}");
    assert!(whole.rows > 5);
    let (rows, line) = keys(&mut editor, "n");
    assert_eq!(
        rows,
        [
            "n next",
            "s into",
            "f out",
            "c continue",
            "z pause",
            "k quit",
            "? all"
        ]
    );
    let area = editor.float_anchor(FloatFamily::List);
    assert_eq!((line.row, line.rows), (area.row + area.rows - 1, 1));
    assert_eq!(keys(&mut editor, "s"), (rows.clone(), line));
    let (again, _) = keys(&mut editor, "?");
    assert!(again.iter().any(|row| row.contains("next line")));
    assert!(
        keys(&mut editor, "n").0.len() > rows.len(),
        "it stays whole"
    );
    assert_eq!(keys(&mut editor, "?").0, rows);
    let steps = editor.take_debug_requests().len();
    assert_eq!(steps, 3, "each step was asked for");
}

/// A key that the line has no room to name works all the same (ADR 0371).
#[test]
fn a_key_left_out_of_a_narrow_line_still_works() {
    let mut d = Dispatcher::new();
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 40,
    });
    d.handle_keys(&mut editor, "C-c b n".parse::<KeySequence>().unwrap().0);
    let (rows, _) = debug_menu(&d, &editor);
    assert_eq!(rows.first().map(String::as_str), Some("n next"));
    assert_eq!(rows.last().map(String::as_str), Some("? all"));
    assert!(!rows.iter().any(|row| row == "k quit"), "{rows:?}");
    editor.take_debug_requests();
    d.handle_keys(&mut editor, "k".parse::<KeySequence>().unwrap().0);
    assert!(matches!(
        editor.take_debug_requests()[..],
        [DebugRequest::Quit { .. }]
    ));
}

/// The line of a menu over a page cuts after the page's site, or names none (ADR 0313).
#[test]
fn a_line_that_names_the_page_s_site_names_it_whole_or_not_at_all() {
    use oso_core::buffer::PageLine;

    const SITE: &str = "a.line";
    let (d, mut editor) = opened();
    let page = editor.add_page_buffer("*web: a.line*");
    editor.show(page);
    editor.set_page_line(
        page,
        PageLine {
            origin: SITE.into(),
            ..PageLine::default()
        },
    );
    let menu = d.menu().unwrap();
    let mut cells = super::MenuCells::default();
    for (line, columns, shown) in [
        ("https  a.line/path", 18, None),
        ("https  a.line/path", 14, None),
        ("https  a.line/path", 13, Some("https  …/path")),
        ("https  a.line", 13, None),
        ("https  a.line", 12, Some("https  …")),
        ("nothing of it", 4, None),
    ] {
        cells.update(&editor, Some(&menu));
        cells.notes = crate::dispatch::Described::of_line(line);
        let at = cells.layout.as_mut().unwrap().line.as_mut().unwrap();
        at.columns = columns;
        assert_eq!(
            cells.line_without_its_site(&editor).as_deref(),
            shown,
            "{line} in {columns}"
        );
    }
}
