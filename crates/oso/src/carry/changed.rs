//! Who other than the person changed a buffer's text, in a restart's state (ADR 0228, Q11):
//! `"changed_by": "agent"` or `"outside"`, written only when someone did, so that an Org file
//! still asks before it tangles in the next instance.
//!
//! Must not depend on: `app` or the editor; this turns a buffer's mark into a field and back.

use oso_core::buffer::{Buffer, ChangedBy};
use serde_json::{Map, Value};

/// The field the mark goes in.
const FIELD: &str = "changed_by";

/// Writes `buffer`'s mark into its `entry`, only when it has one.
pub(super) fn export(buffer: &Buffer, entry: &mut Value) {
    match buffer.changed_by() {
        Some(ChangedBy::Agent) => entry[FIELD] = Value::from("agent"),
        Some(ChangedBy::Outside) => entry[FIELD] = Value::from("outside"),
        None => {}
    }
}

/// The mark `entry` says, none if it says none.
pub(super) fn parse(entry: &Map<String, Value>) -> Result<Option<ChangedBy>, String> {
    match entry.get(FIELD) {
        None => Ok(None),
        Some(Value::String(by)) if by == "agent" => Ok(Some(ChangedBy::Agent)),
        Some(Value::String(by)) if by == "outside" => Ok(Some(ChangedBy::Outside)),
        Some(_) => Err("a buffer's changed_by is not agent or outside".into()),
    }
}
