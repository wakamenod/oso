//! The state's JSON (ADR 0047, ADR 0090): what is written of a carried buffer's file, and of
//! a window's selections (in `selections`), and reading a whole state back, checked before
//! anything changes.
//!
//! Must not depend on: `app`, `server` or the editor; these are pure functions of values.
//!
//! A reader takes its own version and the one before, so that the instance running when the
//! format changes can still hand over.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_core::buffer::{Baseline, ChangedBy, FileFacts, FileStamp};
use oso_core::decode::{FileInfo, LineEnding};
use oso_core::key::{KeyPress, KeySequence};
use oso_core::kill;
use oso_core::minibuffer::{HISTORY_LENGTH, MAX_ENTRY_BYTES};
use serde_json::{Map, Value, json};

use super::layout::{Windows, parse_windows};
use super::pieces::MAX_CARRIED;
use super::{Frame, STATE_VERSION};
#[cfg(feature = "dev")]
pub(crate) use selections::goal_state;
pub(super) use selections::parse_selections;
pub use selections::selections_state;

/// The most buffers one state may open, each with a loading thread.
pub const MAX_BUFFERS: usize = 1024;

/// The most selections one state may hold. Restoring them runs on the UI thread.
pub const MAX_SELECTIONS: usize = 10_000;

/// The most pieces the kills of one state may hold, as many as one kill with every
/// selection takes.
pub const MAX_KILL_PIECES: usize = MAX_SELECTIONS;

/// The most histories one state may carry.
pub const MAX_HISTORIES: usize = 64;

/// The longest name of a history.
pub const MAX_HISTORY_NAME: usize = 64;

/// The most items one state may carry: each buffer's text, kill entry, history and terminal.
pub const MAX_ITEMS: usize =
    MAX_BUFFERS + kill::MAX_ENTRIES + MAX_HISTORIES + super::terminals::MAX_TERMINALS;

/// The largest window side, in pixels: the largest texture wgpu's default
/// limits allow, since the surface follows the window.
pub const MAX_FRAME_SIDE: u32 = 8192;

pub(super) mod agent_restarts;
pub mod icons;
mod listing;
pub(super) mod page;
mod selections;

pub use listing::ListingEntry;
pub use page::PageEntry;

/// A parsed state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The export the items come from, if any.
    pub export: u64,
    /// The length of each item, in bytes.
    pub items: Vec<usize>,
    pub buffers: Vec<BufferEntry>,
    /// The places in `buffers` of those it orders, the most recently used first (ADR 0171).
    pub order: Vec<usize>,
    /// The tiled windows in the tree's order, the layout and which is selected (ADR 0112).
    pub windows: Windows,
    pub pending_keys: Vec<KeyPress>,
    pub frame: Option<Frame>,
    /// The theme the previous instance drew in, if it said.
    pub theme: Option<String>,
    /// The visual aids the previous instance drew with, if it said (ADR 0097).
    pub visual_aids: Option<oso_core::editor::VisualAids>,
    /// Whether buffers were highlighted, if the previous instance said (ADR 0111).
    pub font_lock: Option<bool>,
    /// Whether `RET` indented, if the previous instance said (ADR 0115).
    pub electric_indent: Option<bool>,
    /// Whether typed brackets and quotes went in pairs, if the previous instance said (ADR
    /// 0218).
    pub electric_pair: Option<bool>,
    /// Spaces were off (ADR 0194).
    pub spaces_off: bool,
    /// The kill ring's entries, the newest first.
    pub kills: Vec<KillState>,
    pub histories: Vec<HistoryState>,
    /// The terminals it carries, whose masters come after the import (ADR 0120, step 11).
    pub terminals: Vec<super::terminals::TerminalState>,
    /// The instance that exported it and those it took over from, the newest last.
    pub follows: Vec<u32>,
    /// The reviews its windows showed, which open again (ADR 0122, step 6).
    pub reviews: Vec<super::reviews::ReviewEntry>,
    /// The browser area, laid out again (ADR 0234).
    pub area: Option<super::area::AreaEntry>,
    /// The other sides' browser areas, by the side's key, taken out of the frame (ADR 0253).
    pub areas: Vec<(String, super::area::AreaEntry)>,
    /// The hosts' icons the list of pages draws (ADR 0253, "Icons").
    pub icons: Vec<icons::IconEntry>,
    /// The native sessions it resumes once the instance before has gone (ADR 0165, part 4c).
    pub native_resumes: Vec<super::natives::NativeResume>,
    /// The conversations turned off for Remote Control, or all where it says so (ADR 0189).
    pub native_remote_off: Result<Vec<String>, ()>,
    /// The native sessions its windows showed (ADR 0165, part 4c-2).
    pub native_windows: Vec<super::native_windows::NativeWindows>,
    /// Where the floating terminal showed, by its name, if the state said (ADR 0202). One this
    /// build does not know is the app's to leave.
    pub float_at: Option<String>,
    /// Whether agents' restarts ask, as `agent-restarts-ask` left them (ADR 0230).
    pub agent_restarts_ask: bool,
    /// The session whose restart of oso this is, if an agent's (ADR 0230).
    pub restarted_by: Option<String>,
}

