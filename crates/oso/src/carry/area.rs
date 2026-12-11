//! The browser area as a restart carries it (ADR 0234): the front spaces mode's, as `area`, its
//! windows in order, each by the id of a buffer of the state, which a page entry makes again
//! (ADR 0206, B2c), their layout as the person split them (2026-12-07), the selected one's
//! place if the area held the selection, and whether it was hidden.
//!
//! Must not depend on: `app`; this only writes and reads the state.
//!
//! - The other sides' areas (ADR 0253) go as `areas`, each with its side's key, the space's id,
//!   `plain` or `none`, which the host reads; they hold no selection. An instance from before
//!   ignores them.
//! - It never refuses a restart: a state without it, or with one this build cannot read, brings
//!   no area, and its pages come back as buffers no window shows.
//! - A window whose buffer the state does not have is left out, as is one whose page was not
//!   carried, and those left share the rows evenly.

use oso_core::editor::{AreaLayout, Editor};
use oso_core::frame::Tiling;
use serde_json::{Map, Value, json};

use super::layout::{MAX_WINDOWS, layout_state, parse_layout};

/// The browser area to lay out again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaEntry {
    /// Each window's buffer, by its place among the state's buffers, in the windows' order;
    /// none for a buffer the state does not have.
    pub windows: Vec<Option<usize>>,
    /// Their layout.
    pub layout: Tiling,
    /// The selected window's place among them.
    pub selected: Option<usize>,
    pub hidden: bool,
}

/// The most areas of other sides read: a space's each, and spaces off's and no space's.
const MAX_AWAY: usize = 300;

/// The most windows the other sides' areas have together: past it the rest are left out, so
/// that a restart's state cannot make the new instance lay out windows without end.
const MAX_AWAY_WINDOWS: usize = 4 * MAX_WINDOWS;

/// The front side's browser area as the state keeps it, if it has a window.
pub(super) fn state(editor: &Editor) -> Option<Value> {
    editor.area_layout().map(|area| layout_value(&area))
}

/// `area` as the state keeps it.
pub(super) fn layout_value(area: &AreaLayout) -> Value {
    let windows: Vec<u64> = area.pages.iter().map(|page| page.get()).collect();
    json!({
        "windows": windows,
        "layout": layout_state(&area.tiling, &mut 0),
        "selected": area.selected,
        "hidden": area.hidden,
    })
}

/// Adds the other sides' areas to `state`, each with its side's key (ADR 0253); nothing when
/// there are none. Their pages are among the state's buffers once the pages are carried.
pub fn add_away(state: &mut Value, away: &[(String, AreaLayout)]) {
    let areas: Vec<Value> = (away.iter().take(MAX_AWAY))
        .map(|(side, area)| {
            let mut value = layout_value(area);
            value["side"] = json!(side);
            value
        })
        .collect();
    if !areas.is_empty() {
        state["areas"] = Value::Array(areas);
    }
}

/// The other sides' areas `state` carries, by their sides' keys: each this build can read, the
/// others left out and logged.
pub(super) fn parse_away(
    state: &Map<String, Value>,
    buffers: &[Value],
) -> Vec<(String, AreaEntry)> {
    let Some(areas) = state.get("areas").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut skipped = 0_usize;
    let mut room = MAX_AWAY_WINDOWS;
    let read = (areas.iter().take(MAX_AWAY))
        .filter_map(|area| {
            let side = area
                .get("side")
                .and_then(Value::as_str)
                .filter(|side| side.len() <= 64);
            let windows = (area.get("windows").and_then(Value::as_array)).map_or(0, Vec::len);
            let fits = windows <= room;
            room = room.saturating_sub(windows);
            let read = side.filter(|_| fits).zip(parse_area(area, buffers).ok());
            skipped += usize::from(read.is_none());
            read.map(|(side, area)| (side.to_owned(), area))
        })
        .collect();
    if skipped > 0 {
        log::warn!("{skipped} browser areas of other sides are not taken over");
    }
    read
}

/// The browser area `state` carries, with `buffers` its buffers as written, if it carries one
/// this build can read.
pub(super) fn parse(state: &Map<String, Value>, buffers: &[Value]) -> Option<AreaEntry> {
    let area = state.get("area").filter(|area| !area.is_null())?;
    match parse_area(area, buffers) {
        Ok(area) => Some(area),
        Err(why) => {
            log::warn!("the browser area is not taken over: {why}");
            None
        }
    }
}

fn parse_area(area: &Value, buffers: &[Value]) -> Result<AreaEntry, String> {
    let area = area.as_object().ok_or("the area is not an object")?;
    let windows = (area.get("windows").and_then(Value::as_array))
        .filter(|windows| (1..=MAX_WINDOWS).contains(&windows.len()))
        .ok_or_else(|| format!("the area has not from 1 to {MAX_WINDOWS} windows"))?;
    let windows: Vec<Option<usize>> = (windows.iter())
        .map(|id| buffers.iter().position(|entry| entry.get("id") == Some(id)))
        .collect();
    let layout = parse_layout(
        area.get("layout").ok_or("the area has no layout")?,
        &mut 0,
        0,
    )?;
    if layout.windows() != windows.len() {
        return Err("the area's layout does not hold its windows".into());
    }
    let selected = match area.get("selected") {
        None | Some(Value::Null) => None,
        Some(at) => Some(
            (at.as_u64().and_then(|at| usize::try_from(at).ok()))
                .filter(|&at| at < windows.len())
                .ok_or("the area's selected window is not one of its own")?,
        ),
    };
    let hidden = match area.get("hidden") {
        None => false,
        Some(hidden) => hidden
            .as_bool()
            .ok_or("the area's hidden is not a boolean")?,
    };
    Ok(AreaEntry {
        windows,
        layout,
        selected,
        hidden,
    })
}

