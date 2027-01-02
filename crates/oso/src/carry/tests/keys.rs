//! The keys each kind of entry in the restart's state is written with, pinned in `keys.txt`
//! with the version they were decided at, and a state with every one of them.
//!
//! Must not depend on: a window or the file system; a state is a plain value.
//!
//! An instance reads the state another build wrote, older or newer, and ignores a key it does
//! not know. So a key added, removed or given another meaning is a decision: either an older
//! reader may ignore it, or [`STATE_VERSION`] goes up, and an older build then refuses the
//! restart and says why. A key that guards what agents may see, or another security property,
//! always bumps it (REVIEW.md). This test fails on any change to the keys until `keys.txt` is
//! updated with that decision made.
//!
//! The state is written as the app writes it, by the writers in `carry`: the app hands them
//! values and sets no key itself, so a key it adds goes through one of them and shows here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use oso_core::buffer::{
    Baseline, Buffer, BufferId, ChangedBy, FileFacts, FileStamp, Start, Starts,
};
use oso_core::decode::{Encoding, FileInfo, LineEnding};
use oso_core::display_map::TabWidth;
use oso_core::editor::{AreaLayout, Editor};
use oso_core::frame::{Tiling, Way};
use oso_core::kill::Piece;
use oso_core::load::decode_all;
use oso_core::rope::Rope;
use oso_core::selection::{Goal, MarkActive, Selection, SelectionSet};
use oso_core::window::Scroll;
use serde_json::Value;

use super::super::format::DeviceEntry;
use super::super::format::PageEntry;
use super::super::format::device::add as add_devices;
use super::super::format::icons::{self, IconEntry};
use super::super::format::page::add as add_pages;
use super::super::letters::{self, CarriedLetter};
use super::super::native_carried::{self, CarriedAsk, NativeCarried, Turn};
use super::super::native_composers;
use super::super::native_drafts::{self, Draft};
use super::super::native_outputs;
use super::super::native_windows::{self, Shown};
use super::super::natives::{self, NativeResume, RemoteResume};
use super::super::notices::{self, CarriedNotice};
use super::super::reviews::{self, ReviewEntry};
use super::super::runs;
use super::super::terminals::{self, CarriedBridge, SessionState, TerminalState};
use super::super::wakes::{self, CarriedEnd, SpaceWakes};
use super::super::{
    Frame, STATE_VERSION, add_agent_restarts, add_float_at, add_float_last, area, export,
};
use super::absolute;
use crate::channel::protocol::mode::PermissionMode;
use crate::git::Id;
use crate::review::Scope;

/// The keys as decided, with the version they were decided at.
const PINNED: &str = include_str!("keys.txt");

/// A session id, as the record has them.
const SESSION: &str = "0123abcd-0123-4567-89ab-0123456789ab";

/// A state with every key the writers write: each entry kind with all its optional fields, as
/// the app's export puts them together. The frozen fixture of the newest version is this
/// state, printed by [`print_the_newest_fixture`].
pub(super) fn every_key() -> Value {
    let (editor, [scratch, terminal], pages) = editor_with_every_entry();
    let frame = Frame {
        position: Some((10, 20)),
        width: 800,
        height: 600,
    };
    let carried = Some((&[terminal][..], 0));
    let (mut state, _) =
        export(&editor, &[], Some(frame), &[], 1, carried, &[], None, &[]).unwrap();
    // What the app adds, in its order (`App::export_texts`, `export_done`, `export_state`).
    add_browser(&mut state, &pages);
    add_device(&mut state);
    add_terminal(&mut state);
    add_natives(&mut state, &editor, scratch);
    add_native_carried(&mut state);
    add_native_draft(&mut state);
    add_native_output(&mut state);
    add_float_at(&mut state, "bottom");
    add_float_last(
        &mut state,
        &[("plain".to_owned(), "*float-terminal*<2>".to_owned())],
    );
    add_agent_restarts(&mut state, true, Some("work"));
    // The reviews, which `export` adds from the editor's.
    add_reviews(&mut state);
    state
}