#[cfg(test)]
impl State {
    /// The first window, which is the only one before version 4.
    pub fn window(&self) -> &super::layout::WindowEntry {
        &self.windows.windows[0]
    }

    /// The path of each buffer, `None` for `*scratch*`.
    pub fn paths(&self) -> Vec<Option<PathBuf>> {
        self.buffers
            .iter()
            .map(|buffer| buffer.path.clone())
            .collect()
    }
}

/// A buffer to open again: a file's absolute path, or `None` for `*scratch*`, the text it
/// held unsaved, if any, and whether the agent channel opened it, so that its saves still ask
/// the person (ADR 0085). An entry says `"opened_by_agent": true` only when it is; one that
/// does not say was not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferEntry {
    pub path: Option<PathBuf>,
    pub carried: Option<Carried>,
    pub opened_by_agent: bool,
    /// Who other than the person changed its text since the person vouched for it (ADR 0228,
    /// Q11), said as `"agent"` or `"outside"` only when someone did.
    pub changed_by: Option<ChangedBy>,
    /// What an agent's open and save left waiting for the person (ADR 0118), said only when
    /// something waits.
    pub waits: super::waits::Carried,
    /// Whether its long lines wrap (ADR 0100), said only when they do.
    pub wraps: bool,
    /// The carried terminal it stands for, by its place among the state's terminals.
    pub terminal: Option<usize>,
    /// A directory listing, which is listed again (ADR 0134).
    pub listing: Option<ListingEntry>,
    /// A web page's buffer, which is made again (ADR 0206, B2c).
    pub page: Option<PageEntry>,
}

/// The text a buffer held unsaved, and what it knew of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    pub item: usize,
    pub facts: FileFacts,
}

/// A kill entry: its item, and the length of each piece in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KillState {
    pub item: usize,
    pub pieces: Vec<usize>,
}

/// A history: its name, its item, and the length of each answer in it, the newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryState {
    pub name: String,
    pub item: usize,
    pub lengths: Vec<usize>,
}

/// What a carried buffer's entry says beside its item. An error if a path is not UTF-8.
pub fn facts_state(item: usize, facts: &FileFacts) -> Result<Value, String> {
    Ok(json!({
        "item": item,
        "bom": facts.info.bom,
        "line_ending": match facts.info.line_ending {
            LineEnding::Lf => "lf",
            LineEnding::Crlf => "crlf",
        },
        "binary": facts.info.binary,
        "baseline": match &facts.baseline {
            None => Value::Null,
            Some(baseline) => json!({
                "location": utf8(&baseline.location)?,
                "file": baseline.file.map(stamp_state),
            }),
        },
        "changed_on_disk": facts.changed_on_disk,
        "save_over": facts.save_over.map(stamp_state),
        "own_spelling": facts.own_spelling.as_deref().map(utf8).transpose()?,
    }))
}

fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| {
        format!(
            "cannot hand over a path that is not UTF-8: {}",
            path.display()
        )
    })
}

fn stamp_state(stamp: FileStamp) -> Value {
    let (before_epoch, since) = match stamp.modified.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => (false, since),
        Err(e) => (true, e.duration()),
    };
    json!({
        "secs": since.as_secs(),
        "nanos": since.subsec_nanos(),
        "before_epoch": before_epoch,
        "len": stamp.len,
        "mode": stamp.mode,
        "identity": stamp.identity.map(|(device, inode)| json!([device, inode])),
    })
}

