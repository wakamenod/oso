//! Frozen states of each version this build reads, in `fixtures/`, each read with what that
//! version meant: a state an older build wrote still comes back as it did, and one a newer build
//! wrote comes back the same with keys it does not know. `fixtures/README.md` says how each was
//! made. A fixture is never changed: a new version gets a new one.
//!
//! Must not depend on: a window or the file system; the fixtures are compiled in.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use oso_core::buffer::ChangedBy;
use oso_core::decode::LineEnding;
use oso_core::frame::{Tiling, Way};
use oso_core::selection::{Goal, MarkActive, Selection};
use oso_core::window::Scroll;
use serde_json::{Value, json};

use super::super::{Frame, STATE_VERSION, State, parse};
use super::absolute;

/// The fixture of each version, by its file's name.
const FIXTURES: [(&str, &str); 6] = [
    ("v2", include_str!("fixtures/v2.json")),
    ("v3", include_str!("fixtures/v3.json")),
    ("v4", include_str!("fixtures/v4.json")),
    ("v5-early", include_str!("fixtures/v5-early.json")),
    ("v5", include_str!("fixtures/v5.json")),
    ("v6", include_str!("fixtures/v6.json")),
];

/// The fixture `name` as a value, its paths absolute on this system.
fn fixture(name: &str) -> Value {
    let (_, text) = FIXTURES.iter().find(|(n, _)| *n == name).unwrap();
    let text = if cfg!(windows) {
        text.replace("\"/fixture", "\"C:/fixture")
    } else {
        (*text).to_owned()
    };
    serde_json::from_str(&text).unwrap()
}

fn read(name: &str) -> State {
    parse(&fixture(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
}

fn path(path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(absolute(path)))
}

/// The defaults a state from before each later field comes back with.
fn assert_none_of_version_5(state: &State) {
    assert_eq!(state.order, Vec::<usize>::new());
    assert!(!state.spaces_off);
    assert!(state.reviews.is_empty() && state.area.is_none() && state.areas.is_empty());
    assert!(state.icons.is_empty() && state.native_resumes.is_empty());
    assert_eq!(state.native_remote_off, Ok(Vec::new()));
    assert!(state.native_windows.is_empty());
    assert_eq!(state.float_at, None);
    assert!(!state.agent_restarts_ask && state.restarted_by.is_none());
    assert!(state.buffers.iter().all(|buffer| {
        buffer.page.is_none()
            && buffer.listing.is_none()
            && buffer.changed_by.is_none()
            && buffer.waits == Default::default()
    }));
}

#[test]
fn every_version_this_build_reads_has_a_fixture() {
    for version in 2..=STATE_VERSION {
        let name = format!("v{version}");
        let (_, text) = (FIXTURES.iter().find(|(n, _)| *n == name))
            .unwrap_or_else(|| panic!("no fixture of version {version} in carry/tests/fixtures"));
        let state: Value = serde_json::from_str(text).unwrap();
        assert_eq!(state["version"], version, "{name}");
    }
}

#[test]
fn a_version_2_state_comes_back_with_one_window_its_top_a_row() {
    let state = read("v2");
    assert_eq!(state.export, 3);
    assert_eq!(
        state.paths(),
        [None, path("/fixture/a.txt"), path("/fixture/b.txt")]
    );
    let carried = state.buffers[1].carried.as_ref().unwrap();
    assert_eq!(carried.item, 0);
    assert_eq!(carried.facts.info.line_ending, LineEnding::Crlf);
    let baseline = carried.facts.baseline.as_ref().unwrap();
    assert_eq!(baseline.location, path("/fixture/real/a.txt").unwrap());
    let file = baseline.file.unwrap();
    assert_eq!(file.identity, Some((7, 42)));
    assert_eq!(
        file.modified,
        SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 5)
    );
    assert!(state.buffers[1].opened_by_agent);
    assert_eq!(state.windows.layout, Tiling::Window);
    let window = state.window();
    assert_eq!(window.shown, 1);
    assert!(window.top_is_row, "before version 3 the top was a row");
    assert_eq!(window.scroll, Scroll { start: 3, left: 0 });
    let selections: Vec<Selection> = window.selections.iter().copied().collect();
    assert_eq!(
        selections,
        [
            Selection {
                cursor: 4,
                mark: Some(1),
                goal: Some(Goal::Column(3)),
            },
            Selection {
                cursor: 7,
                mark: None,
                goal: Some(Goal::LineEnd),
            },
        ]
    );
    assert_eq!(window.selections.primary_index(), 1);
    assert_eq!(window.selections.mark_active(), MarkActive::Active);
    assert_eq!(
        window.selections.mark_ring().iter().collect::<Vec<_>>(),
        [2]
    );
    assert_eq!(
        state.pending_keys,
        "C-x".parse::<oso_core::key::KeySequence>().unwrap().0
    );
    assert_eq!(state.theme.as_deref(), Some("dark"));
    assert_eq!(
        state.frame,
        Some(Frame {
            position: None,
            width: 800,
            height: 600,
        })
    );
    assert_eq!(
        (state.kills[0].item, &state.kills[0].pieces[..]),
        (1, &[2, 2][..])
    );
    assert_eq!(state.histories[0].name, "line");
    assert_eq!(
        (state.visual_aids, state.font_lock, state.electric_indent),
        (None, None, None)
    );
    assert!(state.terminals.is_empty() && state.follows.is_empty());
    assert_none_of_version_5(&state);
}

