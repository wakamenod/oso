//! Tests of what the rows of `C-x b` and `C-x k` say, as they are drawn (ADR 0330).
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these build the rows in memory.

use std::path::{Path, PathBuf};

use oso_core::buffer::{Baseline, Buffer, BufferId, Mode, PageLine, PageSecurity};
use oso_core::complete::PickedKind;
use oso_core::editor::Editor;
use oso_core::minibuffer::{PickedRows, Tone};
use oso_core::project::{Found, RootIdentity};
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

/// An editor of `columns` columns with no file, whose home directory is `/home/me`.
fn editor(columns: usize) -> Editor {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(40, columns));
    editor.set_home(Some(PathBuf::from("/home/me")));
    editor
}

/// `path` as an absolute path of this system, as Windows has none without a drive.
fn at(path: &str) -> String {
    if cfg!(windows) {
        format!("C:{}", path.replace('/', r"\"))
    } else {
        path.to_owned()
    }
}

/// [`editor`], with its home directory and its recent `files` as absolute paths of this system:
/// the list keeps no other.
fn remembering(columns: usize, files: &[&str]) -> Editor {
    let mut editor = editor(columns);
    editor.set_home(Some(PathBuf::from(at("/home/me"))));
    editor.remember_recent_files(files.iter().map(|path| PathBuf::from(at(path))));
    editor
}

/// Opens the file `path`, in the project at `root` if one is given.
fn open(editor: &mut Editor, path: &str, root: Option<&str>) -> BufferId {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.finish_empty();
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    buffer.set_baseline(Baseline {
        location: PathBuf::from(path),
        file: None,
    });
    let id = editor.add_buffer(buffer);
    if let Some(root) = root {
        editor.request_project(id);
        let request = editor.take_project_requests().pop().unwrap();
        let root = RootIdentity {
            path: PathBuf::from(root),
            identity: None,
        };
        let found = Found {
            root,
            worktree_of: None,
            checked_main: None,
        };
        editor.project_found(&request, Some(found));
    }
    id
}

/// A page's buffer named for `host`, whose header says `security`, or nothing yet.
fn page(editor: &mut Editor, host: &str, security: Option<PageSecurity>) {
    let id = editor.add_page_buffer(&format!("*web: {host}*"));
    if let Some(security) = security {
        let line = PageLine {
            security,
            origin: host.to_owned(),
            ..PageLine::default()
        };
        editor.set_page_line(id, line);
    }
}

/// The rows the prompt that `keys` open shows, as they are drawn, and what is coloured of each.
fn drawn(editor: &mut Editor, keys: &str) -> Vec<(String, String)> {
    send(&mut Dispatcher::new(), editor, keys);
    rows(editor)
}

/// The rows the prompt shows, as they are drawn, and what is coloured of each.
fn rows(editor: &Editor) -> Vec<(String, String)> {
    let columns = editor.prompt_layout().unwrap().regions.candidates.columns;
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let rows = PickedRows::of(candidates, 40, columns).unwrap();
    (candidates.shown(40))
        .map(|(_, candidate)| {
            let pieces = rows.pieces(candidate, candidates.query()).unwrap();
            let (mut text, mut lit) = (String::new(), String::new());
            for piece in pieces {
                let used = oso_core::minibuffer::cells_of(&text);
                text.push_str(&" ".repeat(piece.column - used));
                text.push_str(piece.text);
                if piece.tone == Tone::Match {
                    lit.push_str(piece.text);
                }
            }
            (text, lit)
        })
        .collect()
}

/// What the row of the buffer `name` says past its name, in a list just opened.
fn said(editor: &mut Editor, name: &str) -> String {
    let rows = drawn(editor, "C-x b");
    send(&mut Dispatcher::new(), editor, "C-g");
    let row = rows.iter().find(|(text, _)| text.starts_with(name));
    let (text, _) = row.unwrap_or_else(|| panic!("no {name} in {rows:?}"));
    text[name.len()..].trim_start().to_owned()
}

const WEATHER: Option<&str> = Some("/home/me/work/weather");

#[test]
fn a_file_s_row_says_its_place_from_its_project_or_from_home() {
    let mut editor = editor(140);
    open(
        &mut editor,
        "/home/me/work/weather/src/forecast/mod.rs",
        WEATHER,
    );
    open(
        &mut editor,
        "/home/me/work/weather/src/radar/mod.rs",
        WEATHER,
    );
    open(&mut editor, "/home/me/work/weather/LICENSE", WEATHER);
    open(&mut editor, "/home/me/notes/todo.md", None);
    assert_eq!(
        said(&mut editor, "mod.rs<forecast>"),
        "weather/src/forecast"
    );
    assert_eq!(said(&mut editor, "mod.rs<radar>"), "weather/src/radar");
    assert_eq!(said(&mut editor, "LICENSE"), "weather");
    assert_eq!(said(&mut editor, "todo.md"), "~/notes");
    assert_eq!(said(&mut editor, "*scratch*"), "no file");
    assert_eq!(said(&mut editor, "*Messages*"), "log");
    // `C-x k` says the same.
    let killing = drawn(&mut editor, "C-x k");
    assert!(
        killing
            .iter()
            .any(|(row, _)| row.ends_with("  weather/src/radar"))
    );
}

#[test]
fn two_open_projects_of_one_name_are_told_apart() {
    let mut editor = editor(140);
    open(
        &mut editor,
        "/home/me/work/api/a.rs",
        Some("/home/me/work/api"),
    );
    assert_eq!(said(&mut editor, "a.rs"), "api");
    open(
        &mut editor,
        "/home/me/old/api/b.rs",
        Some("/home/me/old/api"),
    );
    assert_eq!(said(&mut editor, "a.rs"), "~/work/api");
    assert_eq!(said(&mut editor, "b.rs"), "~/old/api");
}

#[test]
fn a_modified_buffer_s_row_keeps_its_mark_however_narrow() {
    for columns in [60, 140] {
        let mut editor = editor(columns);
        let name = "二〇二六年度気象観測計画の見直しに関する打ち合わせの議事録と宿題.md";
        let path = format!("/home/me/work/weather/docs/{name}");
        let id = open(&mut editor, &path, WEATHER);
        let edit = oso_core::buffer::Replacement {
            range: 0..0,
            text: "x",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        let rows = drawn(&mut editor, "C-x b");
        let row = rows
            .iter()
            .find(|(row, _)| row.starts_with("二〇二六"))
            .unwrap();
        assert!(row.0.contains("宿題.md ●  "), "{rows:?}");
        assert!(row.0.ends_with("  weather/docs"), "{rows:?}");
    }
}

#[test]
fn every_page_s_row_says_whether_it_is_secure_and_one_not_known_never_reads_as_secure() {
    let words = [
        (Some(PageSecurity::Https), "https"),
        (Some(PageSecurity::NotSecure), "not secure"),
        (
            Some(PageSecurity::CertificateRefused),
            "certificate refused",
        ),
        (Some(PageSecurity::Failed), "failed"),
        (Some(PageSecurity::Ended), "ended"),
        (Some(PageSecurity::Unsaid), "security not known"),
        (None, "security not known"),
    ];
    for columns in [44, 60, 140] {
        for (security, word) in words {
            let mut editor = editor(columns);
            page(&mut editor, "printer.example", security);
            let said = said(&mut editor, "*web: ");
            assert!(said.ends_with(&format!(" · {word}")), "{columns}: {said:?}");
            assert_eq!(
                said.contains("https"),
                security == Some(PageSecurity::Https)
            );
        }
    }
}

#[test]
fn a_narrow_row_shows_a_page_s_site_whole_or_not_at_all() {
    let site = "bank.example.evil.example";
    for columns in 20..100 {
        let mut editor = editor(columns);
        page(&mut editor, site, None);
        page(&mut editor, site, None);
        editor.add_page_buffer("*web*");
        editor.add_page_text_buffer(&format!("*Page: {site}*"));
        for (row, _) in drawn(&mut editor, "C-x b") {
            assert!(
                row.contains(site) || !row.contains("evil") && !row.contains("bank"),
                "{row:?}"
            );
        }
    }
}

#[test]
fn no_file_directory_or_page_reads_as_a_page_oso_says_is_secure() {
    let spoof = "web page · https";
    let mut editor = editor(140);
    let root = format!("/home/me/{spoof}");
    open(&mut editor, &format!("{root}/index.html"), Some(&root));
    open(&mut editor, &format!("/home/me/x/a.md  {spoof}"), None);
    page(&mut editor, &format!("a  {spoof}"), None);
    assert_eq!(said(&mut editor, "index.html"), format!("~/{spoof}"));
    assert!(said(&mut editor, "a.md").ends_with("  ~/x"));
    assert!(said(&mut editor, "*web: a").ends_with("*  web page · security not known"));
}

#[test]
fn an_ampersand_still_narrows_by_mode_and_shows_why() {
    let mut editor = editor(140);
    open(&mut editor, "/home/me/work/weather/src/rain.rs", WEATHER);
    open(&mut editor, "/home/me/work/weather/README.md", WEATHER);
    page(
        &mut editor,
        "printer.example",
        Some(PageSecurity::NotSecure),
    );
    let rows = drawn(&mut editor, "C-x b & r u s t");
    let row = ("rain.rs  Rust  ~/work/weather/src/rain.rs", "Rust");
    assert_eq!(rows, [(row.0.to_owned(), row.1.to_owned())]);
    send(&mut Dispatcher::new(), &mut editor, "C-g");
    let rows = drawn(&mut editor, "C-x b & s e c u r e");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(
        rows[0].0.ends_with("Page  web page · not secure"),
        "{rows:?}"
    );
    assert_eq!(rows[0].1, "secure");
}

#[test]
fn a_recent_file_is_drawn_name_first_and_a_match_before_its_place_shows_it_whole() {
    let recent = "/home/me/work/weather/docs/design.md";
    let mut editor = remembering(140, &[recent]);
    let root = at("/home/me/work/weather");
    open(
        &mut editor,
        &at("/home/me/work/weather/src/rain.rs"),
        Some(&root),
    );
    assert_eq!(said(&mut editor, "design.md"), "weather/docs · not open");
    let mut dispatcher = Dispatcher::new();
    send(&mut dispatcher, &mut editor, "C-x b w o r k");
    let rows = rows(&editor);
    let row = "design.md  ~/work/weather/docs · not open";
    assert_eq!(rows, [(row.to_owned(), "work".to_owned())]);
    // The row's text is the path still, and `RET` opens it.
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let text = candidates.selected_candidate().unwrap().text();
    assert_eq!(text, "~/work/weather/docs/design.md");
    send(&mut dispatcher, &mut editor, "RET");
    let asked = editor.take_asked_visits();
    assert_eq!(asked[0].path, Path::new(&at(recent)));
}

#[test]
fn c_x_c_r_says_the_place_and_open_which_goes_first_on_a_narrow_row() {
    let path = "/home/me/work/weather/src/forecast/projection/rain.rs";
    let place = "weather/src/forecast/projection";
    for (columns, said) in [(140, format!("{place} · open")), (48, place.to_owned())] {
        let mut editor = remembering(columns, &[path, "/home/me/notes/todo.md"]);
        open(&mut editor, &at(path), Some(&at("/home/me/work/weather")));
        let rows = drawn(&mut editor, "C-x C-r");
        let row = |name: &str| rows.iter().find(|(row, _)| row.starts_with(name)).unwrap();
        assert_eq!(row("rain.rs").0["rain.rs".len()..].trim(), said);
        assert!(row("todo.md").0.ends_with("  ~/notes"), "{rows:?}");
    }
}

#[test]
fn a_session_a_terminal_and_a_listing_say_what_they_are() {
    let mut editor = editor(140);
    open(&mut editor, "/home/me/work/weather/src/rain.rs", WEATHER);
    let session = editor.add_native_session_buffer("*claude: s*");
    editor.set_buffer_directory(session, PathBuf::from("/home/me/work/weather"));
    assert_eq!(said(&mut editor, "*claude: s*"), "session · weather");
    let keys = editor.add_internal_buffer("*Review keys*", Mode::Fundamental);
    editor.show(keys);
    let rows = drawn(&mut editor, "C-x k");
    assert_eq!(
        rows[0].0.split("  ").last(),
        Some("Fundamental"),
        "{rows:?}"
    );
}

/// The kind of each row of the list that `keys` open, by the row's text.
fn kinds(editor: &mut Editor, keys: &str) -> Vec<(String, Option<PickedKind>)> {
    send(&mut Dispatcher::new(), editor, keys);
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    let rows = (candidates.shown(40))
        .map(|(_, candidate)| (candidate.text().to_owned(), candidate.kind()))
        .collect();
    send(&mut Dispatcher::new(), editor, "C-g");
    rows
}

#[test]
fn every_row_that_picks_a_buffer_or_a_file_has_a_kind_and_the_other_lists_have_none() {
    let mut editor = remembering(140, &["/home/me/notes/todo.md"]);
    open(&mut editor, "/home/me/work/weather/src/rain.rs", WEATHER);
    editor.add_native_session_buffer("*claude: s*");
    page(&mut editor, "printer.example", None);
    for keys in ["C-x b", "C-x k"] {
        let rows = kinds(&mut editor, keys);
        assert!(rows.iter().all(|(_, kind)| kind.is_some()), "{rows:?}");
        let expected = [
            ("rain.rs", PickedKind::File),
            ("*scratch*", PickedKind::File),
            ("*claude: s*", PickedKind::Session),
            ("*web: printer.example*", PickedKind::Page),
            ("*Messages*", PickedKind::List),
        ];
        for (name, kind) in expected {
            let row = rows.iter().find(|(text, _)| text == name);
            assert_eq!(row.unwrap().1, Some(kind), "{keys}: {name}");
        }
    }
    let recent = kinds(&mut editor, "C-x b").pop().unwrap();
    assert_eq!(
        recent,
        ("~/notes/todo.md".to_owned(), Some(PickedKind::File))
    );
    let recent = kinds(&mut editor, "C-x C-r");
    assert!(!recent.is_empty());
    let file = |(_, kind): &(String, Option<PickedKind>)| *kind == Some(PickedKind::File);
    assert!(recent.iter().all(file), "{recent:?}");
    let commands = kinds(&mut editor, "M-x");
    assert!(commands.iter().all(|(_, kind)| kind.is_none()));
}

#[test]
fn a_row_that_says_it_may_hold_secrets_keeps_its_mark() {
    let mut editor = editor(140);
    page(&mut editor, "printer.example", None);
    let rows = kinds(&mut editor, "C-x b");
    assert!(rows.iter().any(|(_, kind)| *kind == Some(PickedKind::Page)));
    send(&mut Dispatcher::new(), &mut editor, "C-x b");
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    for (_, candidate) in candidates.shown(40) {
        let said = candidate.saying("may hold secrets");
        assert_eq!(said.kind(), candidate.kind());
    }
}