/// An editor with a file that carries everything a buffer can, beside a listing, with a
/// terminal and `*scratch*` below, a browser area of two pages, a third page, a kill, a history
/// and spaces off; and its `*scratch*` and terminal, and its pages.
fn editor_with_every_entry() -> (Editor, [BufferId; 2], Vec<BufferId>) {
    let mut editor = Editor::default();
    let scratch = editor.window().buffer();
    let file = editor.add_buffer(file_with_every_mark());
    editor.show(file);
    editor.set_wraps(file, true);
    editor.restore_positions(every_selection(), Scroll { start: 5, left: 1 });
    editor.split_window(Way::Across, true).unwrap();
    let listing = editor.add_listing(PathBuf::from(absolute("/fixture/src")));
    editor.show(listing);
    editor.split_window(Way::Down, true).unwrap();
    let terminal = editor.add_terminal_buffer("*terminal*");
    editor.show(terminal);
    editor.split_window(Way::Down, true).unwrap();
    editor.show(scratch);
    let pages: Vec<_> = ["*web*", "*web: b*", "*web: c*"]
        .into_iter()
        .map(|name| editor.add_page_buffer(name))
        .collect();
    let down = Tiling::Run {
        way: Way::Down,
        children: vec![(2, Tiling::Window), (1, Tiling::Window)],
    };
    editor.set_area_layout(&AreaLayout {
        pages: pages[..2].to_vec(),
        tiling: down,
        selected: Some(1),
        hidden: false,
    });
    editor.carry_kills(vec![vec![
        Piece::from(Rope::from("k1")),
        Piece::from(Rope::from("k2")),
    ]]);
    editor.carry_history("line", ["12".to_owned(), "3".to_owned()]);
    editor.set_spaces_on(false);
    editor.zoom_text_by(2);
    editor.choose_font(Some("Monaco"));
    (editor, [scratch, terminal], pages)
}

/// A file with unsaved text, all that was known of it, and every mark a buffer carries.
fn file_with_every_mark() -> Buffer {
    let path = PathBuf::from(absolute("/fixture/a.txt"));
    let stamp = |secs| FileStamp {
        identity: Some((7, 42)),
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
        len: 12,
        mode: 0o644,
    };
    let facts = FileFacts {
        info: FileInfo {
            bom: false,
            line_ending: LineEnding::Lf,
            ..FileInfo::default()
        },
        baseline: Some(Baseline {
            location: PathBuf::from(absolute("/fixture/real/a.txt")),
            file: Some(stamp(1_700_000_000)),
        }),
        changed_on_disk: true,
        save_over: Some(stamp(1_700_000_100)),
        own_spelling: Some(PathBuf::from(absolute("/fixture/A.txt"))),
    };
    let mut buffer = Buffer::visiting(path.clone());
    buffer.apply_carried(
        decode_all("line\n".repeat(20).as_bytes(), TabWidth::default()),
        facts,
    );
    buffer.judge_secret(Some(&[path]));
    buffer.mark_opened_by_agent();
    buffer.choose_encoding(Some(Encoding::Utf8));
    buffer.note_changed_by(ChangedBy::Agent);
    buffer.carry_waits(
        Starts::of(Start::ServerStart),
        Starts::of(Start::ServerSave),
    );
    buffer.carry_open_let_go();
    buffer
}

/// Selections with a mark, each kind of goal, and the region showing.
fn every_selection() -> SelectionSet {
    let at = |cursor, mark, goal| Selection {
        cursor,
        mark,
        goal: Some(goal),
    };
    let mut selections = SelectionSet::from_parts(
        vec![
            at(5, Some(2), Goal::Column(3)),
            at(11, None, Goal::Scaled(2)),
            at(17, None, Goal::LineEnd),
        ],
        0,
    )
    .unwrap();
    selections.set_mark_active(MarkActive::Active);
    selections
}

