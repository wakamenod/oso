//! The look a state hands over (ADR 0089, ADR 0097, ADR 0111, ADR 0194, ADR 0202): the theme's
//! name, the visual aids, whether buffers are highlighted, the text's size (ADR 0324) and the font
//! family chosen (ADR 0338), whether spaces are off and where the floating terminal showed,
//! written and read back checked. A state from before one of them says nothing of it, and the
//! new instance keeps its default.
//!
//! Must not depend on: `app`, `server` or the editor; these are pure functions of values.

use oso_core::editor::{TEXT_SIZES, VisualAids};
use serde_json::{Map, Value, json};

/// The visual aids as a state holds them.
pub(crate) fn aids_state(aids: VisualAids) -> Value {
    json!({
        "whitespace": aids.whitespace,
        "current_line": aids.current_line,
        "flash": aids.flash,
        "line_numbers": aids.line_numbers,
    })
}

/// The visual aids, if the state has them. A state from before them has none, and the
/// new instance keeps ADR 0026's defaults.
pub(super) fn parse_aids(state: &Map<String, Value>) -> Result<Option<VisualAids>, String> {
    let Some(aids) = state.get("visual_aids").filter(|aids| !aids.is_null()) else {
        return Ok(None);
    };
    let aids = aids
        .as_object()
        .ok_or("the visual aids are not an object")?;
    let on = |name: &str| {
        aids.get(name)
            .and_then(Value::as_bool)
            .ok_or_else(|| format!("the visual aids have no {name}"))
    };
    Ok(Some(VisualAids {
        whitespace: on("whitespace")?,
        current_line: on("current_line")?,
        flash: on("flash")?,
        line_numbers: on("line_numbers")?,
    }))
}

/// Whether buffers are highlighted, if the state says. A state from before it says nothing,
/// and the new instance keeps highlighting on.
pub(super) fn parse_font_lock(state: &Map<String, Value>) -> Result<Option<bool>, String> {
    parse_switch(state, "font_lock")
}

/// A switch the state has under `key`, if it has one: a state from before it says nothing,
/// and the new instance keeps its own.
pub(super) fn parse_switch(state: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match state.get(key).filter(|on| !on.is_null()) {
        None => Ok(None),
        Some(on) => on
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("{key} is not true or false")),
    }
}

/// The size of text zoomed to, in tenths of a point, if the state says one oso takes (ADR
/// 0324). Anything else is left out, and the text has its configured size: how large it is
/// never refuses a restart.
pub(super) fn parse_text_size(state: &Map<String, Value>) -> Option<u16> {
    let size = u16::try_from(state.get("text_size")?.as_u64()?).ok()?;
    TEXT_SIZES.contains(&size).then_some(size)
}

/// The font family `set-font` chose, if the state names one oso takes (ADR 0338): a name of at
/// most 256 bytes, with no control character. Anything else is left out, and the configured
/// families are drawn in: the font never refuses a restart.
pub(super) fn parse_font(state: &Map<String, Value>) -> Option<String> {
    let family = state.get("font")?.as_str()?.trim();
    let taken = !family.is_empty() && family.len() <= 256 && !family.chars().any(char::is_control);
    taken.then(|| family.to_owned())
}

/// Whether spaces were off: `"spaces": "off"`, left out while they were on, as in a state from
/// before them (ADR 0194).
pub(super) fn parse_spaces_off(state: &Map<String, Value>) -> Result<bool, String> {
    match state.get("spaces").filter(|spaces| !spaces.is_null()) {
        None => Ok(false),
        Some(spaces) if spaces == "off" => Ok(true),
        Some(_) => Err("spaces is not \"off\"".to_owned()),
    }
}

