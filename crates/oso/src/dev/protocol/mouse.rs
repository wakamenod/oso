//! The control socket's `mouse` method (ADR 0120, step 4b-2): a button pressed or released, or
//! the pointer moved, at a pixel or a cell, with Shift or Command held or not, as the window
//! would report it; Command is for a terminal's links (ADR 0120, "OSC 52 writes and links, as
//! amended").
//!
//! Must not depend on: the app or the window layer; the app carries the op out.

use oso_platform::window::{MouseAction, MouseButton};
use serde_json::{Map, Value};

use super::{MAX_WHEEL, UiOp, parse_at};

/// `mouse`: one of "press" or "release" with "left", "middle" or "right", or "move": true,
/// "at" a pixel or a cell, and an optional "shift": true (ADR 0120, step 4b-2) and "command":
/// true (ADR 0120, "OSC 52 writes and links, as amended").
pub(super) fn parse_mouse(params: &Map<String, Value>) -> Result<UiOp, String> {
    const USAGE: &str = "mouse takes one of \"press\" or \"release\" with \"left\", \"middle\" \
                         or \"right\", or \"move\": true; \"at\" of {\"x\", \"y\"} in pixels or \
                         {\"row\", \"column\"}; and an optional \"shift\": true and \
                         \"command\": true";
    let button = |value: &Value| match value.as_str() {
        Some("left") => Ok(MouseButton::Left),
        Some("middle") => Ok(MouseButton::Middle),
        Some("right") => Ok(MouseButton::Right),
        _ => Err(USAGE),
    };
    let action = match (
        params.get("press"),
        params.get("release"),
        params.get("move"),
    ) {
        (Some(pressed), None, None) => MouseAction::Press(button(pressed)?),
        (None, Some(released), None) => MouseAction::Release(button(released)?),
        (None, None, Some(Value::Bool(true))) => MouseAction::Moved,
        _ => return Err(USAGE.into()),
    };
    let number = |value: Option<&Value>| {
        value
            .and_then(Value::as_f64)
            .filter(|n| n.abs() <= MAX_WHEEL)
            .ok_or(USAGE)
    };
    let at = parse_at(params, number, USAGE)?.ok_or(USAGE)?;
    let flag = |name: &str| match params.get(name) {
        None => Ok(false),
        Some(Value::Bool(held)) => Ok(*held),
        Some(_) => Err(USAGE),
    };
    let (shift, command) = (flag("shift")?, flag("command")?);
    let flags = ["shift", "command"]
        .iter()
        .filter(|name| params.contains_key(**name));
    if params.len() != 2 + flags.count() {
        return Err(USAGE.into());
    }
    Ok(UiOp::Mouse {
        action,
        at,
        shift,
        command,
    })
}