/// Adds a device's buffer that no window shows, as `App::carry_devices` does.
fn add_device(state: &mut Value) {
    let device = DeviceEntry {
        title: "*device: iPhone 17*".to_owned(),
        id: "0A1B2C3D-0000-4000-8000-00000000000A".to_owned(),
        emulator: false,
        process: None,
        name: "iPhone 17".to_owned(),
        system: "iOS 26.5".to_owned(),
        turned_on: true,
    };
    add_devices(state, &[(9000, device)]);
}

/// Adds the pages, one withheld and one the calendar's, another side's area and an icon, as
/// `App::export_texts` does.
fn add_browser(state: &mut Value, pages: &[BufferId]) {
    let page = |name: &str, withheld, calendar| PageEntry {
        name: name.to_owned(),
        address: format!("https://example.com/{}", name.len()),
        title: "Example".to_owned(),
        withheld,
        owners: vec!["plain".to_owned()],
        calendar,
    };
    add_pages(
        state,
        &[
            (pages[0].get(), page("*web*", true, false)),
            (pages[1].get(), page("*web: b*", false, true)),
            (pages[2].get(), page("*web: c*", false, false)),
        ],
    );
    let away = AreaLayout {
        pages: vec![pages[2]],
        tiling: Tiling::Window,
        selected: None,
        hidden: true,
    };
    area::add_away(state, &[("plain".to_owned(), away)]);
    let icon = IconEntry {
        host: "example.com".to_owned(),
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 255],
    };
    icons::add(state, vec![icons::icon_value(&icon)]);
}

/// Adds a terminal running a session with every field, its item after the others, as
/// `export_done` does.
fn add_terminal(state: &mut Value) {
    let item = state["items"].as_array().unwrap().len();
    state["items"].as_array_mut().unwrap().push(16.into());
    let session = SessionState {
        id: SESSION.to_owned(),
        name: "work".to_owned(),
        directory: PathBuf::from(absolute("/fixture/work")),
        root: Some(PathBuf::from(absolute("/fixture"))),
        parent: Some("4567abcd-0123-4567-89ab-0123456789ab".to_owned()),
        origin: Some("worktree".to_owned()),
        baseline: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
        pinned: true,
        changed: 3,
        launched_as: Some("work".to_owned()),
        bridge: Some(CarriedBridge {
            pid: 4100,
            started: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_200),
        }),
    };
    let entry = terminals::entry(&TerminalState {
        item,
        snapshot: true,
        name: "*terminal*".to_owned(),
        rows: 24,
        columns: 80,
        pid: Some(4200),
        started: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_300)),
        agent_reads: false,
        char_mode: true,
        session: Some(session),
        shell: Some(false),
        float: true,
        float_side: Some("plain".to_owned()),
        directory: Some(PathBuf::from(absolute("/fixture/notes"))),
        lines_dropped: 1200,
    })
    .unwrap();
    terminals::add(state, vec![entry], 4300, &[4000]);
}