#[test]
fn a_version_3_state_comes_back_with_its_top_an_offset_and_its_visual_aids() {
    let state = read("v3");
    let window = state.window();
    assert_eq!(window.shown, 2);
    assert!(!window.top_is_row);
    assert_eq!(window.scroll, Scroll { start: 32, left: 2 });
    assert!(state.buffers[2].wraps && !state.buffers[1].wraps);
    assert!(state.buffers[1].carried.as_ref().unwrap().facts.info.bom);
    let aids = state.visual_aids.unwrap();
    assert!(!aids.whitespace && aids.current_line && aids.flash && aids.line_numbers);
    assert_eq!(state.theme.as_deref(), Some("light"));
    assert_eq!(state.frame.unwrap().position, Some((10, 20)));
    assert_eq!(state.windows.layout, Tiling::Window);
    assert_none_of_version_5(&state);
}

#[test]
fn a_version_4_state_comes_back_with_every_window_and_its_layout() {
    let state = read("v4");
    let shown: Vec<usize> = state.windows.windows.iter().map(|w| w.shown).collect();
    assert_eq!(shown, [1, 2, 0]);
    assert_eq!(
        state.windows.layout,
        Tiling::Run {
            way: Way::Across,
            children: vec![
                (41, Tiling::Window),
                (
                    40,
                    Tiling::Run {
                        way: Way::Down,
                        children: vec![(12, Tiling::Window), (12, Tiling::Window)],
                    }
                ),
            ],
        }
    );
    assert_eq!(state.windows.selected, 1);
    assert_eq!(
        (state.font_lock, state.electric_indent, state.electric_pair),
        (Some(false), Some(false), None)
    );
    assert_eq!(state.frame, None);
    assert!(state.terminals.is_empty());
    assert_none_of_version_5(&state);
}

#[test]
fn an_early_version_5_state_comes_back_with_its_terminal() {
    let state = read("v5-early");
    assert_eq!(state.buffers[2].terminal, Some(0));
    assert!(state.buffers[1].opened_by_agent);
    let terminal = &state.terminals[0];
    assert_eq!((terminal.item, terminal.snapshot), (0, true));
    assert_eq!(
        (terminal.rows, terminal.columns, terminal.pid),
        (24, 80, Some(4200))
    );
    assert!(terminal.agent_reads && !terminal.char_mode);
    assert_eq!(
        terminal.shell, None,
        "a state from before says only if it ran a session"
    );
    assert!(!terminal.is_shell(), "it ran a session");
    assert!(!terminal.float);
    let session = terminal.session.as_ref().unwrap();
    assert_eq!(session.directory, path("/fixture/work").unwrap());
    assert_eq!(
        (session.origin.as_deref(), session.launched_as.as_deref()),
        (None, None)
    );
    assert_eq!(session.bridge, None);
    assert_eq!(state.follows, [4000, 4300]);
    assert_none_of_version_5(&state);
}