/// Reads a state, checking everything before anything changes.
pub fn parse(state: &Value) -> Result<State, String> {
    let state = state.as_object().ok_or("the state is not an object")?;
    let version = match state.get("version").and_then(Value::as_u64) {
        // Its own version and those before it, version 3 as one window (ADR 0090, ADR 0112).
        Some(version @ (2..=STATE_VERSION)) => version,
        Some(version) => {
            return Err(format!(
                "the state has version {version}, and this build reads versions 2 to {STATE_VERSION}"
            ));
        }
        None => return Err("the state has no version".into()),
    };
    let mut items = Items::parse(state)?;
    let (export, kills, histories) = (
        u64_of(state, "export")?,
        parse_kills(state, &mut items)?,
        parse_histories(state, &mut items)?,
    );
    let terminals = super::terminals::parse(state, &mut items)?;
    let entries = array(state, "buffers")?;
    if entries.len() > MAX_BUFFERS {
        return Err(format!("the state has more than {MAX_BUFFERS} buffers"));
    }
    let buffers: Vec<BufferEntry> = entries
        .iter()
        .map(|entry| parse_buffer(entry, &mut items, version))
        .collect::<Result<_, _>>()?;
    let files: HashSet<_> = buffers.iter().filter_map(|b| b.path.as_ref()).collect();
    if files.len() != buffers.iter().filter(|b| b.path.is_some()).count() {
        return Err("the state opens one file twice".into());
    }
    if buffers
        .iter()
        .filter(|b| b.path.is_none() && b.carried.is_some())
        .count()
        > 1
    {
        return Err("the state carries the text of two buffers with no file".into());
    }
    let mut stood_for = HashSet::new();
    for terminal in buffers.iter().filter_map(|b| b.terminal) {
        if terminal >= terminals.len() || !stood_for.insert(terminal) {
            return Err(format!(
                "no terminal {terminal}, or one buffer too many stands for it"
            ));
        }
    }
    let windows = parse_windows(state, entries, version)?;
    let order = super::order::parse(state, entries)?;
    let reviews = super::reviews::parse(state, windows.windows.len());
    let (agent_restarts_ask, restarted_by) = agent_restarts::parse(state);
    Ok(State {
        export,
        native_windows: super::native_windows::parse(state, windows.windows.len()),
        items: items.lengths,
        buffers,
        order,
        windows,
        pending_keys: parse_keys(state)?,
        frame: super::layout::parse_frame(state)?,
        theme: super::look::parse_theme(state)?,
        visual_aids: super::look::parse_aids(state)?,
        font_lock: super::look::parse_font_lock(state)?,
        electric_indent: super::look::parse_switch(state, "electric_indent")?,
        electric_pair: super::look::parse_switch(state, "electric_pair")?,
        spaces_off: super::look::parse_spaces_off(state)?,
        kills,
        histories,
        terminals,
        follows: super::terminals::parse_follows(state)?,
        reviews,
        area: super::area::parse(state, entries),
        areas: super::area::parse_away(state, entries),
        icons: icons::parse(state),
        native_resumes: super::natives::parse(state),
        native_remote_off: super::natives::parse_turned_off(state),
        float_at: super::look::parse_float_at(state),
        agent_restarts_ask,
        restarted_by,
    })
}

/// The lengths of the items, and which have been claimed, each by one thing only.
#[derive(Default)]
pub(super) struct Items {
    lengths: Vec<usize>,
    claimed: HashSet<usize>,
}

impl Items {
    pub(super) fn parse(state: &Map<String, Value>) -> Result<Self, String> {
        let items = array(state, "items")?;
        if items.len() > MAX_ITEMS {
            return Err(format!("the state has more than {MAX_ITEMS} items"));
        }
        let lengths: Vec<usize> = items
            .iter()
            .map(|len| {
                len.as_u64()
                    .and_then(|len| usize::try_from(len).ok())
                    .ok_or_else(|| "an item's length is not a size".to_owned())
            })
            .collect::<Result<_, _>>()?;
        let total = lengths
            .iter()
            .try_fold(0usize, |total, &len| total.checked_add(len))
            .filter(|&total| total <= MAX_CARRIED);
        if total.is_none() {
            return Err(format!("the state carries more than {MAX_CARRIED} bytes"));
        }
        Ok(Self {
            lengths,
            claimed: HashSet::new(),
        })
    }