/// Adds a native session to resume, connected to claude.ai and turned off there, whose
/// transcript `*scratch*` stands for in its window, as `App::add_natives` does.
fn add_natives(state: &mut Value, editor: &Editor, scratch: BufferId) {
    let resume = NativeResume {
        id: SESSION.to_owned(),
        mode: Some(PermissionMode::AcceptEdits),
        model: Some("model".to_owned()),
        effort: Some("high".to_owned()),
        remote: Some(RemoteResume {
            id: "remote".to_owned(),
            directory: absolute("/fixture/work"),
            place: (1, 2),
            repository: Some((3, 4)),
        }),
        driver: Some("driver".into()),
    };
    natives::add(state, &[resume]);
    natives::add_turned_off(state, &[SESSION.to_owned()]);
    let shown = Shown {
        id: SESSION.to_owned(),
        transcript: scratch,
    };
    native_windows::add(state, editor, &[shown]);
    // The wakes that wait, after the windows (ADR 0302, section 8).
    let end = CarriedEnd {
        worker: SESSION.to_owned(),
        name: "fix-login".to_owned(),
        state: "process_ended".to_owned(),
        exit: Some(1),
        resets: Some((14, 5)),
        took_ms: Some(42_000),
        cost_usd: Some(0.31),
        reported: Some(true),
        report: Some(2),
        ends: 1,
        wakes: true,
        barrier: false,
        goes_on: false,
    };
    let space = SpaceWakes {
        space: "0123456789abcdef0123456789abcdef".to_owned(),
        ends: vec![end],
        more: 0,
        more_wakes: false,
        sent_ago_ms: vec![10_000],
    };
    wakes::add(state, &[space]);
    // The messages of agents that wait (ADR 0370, section 7).
    let letter = CarriedLetter {
        worker: SESSION.to_owned(),
        from: SESSION.to_owned(),
        text: "fix".to_owned(),
    };
    letters::add(state, &[letter]);
    let notice = CarriedNotice {
        session: "00000000-0000-4000-8000-000000000001".into(),
        words: "ready".into(),
        failed: false,
        own: None,
        ago_ms: 1,
    };
    notices::add(state, &[notice]);
    runs::add(state, &[every_run()]);
}

/// A project's runs with every field (ADR 0361, step 8c).
fn every_run() -> runs::CarriedRuns {
    let one = || vec!["one".to_owned()];
    let row = runs::CarriedRow {
        file: "Cargo.toml".to_owned(),
        program: one(),
        words: one(),
        below: String::new(),
        tests: Some(one()),
        one: Some("adds".to_owned()),
        own: Some(vec![one()]),
        builds: Some("VARIABLE".to_owned()),
        then: Some("ctest".to_owned()),
        tests_in: Some("out".to_owned()),
    };
    let command = runs::CarriedCommand {
        text: "cargo test".to_owned(),
        kind: runs::CarriedKind::Row(Box::new(row)),
    };
    runs::CarriedRuns {
        root: PathBuf::from(absolute("/fixture")),
        directory: Some(PathBuf::from(absolute("/fixture"))),
        commands: vec![command.clone()],
        test: Some(command),
        agreed: vec![runs::CarriedAgreed {
            program: one(),
            own: Some(vec![one()]),
        }],
        builds: vec![runs::CarriedBuild {
            below: "a".to_owned(),
            build: "out".to_owned(),
            among: true,
        }],
    }
}

/// Adds a native session carried running (ADR 0281), its six items after the others.
fn add_native_carried(state: &mut Value) {
    let items = state["items"].as_array_mut().unwrap();
    let first = items.len();
    items.extend((0..6).map(|_| Value::from(8)));
    let started = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
    let carried = NativeCarried {
        resume: NativeResume {
            id: "89abcdef-0123-4567-89ab-0123456789ab".to_owned(),
            mode: Some(PermissionMode::Plan),
            model: Some("model".to_owned()),
            effort: Some("high".to_owned()),
            remote: None,
            driver: Some("driver".into()),
        },
        process: CarriedBridge {
            pid: 4400,
            started: started(1_700_000_300),
        },
        bridge: Some(CarriedBridge {
            pid: 4401,
            started: started(1_700_000_301),
        }),
        turn: Turn {
            running: true,
            ran_ms: Some(1500),
            compacting: false,
        },
        init: Some(first),
        control: Some(first + 1),
        todo: Some(first + 2),
        next_request: 7,
        asks: vec![CarriedAsk {
            request_id: "q1".to_owned(),
            item: first + 3,
        }],
        sent: vec![first + 4],
        steers: Vec::new(),
        background: 1,
        rest: Some(first + 5),
    };
    native_carried::add(state, vec![native_carried::entry(&carried).unwrap()]);
}

