//! The output of the shell commands a person ran from native sessions' composers that waits for their
//! next message, which a restart carries (ADR 0374): each by its session's id, with what stands on the
//! command's row, so that the person can still take it out there.
//!
//! Must not depend on: `app` or `sessions`; these are values. The app says which outputs go: never one
//! that is held as it may hold a secret, nor one the person took out. Of those that are held only the
//! number goes, which the new instance says.
//!
//! - **Only to a reader that takes them:** one that said `native_outputs` in its hello. To any other the
//!   app refuses the restart, as that reader would ignore the field and drop what the person was told goes.
//! - **The texts go as an item,** as a draft's does: through the socket in memory, never through a file.
//! - **An entry that does not read refuses the state,** as a draft's does.

use oso_core::rope::Rope;
use serde_json::{Map, Value, json};

use super::format::Items;
use super::pieces::Item;

/// The most outputs a state carries.
pub const MAX_OUTPUTS: usize = 256;

/// The most lines a command's row shows (`sessions::native::rows::shelled::MAX_LINES`).
const MAX_LINES: usize = 12;

/// The most bytes of one's texts: a message can be sent with far less, spelled out in full.
const MAX_TEXT: usize = 1 << 20;

/// An output that waits for the person's next message.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedOutput {
    /// Its session's id: 36 ASCII hexadecimal digits and dashes.
    pub id: String,
    pub command: String,
    /// It is a run of a project's that the person handed over (ADR 0361, step 12).
    pub run: bool,
    /// What is said of how it ended, whether well, and after how long.
    pub said: String,
    pub well: bool,
    pub millis: u64,
    /// What goes to the session, as it goes.
    pub block: String,
    /// The last lines its row shows, and whether it wrote more.
    pub lines: Vec<String>,
    pub more: bool,
}

/// Never the command nor what it wrote, which the log must not hold.
impl std::fmt::Debug for CarriedOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CarriedOutput({} bytes)", self.block.len())
    }
}

/// An output the state carries, its texts in an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeOutput {
    id: String,
    /// The item of its texts.
    pub item: usize,
    /// The bytes of each: the command, how it ended, what goes, and the row's lines.
    pub lengths: Vec<usize>,
    run: bool,
    well: bool,
    millis: u64,
    more: bool,
}

impl NativeOutput {
    /// It with its `texts`, as [`NativeOutput::lengths`] parts them.
    pub fn with(self, texts: &[Rope]) -> Option<CarriedOutput> {
        let [command, said, block, lines @ ..] = texts else {
            return None;
        };
        Some(CarriedOutput {
            id: self.id,
            command: command.to_string(),
            run: self.run,
            said: said.to_string(),
            well: self.well,
            millis: self.millis,
            block: block.to_string(),
            lines: lines.iter().map(ToString::to_string).collect(),
            more: self.more,
        })
    }
}

/// What this build says of itself as `native_outputs`, in `oso-restart`'s hello and `oso dev`'s
/// `version`: 1, as it takes these outputs.
pub fn native_outputs() -> Option<u64> {
    Some(1)
}

/// The entries of `outputs`, their texts put after `items`.
///
/// # Errors
///
/// For more than [`MAX_OUTPUTS`] of them, or one whose texts are too long.
pub(super) fn entries(
    outputs: &[CarriedOutput],
    items: &mut Vec<Item>,
) -> Result<Vec<Value>, String> {
    if outputs.len() > MAX_OUTPUTS {
        return Err(format!(
            "cannot carry the output of more than {MAX_OUTPUTS} shell commands: send a message, or d on a command's row takes one out"
        ));
    }
    let mut entries = Vec::with_capacity(outputs.len());
    for output in outputs {
        let mut texts = vec![&output.command, &output.said, &output.block];
        texts.extend(output.lines.iter().take(MAX_LINES));
        let lengths: Vec<usize> = texts.iter().map(|text| text.len()).collect();
        if lengths.iter().sum::<usize>() > MAX_TEXT {
            return Err(
                "cannot carry a shell command's output: it is too long; d on its row takes it out"
                    .to_owned(),
            );
        }
        let whole: String = texts.into_iter().map(String::as_str).collect();
        items.push(Item(vec![Rope::from(whole.as_str())]));
        let mut entry = json!({
            "id": output.id,
            "item": items.len() - 1,
            "lengths": lengths,
            "well": output.well,
            "millis": output.millis,
            "more": output.more,
        });
        // An oso that does not know it shows the run as a `!` command: what goes is the same.
        if output.run {
            entry["run"] = json!(true);
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// Adds `entries` to the exported `state`, if there are any.
pub(super) fn add(state: &mut Value, entries: Vec<Value>) {
    if !entries.is_empty() {
        state["native_outputs"] = Value::Array(entries);
    }
}

/// Adds to the exported `state` how many outputs that may hold a secret stay behind, if any.
pub fn add_held(state: &mut Value, held: usize) {
    if held > 0 {
        state["native_outputs_held"] = json!(held);
    }
}

/// How many `state` says stayed behind.
pub(super) fn parse_held(state: &Map<String, Value>) -> usize {
    let held = state.get("native_outputs_held").and_then(Value::as_u64);
    held.and_then(|held| usize::try_from(held).ok())
        .unwrap_or(0)
}

/// The outputs `state` carries, claiming their items; none in a state without them.
///
/// # Errors
///
/// For more than [`MAX_OUTPUTS`], an entry that does not read, or an item named twice, not in the state or
/// not as long as its parts.
pub(super) fn parse(
    state: &Map<String, Value>,
    items: &mut Items,
) -> Result<Vec<NativeOutput>, String> {
    let Some(entries) = state.get("native_outputs") else {
        return Ok(Vec::new());
    };
    let entries = entries.as_array().ok_or("native_outputs is not a list")?;
    if entries.len() > MAX_OUTPUTS {
        return Err(format!("the state carries more than {MAX_OUTPUTS} outputs"));
    }
    (entries.iter())
        .map(|entry| {
            let entry = entry.as_object().ok_or("an output is not an object")?;
            let mut output = parse_entry(entry).ok_or("an output does not read")?;
            output.item = items.claim(entry, Some(&output.lengths))?;
            if items.len_of(output.item) > MAX_TEXT {
                return Err("an output is too long".to_owned());
            }
            Ok(output)
        })
        .collect()
}

/// The output `entry` says, its item not claimed yet, if its values read.
fn parse_entry(entry: &Map<String, Value>) -> Option<NativeOutput> {
    let lengths = entry.get("lengths")?.as_array()?;
    if !(3..=3 + MAX_LINES).contains(&lengths.len()) {
        return None;
    }
    let length = |len: &Value| usize::try_from(len.as_u64()?).ok();
    Some(NativeOutput {
        id: super::natives::session_id(entry.get("id")?)?,
        item: 0,
        lengths: lengths.iter().map(length).collect::<Option<_>>()?,
        run: entry.get("run").map_or(Some(false), Value::as_bool)?,
        well: entry.get("well")?.as_bool()?,
        millis: entry.get("millis")?.as_u64()?,
        more: entry.get("more")?.as_bool()?,
    })
}

#[cfg(test)]
mod tests;