    /// Claims the item named in `object`, whose length must be the sum of `parts`, if given.
    pub(super) fn claim(
        &mut self,
        object: &Map<String, Value>,
        parts: Option<&[usize]>,
    ) -> Result<usize, String> {
        let item = size(object, "item")?;
        let Some(&len) = self.lengths.get(item) else {
            return Err(format!("the state has no item {item}"));
        };
        if !self.claimed.insert(item) {
            return Err(format!("item {item} is claimed twice"));
        }
        let sum = |parts: &[usize]| {
            parts
                .iter()
                .try_fold(0usize, |sum, &part| sum.checked_add(part))
        };
        if parts.is_some_and(|parts| sum(parts) != Some(len)) {
            return Err(format!("item {item}'s parts do not add up to its length"));
        }
        Ok(item)
    }
}

fn parse_kills(state: &Map<String, Value>, items: &mut Items) -> Result<Vec<KillState>, String> {
    let entries = array(state, "kills")?;
    if entries.len() > kill::MAX_ENTRIES {
        return Err(format!(
            "the state has more than {} kills",
            kill::MAX_ENTRIES
        ));
    }
    let mut pieces_in_all = 0;
    entries
        .iter()
        .map(|entry| {
            let entry = entry.as_object().ok_or("a kill is not an object")?;
            let pieces = sizes(entry, "pieces")?;
            pieces_in_all += pieces.len();
            if pieces.is_empty() || pieces_in_all > MAX_KILL_PIECES {
                return Err(format!(
                    "a kill has no pieces, or the kills more than {MAX_KILL_PIECES}"
                ));
            }
            let item = items.claim(entry, Some(&pieces))?;
            Ok(KillState { item, pieces })
        })
        .collect()
}

fn parse_histories(
    state: &Map<String, Value>,
    items: &mut Items,
) -> Result<Vec<HistoryState>, String> {
    let entries = array(state, "histories")?;
    if entries.len() > MAX_HISTORIES {
        return Err(format!("the state has more than {MAX_HISTORIES} histories"));
    }
    entries
        .iter()
        .map(|entry| {
            let entry = entry.as_object().ok_or("a history is not an object")?;
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty() && name.len() <= MAX_HISTORY_NAME)
                .ok_or("a history has no name")?;
            let lengths = sizes(entry, "lengths")?;
            if lengths.len() > HISTORY_LENGTH || lengths.iter().any(|&len| len > MAX_ENTRY_BYTES) {
                return Err(format!("history {name:?} holds more than a history keeps"));
            }
            let item = items.claim(entry, Some(&lengths))?;
            Ok(HistoryState {
                name: name.to_owned(),
                item,
                lengths,
            })
        })
        .collect()
}

fn parse_buffer(entry: &Value, items: &mut Items, version: u64) -> Result<BufferEntry, String> {
    let entry = entry.as_object().ok_or("a buffer is not an object")?;
    if entry.get("id").and_then(Value::as_u64).is_none() {
        return Err("a buffer has no id".into());
    }
    let path = optional_path(entry, "path")?;
    let carried = match entry.get("text") {
        None | Some(Value::Null) => None,
        Some(Value::Object(text)) => Some(Carried {
            item: items.claim(text, None)?,
            facts: parse_facts(text)?,
        }),
        Some(_) => return Err("a buffer's text is not an object".into()),
    };
    let opened_by_agent = match entry.get("opened_by_agent") {
        None => false,
        Some(Value::Bool(opened)) => *opened,
        Some(_) => return Err("a buffer's opened_by_agent is not true or false".into()),
    };
    let changed_by = super::changed::parse(entry)?;
    let waits = super::waits::parse(entry)?;
    let wraps = match entry.get("wraps") {
        None => false,
        Some(Value::Bool(wraps)) => *wraps,
        Some(_) => return Err("a buffer's wraps is not true or false".into()),
    };
    let terminal = match entry.get("terminal") {
        None | Some(Value::Null) => None,
        Some(_) if path.is_some() || carried.is_some() => {
            return Err("a buffer with a file or a text stands for a terminal".into());
        }
        Some(_) => Some(size(entry, "terminal")?),
    };
    let listing = match entry.get("listing") {
        None | Some(Value::Null) => None,
        Some(Value::Object(listing)) => Some(listing::parse(listing)?),
        Some(_) => return Err("a buffer's listing is not an object".into()),
    };
    let page = page::parse(entry, version)?;
    let others = path.is_some() || carried.is_some() || terminal.is_some();
    if (listing.is_some() && others) || (page.is_some() && (others || listing.is_some())) {
        return Err("a listing or a page has a path or a text".into());
    }
    Ok(BufferEntry {
        path,
        carried,
        opened_by_agent,
        changed_by,
        waits,
        wraps,
        terminal,
        listing,
        page,
    })
}