/// Adds the draft of a native session's hidden composer (ADR 0165, "Drafts across
/// `oso-restart`"), its item after the others, as `native_drafts` writes it.
fn add_native_draft(state: &mut Value) {
    let mut editor = Editor::default();
    let transcript = editor.add_native_session_buffer("*claude: s*");
    let mut composer = Buffer::from_text("*compose: s*", "draft");
    composer.set_mode(oso_core::buffer::Mode::Composer);
    let composer = editor.add_buffer(composer);
    editor.set_dock(
        transcript,
        oso_core::window::DockSlot::Composer,
        Some(composer),
    );
    let draft = Draft {
        id: SESSION.to_owned(),
        name: "s".to_owned(),
        composer,
    };
    native_composers::add(state, &editor, std::slice::from_ref(&draft));
    editor.set_dock_hidden(transcript, oso_core::window::DockSlot::Composer, true);
    let (mut entries, texts) = native_drafts::entries(&editor, Some(&[draft])).unwrap();
    let items = state["items"].as_array_mut().unwrap();
    entries[0]["item"] = Value::from(items.len());
    items.push(Value::from(texts[0].len()));
    native_drafts::add(state, entries);
}

/// Adds the output of a session's shell command that waits, and how many stay behind (ADR 0374), its item
/// after the others.
fn add_native_output(state: &mut Value) {
    let output = native_outputs::CarriedOutput {
        id: SESSION.to_owned(),
        command: "ls".to_owned(),
        run: true,
        said: "done".to_owned(),
        well: true,
        millis: 3,
        block: "It wrote: a".to_owned(),
        lines: vec!["a".to_owned()],
        more: false,
    };
    let mut texts = Vec::new();
    let mut entries = native_outputs::entries(&[output], &mut texts).unwrap();
    let items = state["items"].as_array_mut().unwrap();
    entries[0]["item"] = Value::from(items.len());
    items.push(Value::from(texts[0].len()));
    native_outputs::add(state, entries);
    native_outputs::add_held(state, 1);
}

/// Adds a review of each scope, with its slot and the window below it.
fn add_reviews(state: &mut Value) {
    let id = Id::parse(b"0123456789abcdef0123456789abcdef01234567").unwrap();
    let text = str::to_owned;
    let scopes = [
        Scope::Session {
            baseline: id.clone(),
        },
        Scope::Uncommitted,
        Scope::Staged,
        Scope::Unstaged,
        Scope::Branch { base: text("main") },
        Scope::Commit {
            revision: text("HEAD"),
        },
        Scope::Range {
            from: text("a"),
            to: text("b"),
        },
        Scope::PullRequest { number: 7 },
        Scope::Since {
            number: 7,
            from: id.clone(),
            to: id,
        },
    ];
    let reviews: Vec<ReviewEntry> = (scopes.into_iter())
        .map(|scope| ReviewEntry {
            root: PathBuf::from(absolute("/fixture")),
            scope,
            windows: vec![0],
            slot: Some(1),
            ask: Some(2),
        })
        .collect();
    reviews::add(state, &reviews);
}

/// The keys of each kind of entry in `value`, by the path to it: `buffers[]` for each buffer,
/// `buffers[].page` for a buffer's page. A layout's runs nest, so every node under a `layout`
/// counts as that layout.
fn kinds(value: &Value) -> BTreeMap<String, BTreeSet<String>> {
    fn walk(
        path: &str,
        value: &Value,
        merged: bool,
        into: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        match value {
            Value::Object(object) => {
                into.entry(path.to_owned())
                    .or_default()
                    .extend(object.keys().cloned());
                for (key, value) in object {
                    let (inner, merge) = if merged {
                        (path.to_owned(), true)
                    } else if path == "state" {
                        (key.clone(), key == "layout")
                    } else {
                        (format!("{path}.{key}"), key == "layout")
                    };
                    walk(&inner, value, merge, into);
                }
            }
            Value::Array(values) => {
                let inner = if merged {
                    path.to_owned()
                } else {
                    format!("{path}[]")
                };
                for value in values {
                    walk(&inner, value, merged, into);
                }
            }
            _ => {}
        }
    }
    let mut into = BTreeMap::new();
    walk("state", value, false, &mut into);
    into
}