#[cfg(test)]
mod tests {
    use oso_core::editor::AreaLayout;
    use oso_core::frame::{Tiling, Way};
    use serde_json::json;

    use super::{AreaEntry, parse, state};

    fn buffers() -> Vec<serde_json::Value> {
        vec![
            json!({ "id": 3, "path": null }),
            json!({ "id": 7, "path": null }),
        ]
    }

    fn read(area: serde_json::Value) -> Option<AreaEntry> {
        let state = json!({ "area": area });
        parse(state.as_object().unwrap(), &buffers())
    }

    #[test]
    fn an_area_is_read_whole_and_a_bad_one_brings_none() {
        let area = read(json!({
            "windows": [7, 3, 9],
            "layout": { "down": [
                { "weight": 2, "window": 0 },
                { "weight": 1, "window": 1 },
                { "weight": 1, "window": 2 },
            ] },
            "selected": 1,
            "hidden": false,
        }));
        let down = Tiling::Run {
            way: Way::Down,
            children: vec![
                (2, Tiling::Window),
                (1, Tiling::Window),
                (1, Tiling::Window),
            ],
        };
        assert_eq!(
            area,
            Some(AreaEntry {
                windows: vec![Some(1), Some(0), None],
                layout: down,
                selected: Some(1),
                hidden: false,
            })
        );
        let one = json!({ "windows": [3], "layout": { "window": 0 }, "hidden": true });
        assert!(read(one).is_some_and(|area| area.hidden && area.selected.is_none()));
        for bad in [
            json!([]),
            json!({ "windows": [], "layout": { "window": 0 } }),
            json!({ "windows": [3, 7], "layout": { "window": 0 } }),
            json!({ "windows": [3], "layout": { "window": 0 }, "selected": 1 }),
            json!({ "windows": [3], "layout": { "window": 0 }, "hidden": "yes" }),
            json!({ "windows": [3] }),
        ] {
            assert_eq!(read(bad.clone()), None, "{bad}");
        }
        let state = json!({ "buffers": [] });
        assert_eq!(parse(state.as_object().unwrap(), &buffers()), None, "none");
    }

    #[test]
    fn the_other_sides_areas_go_with_their_sides_and_a_bad_one_is_left_out() {
        let mut editor =
            oso_core::editor::Editor::with_buffer(oso_core::buffer::Buffer::from_text("t", ""));
        let page = editor.add_page_buffer("one.example");
        let area = AreaLayout {
            pages: vec![page],
            tiling: Tiling::Window,
            selected: None,
            hidden: true,
        };
        let mut state = json!({});
        super::add_away(&mut state, &[]);
        assert!(state.get("areas").is_none(), "none with none");
        super::add_away(&mut state, &[("plain".into(), area)]);
        let mut areas = state["areas"].clone();
        let list = areas.as_array_mut().unwrap();
        list.push(json!({ "side": "x", "windows": [] }));
        list.push(json!({ "windows": [3], "layout": { "window": 0 } }));
        let buffers = vec![
            json!({ "id": 3, "path": null }),
            json!({ "id": page.get(), "path": null }),
        ];
        let read = super::parse_away(json!({ "areas": areas }).as_object().unwrap(), &buffers);
        let entry = AreaEntry {
            windows: vec![Some(1)],
            layout: Tiling::Window,
            selected: None,
            hidden: true,
        };
        assert_eq!(read, [("plain".to_owned(), entry)]);
        assert!(super::parse_away(json!({}).as_object().unwrap(), &buffers).is_empty());
    }

    #[test]
    fn the_other_sides_windows_together_stop_at_their_most() {
        let full = |side: String| {
            let children: Vec<_> = (0..super::MAX_WINDOWS)
                .map(|window| json!({ "weight": 1, "window": window }))
                .collect();
            json!({ "side": side, "windows": vec![3; super::MAX_WINDOWS], "layout": { "down": children } })
        };
        let areas: Vec<_> = (0..5).map(|n| full(format!("{n:032x}"))).collect();
        let buffers = vec![json!({ "id": 3, "path": null })];
        let read = super::parse_away(json!({ "areas": areas }).as_object().unwrap(), &buffers);
        let windows: usize = read.iter().map(|(_, area)| area.windows.len()).sum();
        assert_eq!(read.len(), 4, "the fifth is past the most");
        assert_eq!(windows, super::MAX_AWAY_WINDOWS);
    }

    #[test]
    fn an_area_the_person_split_is_carried_as_split() {
        let mut editor =
            oso_core::editor::Editor::with_buffer(oso_core::buffer::Buffer::from_text("t", ""));
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 40,
            columns: 200,
        });
        let one = editor.add_page_buffer("one.example");
        let two = editor.add_page_buffer("two.example");
        let a = editor.place_page(one).unwrap().window();
        editor.select_window(a);
        editor.split_area_window(Way::Across, true).unwrap();
        editor.show_in(editor.window().id(), two);
        editor.split_area_window(Way::Down, true).unwrap();
        let carried = state(&editor).unwrap();
        let buffers = vec![
            json!({ "id": one.get(), "path": null }),
            json!({ "id": two.get(), "path": null }),
        ];
        let read = parse(json!({ "area": carried }).as_object().unwrap(), &buffers).unwrap();
        assert_eq!(read.windows, [Some(0), Some(1), Some(1)]);
        assert_eq!(read.layout, editor.area_layout().unwrap().tiling);
        let Tiling::Run { way, children } = &read.layout else {
            panic!("a run");
        };
        assert_eq!((*way, children.len()), (Way::Across, 2));
        assert_eq!(read.selected, Some(2));
    }
}