fn parse_facts(text: &Map<String, Value>) -> Result<FileFacts, String> {
    let line_ending = match text.get("line_ending").and_then(Value::as_str) {
        Some("lf") => LineEnding::Lf,
        Some("crlf") => LineEnding::Crlf,
        _ => return Err("a buffer's line ending is not understood".into()),
    };
    let baseline = match text.get("baseline") {
        None | Some(Value::Null) => None,
        Some(Value::Object(baseline)) => Some(Baseline {
            location: optional_path(baseline, "location")?.ok_or("a baseline has no location")?,
            file: optional_stamp(baseline, "file")?,
        }),
        Some(_) => return Err("a buffer's baseline is not an object".into()),
    };
    Ok(FileFacts {
        info: FileInfo {
            bom: flag(text, "bom")?,
            line_ending,
            binary: flag(text, "binary")?,
        },
        baseline,
        changed_on_disk: flag(text, "changed_on_disk")?,
        save_over: optional_stamp(text, "save_over")?,
        own_spelling: optional_path(text, "own_spelling")?,
    })
}

fn optional_stamp(object: &Map<String, Value>, name: &str) -> Result<Option<FileStamp>, String> {
    let stamp = match object.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(stamp)) => stamp,
        Some(_) => return Err(format!("{name} is not a file stamp")),
    };
    let since = Duration::new(
        u64_of(stamp, "secs")?,
        u32::try_from(u64_of(stamp, "nanos")?)
            .ok()
            .filter(|&nanos| nanos < 1_000_000_000)
            .ok_or("a stamp's nanos are not a fraction")?,
    );
    let modified = if flag(stamp, "before_epoch")? {
        SystemTime::UNIX_EPOCH.checked_sub(since)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(since)
    }
    .ok_or("a stamp's time is out of range")?;
    let identity = match stamp.get("identity") {
        None | Some(Value::Null) => None,
        Some(identity) => match identity.as_array().map(Vec::as_slice) {
            Some([device, inode]) => device.as_u64().zip(inode.as_u64()),
            _ => None,
        }
        .map(Some)
        .ok_or("a stamp's identity is not a device and an inode")?,
    };
    Ok(Some(FileStamp {
        identity,
        modified,
        len: u64_of(stamp, "len")?,
        mode: u32::try_from(u64_of(stamp, "mode")?).map_err(|_| "a stamp's mode is too large")?,
    }))
}

/// An absolute path, or `None` if it is missing or null.
pub(super) fn optional_path(
    object: &Map<String, Value>,
    name: &str,
) -> Result<Option<PathBuf>, String> {
    let path = match object.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(path)) => PathBuf::from(path),
        Some(_) => return Err(format!("a buffer's {name} is not a string")),
    };
    if !path.is_absolute() {
        return Err(format!("a buffer's {name} is not absolute"));
    }
    Ok(Some(path))
}

fn parse_keys(state: &Map<String, Value>) -> Result<Vec<KeyPress>, String> {
    let keys = state
        .get("pending_keys")
        .and_then(Value::as_str)
        .ok_or("the state has no pending keys")?;
    let KeySequence(keys) = keys.parse().map_err(|e| format!("{e}"))?;
    Ok(keys)
}

pub(super) fn array<'a>(
    object: &'a Map<String, Value>,
    name: &str,
) -> Result<&'a Vec<Value>, String> {
    object
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("the state has no {name}"))
}

fn sizes(object: &Map<String, Value>, name: &str) -> Result<Vec<usize>, String> {
    array(object, name)?
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| format!("{name} holds something that is not a size"))
        })
        .collect()
}

pub(super) fn size(object: &Map<String, Value>, name: &str) -> Result<usize, String> {
    object
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| format!("{name} is not a size"))
}

fn u64_of(object: &Map<String, Value>, name: &str) -> Result<u64, String> {
    object
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{name} is not a number"))
}

fn flag(object: &Map<String, Value>, name: &str) -> Result<bool, String> {
    object
        .get(name)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("{name} is not true or false"))
}