/// `keys.txt`'s version and kinds.
fn pinned() -> (u64, BTreeMap<String, BTreeSet<String>>) {
    let mut version = None;
    let mut kinds = BTreeMap::new();
    let lines = (PINNED.lines()).filter(|line| !line.trim().is_empty() && !line.starts_with('#'));
    for line in lines {
        if let Some(number) = line.strip_prefix("version ") {
            version = Some(
                number
                    .trim()
                    .parse()
                    .expect("keys.txt's version is a number"),
            );
            continue;
        }
        let (kind, keys) = line.split_once(':').expect("a kind, a colon, its keys");
        let keys = keys.split_whitespace().map(str::to_owned).collect();
        kinds.insert(kind.trim().to_owned(), keys);
    }
    (version.expect("keys.txt names its version"), kinds)
}

/// `kinds` as `keys.txt` lists them.
fn listed(kinds: &BTreeMap<String, BTreeSet<String>>) -> String {
    let mut text = format!("version {STATE_VERSION}\n");
    for (kind, keys) in kinds {
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        text.push_str(&format!("{kind}: {}\n", keys.join(" ")));
    }
    text
}

#[test]
fn the_keys_each_entry_is_written_with_are_the_pinned_ones() {
    let (version, pinned) = pinned();
    let written = kinds(&every_key());
    let mut changes = Vec::new();
    for kind in pinned.keys().chain(written.keys()).collect::<BTreeSet<_>>() {
        let none = BTreeSet::new();
        let (was, now) = (
            pinned.get(kind).unwrap_or(&none),
            written.get(kind).unwrap_or(&none),
        );
        let added: Vec<&String> = now.difference(was).collect();
        let removed: Vec<&String> = was.difference(now).collect();
        if !added.is_empty() || !removed.is_empty() {
            changes.push(format!("  {kind}: added {added:?}, removed {removed:?}"));
        }
    }
    assert!(
        changes.is_empty(),
        "the keys the restart's state is written with changed:\n{}\n\
         Decide whether this needs a STATE_VERSION bump: an older build reading this state \
         ignores a key it does not know and takes its default. A key that guards what agents \
         may see, or another security property, always bumps it (REVIEW.md). Then update \
         crates/oso/src/carry/tests/keys.txt to:\n\n{}",
        changes.join("\n"),
        listed(&written)
    );
    assert_eq!(
        version, STATE_VERSION,
        "STATE_VERSION changed: update the version in crates/oso/src/carry/tests/keys.txt, \
         and add a frozen fixture of the new version under crates/oso/src/carry/tests/fixtures/"
    );
}

#[test]
fn the_state_with_every_key_reads_back() {
    let state = super::super::parse(&every_key()).unwrap();
    assert_eq!(state.buffers.len(), 8, "{:?}", state.buffers);
    assert_eq!(state.terminals.len(), 1);
    assert!(state.area.is_some());
    assert_eq!(state.reviews.len(), 9);
    assert!(state.runs == [every_run()]);
}

/// Prints the state with every key, which is the frozen fixture of the newest version:
/// `cargo test -p oso print_the_newest_fixture -- --ignored --nocapture`. Run it once, when
/// the version goes up, and keep what it printed as it was.
#[test]
#[ignore = "prints a fixture"]
#[expect(
    clippy::disallowed_macros,
    reason = "prints a fixture, by hand, once a version"
)]
fn print_the_newest_fixture() {
    println!("{}", serde_json::to_string_pretty(&every_key()).unwrap());
}