/// The last version 5 states, as this build's writer wrote them before version 6, are read as
/// they were meant, every page's `withheld` with them.
#[test]
fn a_late_version_5_state_comes_back_whole() {
    let state = read("v5");
    let pages: Vec<(&str, bool, bool)> = (state.buffers.iter())
        .filter_map(|buffer| buffer.page.as_ref())
        .map(|page| (page.name.as_str(), page.withheld, page.calendar))
        .collect();
    assert_eq!(
        pages,
        [
            ("*web*", true, false),
            ("*web: b*", false, true),
            ("*web: c*", false, false),
        ]
    );
    let file = &state.buffers[1];
    assert_eq!(file.changed_by, Some(ChangedBy::Agent));
    assert!(file.opened_by_agent && file.wraps && file.waits.open_let_go);
    let facts = &file.carried.as_ref().unwrap().facts;
    assert!(facts.changed_on_disk && facts.save_over.is_some());
    assert_eq!(facts.own_spelling, path("/fixture/A.txt"));
    assert!(state.buffers[2].listing.is_some());
    assert_eq!(state.buffers[3].terminal, Some(0));
    assert!(state.spaces_off);
    let area = state.area.as_ref().unwrap();
    assert_eq!(
        (area.windows.len(), area.selected, area.hidden),
        (2, Some(1), false)
    );
    assert_eq!(state.areas.len(), 1);
    assert_eq!(state.areas[0].0, "plain");
    assert_eq!(state.icons.len(), 1);
    assert_eq!(state.native_resumes.len(), 1);
    assert_eq!(state.native_remote_off.as_ref().map(Vec::len), Ok(1));
    assert_eq!(state.native_windows.len(), 1);
    assert_eq!(state.float_at.as_deref(), Some("bottom"));
    assert!(state.agent_restarts_ask);
    assert_eq!(state.restarted_by.as_deref(), Some("work"));
    assert_eq!(state.reviews.len(), 9);
    let terminal = &state.terminals[0];
    assert_eq!((terminal.shell, terminal.char_mode), (Some(false), true));
    assert!(terminal.session.as_ref().unwrap().bridge.is_some());
    assert_eq!(state.follows, [4000, 4300]);
    assert_eq!(state.windows.windows.len(), 4);
}

/// Version 6 is the last version 5's shape, and reads the same.
#[test]
fn a_version_6_state_reads_as_the_last_version_5_did() {
    assert_eq!(read("v6"), read("v5"));
}

/// From version 6 on a page says whether it is withheld, and a state with a page that does not
/// is refused, so that nothing reads it as not withheld. A version 5 page that does not say was
/// never withheld: only an instance from before withheld pages wrote one.
#[test]
fn a_page_that_does_not_say_whether_it_is_withheld_is_refused_from_version_6() {
    for name in ["v5", "v6"] {
        let mut state = fixture(name);
        let page = (state["buffers"].as_array_mut().unwrap().iter_mut())
            .find(|buffer| buffer["page"]["withheld"] == true)
            .unwrap();
        page["page"].as_object_mut().unwrap().remove("withheld");
        match name {
            "v6" => {
                let error = parse(&state).unwrap_err();
                assert!(error.contains("withheld"), "{error}");
            }
            _ => {
                let state = parse(&state).unwrap();
                let page = state.buffers.iter().find_map(|b| b.page.as_ref()).unwrap();
                assert!(!page.withheld);
            }
        }
    }
}

/// Adds a key no build writes to every object in `value` but a layout's nodes, whose shape is
/// exact.
fn with_unknown_keys(value: &mut Value, key: &str) {
    match value {
        Value::Object(object) => {
            for (name, value) in object.iter_mut() {
                if name != "layout" {
                    with_unknown_keys(value, name);
                }
            }
            object.insert("a_key_from_a_newer_build".to_owned(), json!({ "x": [1] }));
        }
        Value::Array(values) if key != "layout" => {
            for value in values {
                with_unknown_keys(value, key);
            }
        }
        _ => {}
    }
}

/// A key a newer build added, which this one does not know, is ignored wherever it is, so that a
/// newer build's state of a version this one reads comes back as this one knows it. Only a
/// layout's nodes are exact, and refuse one.
#[test]
fn a_key_this_build_does_not_know_is_ignored_but_in_a_layout() {
    for (name, _) in FIXTURES {
        let mut state = fixture(name);
        with_unknown_keys(&mut state, "");
        assert_eq!(
            parse(&state).unwrap_or_else(|why| panic!("{name}: {why}")),
            read(name),
            "{name}"
        );
    }
    let mut state = fixture("v6");
    state["layout"]["a_key_from_a_newer_build"] = json!(1);
    assert!(parse(&state).is_err(), "a layout's node is exact");
}

#[test]
fn a_state_of_a_version_this_build_does_not_read_is_refused_and_says_which_it_reads() {
    let mut state = fixture("v6");
    state["version"] = json!(STATE_VERSION + 1);
    let error = parse(&state).unwrap_err();
    assert!(
        error.contains(&format!("reads versions 2 to {STATE_VERSION}")),
        "{error}"
    );
}
