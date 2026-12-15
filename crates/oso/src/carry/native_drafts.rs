//! The drafts of native sessions' composers that a restart carries (ADR 0165, "Drafts across
//! `oso-restart`, as amended"): each by its session's id, with the session's name, the text as an
//! item, where point was, and whether the person had hidden the composer (ADR 0308).
//!
//! Must not depend on: `app` or `sessions`; these are values and the editor's buffers. The new
//! instance puts each draft back into its session's composer once its record is read, and into a
//! buffer of its own where it cannot.
//!
//! - **Only to a reader that takes them:** one that said `native_drafts` in its hello. To any
//!   other, a composer that holds text refuses the restart, as before, since that reader would
//!   ignore the field and drop the text.
//! - **Never secret:** a composer a yank turned secret refuses the restart, as any unsaved text
//!   that may hold secrets does (`handed`).
//! - **The text goes as an item,** as a buffer's carried text does (ADR 0090): through the socket
//!   in memory, never through a file.
//! - **An entry that does not read refuses the state,** as a buffer's does: the instance going then
//!   keeps the draft, where leaving the entry out would lose it.

use std::collections::HashSet;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::window::DockSlot;
use serde_json::{Map, Value, json};

use super::format::Items;
use super::handed::{Handed, handed};
use super::pieces::Item;

/// The most drafts a state carries: as many sessions as the record keeps.
pub const MAX_DRAFTS: usize = 256;

/// The longest session name a draft carries, in bytes: the record's are shorter.
const MAX_NAME: usize = 256;

/// A native session's composer, as the app hands it to the export.
#[derive(Debug, Clone)]
pub struct Draft {
    /// Its session's id: 36 ASCII hexadecimal digits and dashes.
    pub id: String,
    /// Its session's name.
    pub name: String,
    pub composer: BufferId,
}

/// A draft the state carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDraft {
    /// Its session's id.
    pub id: String,
    /// Its session's name, for the buffer it goes to if its session does not come back.
    pub name: String,
    /// The item of its text.
    pub item: usize,
    /// Point, as an offset in its text.
    pub point: usize,
    /// The person had hidden the composer (ADR 0308).
    pub hidden: bool,
}

/// What this build says of itself as `native_drafts`, in `oso-restart`'s hello and `oso dev`'s
/// `version`: 1, as it takes the drafts of native sessions' composers.
pub fn native_drafts() -> Option<u64> {
    Some(1)
}

/// Whether buffer `id` is a composer among `drafts`, whose draft the state carries.
pub(super) fn carries(drafts: Option<&[Draft]>, id: BufferId) -> bool {
    drafts.is_some_and(|drafts| drafts.iter().any(|draft| draft.composer == id))
}

/// The entries of `drafts` whose composers hold a draft, and their texts, the first items of a
/// state.
///
/// # Errors
///
/// For more than [`MAX_DRAFTS`] of them.
pub(super) fn entries(
    editor: &Editor,
    drafts: Option<&[Draft]>,
) -> Result<(Vec<Value>, Vec<Item>), String> {
    let (mut entries, mut items) = (Vec::new(), Vec::new());
    for draft in drafts.unwrap_or_default() {
        let Some(buffer) = editor.buffer(draft.composer) else {
            continue;
        };
        if !matches!(handed(buffer, true), Ok(Handed::Draft)) {
            continue;
        }
        if entries.len() == MAX_DRAFTS {
            return Err(format!(
                "cannot carry the drafts of more than {MAX_DRAFTS} claude sessions"
            ));
        }
        let window = (editor.windows()).find(|window| {
            window.buffer() == draft.composer
                && window
                    .docked()
                    .is_some_and(|(_, slot)| slot == DockSlot::Composer)
        });
        let point = window.map_or(buffer.text().len(), |w| w.selections.primary().cursor);
        let hidden = (window.and_then(|window| window.docked()))
            .is_some_and(|(host, slot)| editor.dock_hidden(host, slot));
        items.push(Item(vec![buffer.text().clone()]));
        entries.push(json!({
            "id": draft.id,
            "name": cut(&draft.name),
            "item": items.len() - 1,
            "point": point,
            "hidden": hidden,
        }));
    }
    Ok((entries, items))
}

/// `name`, cut to [`MAX_NAME`] bytes at a character's start.
fn cut(name: &str) -> &str {
    let mut end = name.len().min(MAX_NAME);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// Adds `entries` to the exported `state`, if there are any.
pub(super) fn add(state: &mut Value, entries: Vec<Value>) {
    if !entries.is_empty() {
        state["native_drafts"] = Value::Array(entries);
    }
}

/// The drafts `state` carries, claiming their items; none in a state without them.
///
/// # Errors
///
/// For more than [`MAX_DRAFTS`], an entry that does not read, an item named twice or not in the
/// state, a point past its text, or a session named twice.
pub(super) fn parse(
    state: &Map<String, Value>,
    items: &mut Items,
) -> Result<Vec<NativeDraft>, String> {
    let Some(entries) = state.get("native_drafts") else {
        return Ok(Vec::new());
    };
    let entries = entries.as_array().ok_or("native_drafts is not a list")?;
    if entries.len() > MAX_DRAFTS {
        return Err(format!("the state carries more than {MAX_DRAFTS} drafts"));
    }
    let mut ids = HashSet::new();
    let mut drafts = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = entry.as_object().ok_or("a draft is not an object")?;
        let item = items.claim(entry, None)?;
        let draft = parse_entry(entry, item).ok_or("a draft does not read")?;
        if draft.point > items.len_of(item) {
            return Err("a draft's point is past its text".into());
        }
        if !ids.insert(draft.id.clone()) {
            return Err("a session's draft is carried twice".into());
        }
        drafts.push(draft);
    }
    Ok(drafts)
}

/// The draft `entry` says, with its text in `item`, if its values read.
fn parse_entry(entry: &Map<String, Value>, item: usize) -> Option<NativeDraft> {
    let name = entry.get("name")?.as_str()?;
    Some(NativeDraft {
        id: super::natives::session_id(entry.get("id")?)?,
        name: (name.len() <= MAX_NAME).then(|| name.to_owned())?,
        item,
        point: usize::try_from(entry.get("point")?.as_u64()?).ok()?,
        hidden: entry.get("hidden")?.as_bool()?,
    })
}

#[cfg(test)]
mod tests;