/// The theme's name, if the state has one, as the built-in themes are named: up to 32
/// lower-case letters, digits and `-`. A state from before themes has none.
pub(super) fn parse_theme(state: &Map<String, Value>) -> Result<Option<String>, String> {
    let named = |name: &&str| {
        (1..=32).contains(&name.len())
            && name
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
    };
    match state.get("theme") {
        None | Some(Value::Null) => Ok(None),
        Some(theme) => theme
            .as_str()
            .filter(named)
            .map(|name| Some(name.to_owned()))
            .ok_or_else(|| "the theme is not a theme's name".into()),
    }
}
/// Adds to the exported `state` where the floating terminal shows (ADR 0202), by its name.
pub(crate) fn add_float_at(state: &mut Value, at: &str) {
    state["float_at"] = json!(at);
}

/// The longest name of the floating terminal's place a state is read with.
const MAX_FLOAT_AT: usize = 16;

/// Where the state says the floating terminal showed (ADR 0202): a short string, else none,
/// as it never refuses a restart.
pub(super) fn parse_float_at(state: &Map<String, Value>) -> Option<String> {
    let at = state.get("float_at")?.as_str()?;
    (at.len() <= MAX_FLOAT_AT).then(|| at.to_owned())
}

/// Adds to the exported `state` each side's floating terminal shown last (ADR 0297), which
/// the prompt lists first: the side's key and the buffer's name.
pub(crate) fn add_float_last(state: &mut Value, lasts: &[(String, String)]) {
    let lasts: Vec<Value> = (lasts.iter())
        .map(|(side, name)| json!({ "side": side, "name": name }))
        .collect();
    state["float_last"] = Value::Array(lasts);
}

/// The longest buffer's name or side's key of a floating terminal shown last a state is read
/// with.
const MAX_FLOAT_LAST: usize = 1024;

/// The most sides a state's `float_last` is read for.
const MAX_FLOAT_LASTS: usize = 256;

/// Each side's floating terminal the state says showed last (ADR 0297), by the side's key and
/// the buffer's name; an empty key for the side in front, as a state that named one name gave
/// it. What is not read so is left out, as it never refuses a restart.
pub(super) fn parse_float_last(state: &Map<String, Value>) -> Vec<(String, String)> {
    let short = |text: &str| text.len() <= MAX_FLOAT_LAST;
    match state.get("float_last") {
        Some(Value::String(name)) if short(name) => vec![(String::new(), name.clone())],
        Some(Value::Array(lasts)) => (lasts.iter().take(MAX_FLOAT_LASTS))
            .filter_map(|last| {
                let side = last.get("side")?.as_str().filter(|side| short(side))?;
                let name = last.get("name")?.as_str().filter(|name| short(name))?;
                Some((side.to_owned(), name.to_owned()))
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{add_float_last, parse_float_last};

    fn read(state: &Value) -> Vec<(String, String)> {
        parse_float_last(state.as_object().unwrap())
    }

    #[test]
    fn each_side_s_floating_terminal_shown_last_reads_back() {
        let lasts = vec![
            ("plain".to_owned(), "*float-terminal*<2>".to_owned()),
            (
                "0123456789abcdef0123456789abcdef".to_owned(),
                "*float-terminal: a*".to_owned(),
            ),
        ];
        let mut state = json!({});
        add_float_last(&mut state, &lasts);
        assert_eq!(read(&state), lasts);
    }

    #[test]
    fn one_name_is_the_side_in_front_s_and_what_is_not_read_is_left_out() {
        // As a state that named one name gave it.
        let state = json!({ "float_last": "*float-terminal*" });
        assert_eq!(
            read(&state),
            [(String::new(), "*float-terminal*".to_owned())]
        );
        let state = json!({ "float_last": [
            { "side": "plain" },
            { "side": 3, "name": "x" },
            { "side": "none", "name": "y".repeat(1025) },
            { "side": "none", "name": "*float-terminal*" },
        ] });
        assert_eq!(
            read(&state),
            [("none".to_owned(), "*float-terminal*".to_owned())]
        );
        assert!(read(&json!({ "float_last": 7 })).is_empty());
        assert!(read(&json!({})).is_empty());
    }
}
