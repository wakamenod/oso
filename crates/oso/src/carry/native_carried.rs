//! The native sessions whose running `claude -p` the instance going hands to the new one at
//! `oso-restart`, with its pipes (ADR 0281, section 2): what the new instance cannot read again
//! from the transcript.
//!
//! Must not depend on: `app` or `sessions`; these are values. The app makes the session again
//! from them with its own readers: the CLI's lines here are its own, as it wrote them, and are
//! read as if they had just come, with the same limits (`init`, `control`, `todo`, each ask's).
//!
//! - Only a reader that said `native_pipes` in its hello is sent this field (ADR 0281,
//!   question 8), so no older build drops what it guards: the mode the process has, its remote
//!   state, and its open asks. The state's version stays 6.
//! - The texts and lines go as items, as a buffer's text does (ADR 0090). What was read past the
//!   last whole line (`rest`) goes as base64, as it may end part way through a character.
//! - The entries come in the order of their pipes in `take-pipes`: three each, standard input,
//!   output and error.
//! - A field over its limit, an item named twice or one the state does not have, refuses the
//!   state, as other fields do. An entry whose values do not read is left out, and its session
//!   comes back by `--resume` (section 4).

use serde_json::{Map, Value, json};

use super::format::Items;
use super::natives::NativeResume;
use super::terminals::{CarriedBridge, micros, parse_bridge};

/// The most native sessions a state carries running, as many as it resumes.
pub const MAX_NATIVE_CARRIED: usize = super::natives::MAX_NATIVE_RESUMES;

/// The most open asks of one session's that go: as many as answers wait (`stream::MAX_ANSWERS`).
pub const MAX_ASKS: usize = 16;

/// The most texts one session sent and the CLI has not replayed: as many as wait for its writer
/// (`stream::MAX_WAITING`).
pub const MAX_SENT: usize = 16;

/// The longest line of the CLI's that goes, as its stream reads them (`event::MAX_LINE`).
pub const MAX_CLI_LINE: usize = 16 << 20;

/// The longest text sent that goes (`stream::MAX_MESSAGE`).
pub const MAX_SENT_TEXT: usize = 64 << 10;

/// The most of what was read past the last whole line that goes, in bytes, before base64.
pub const MAX_REST: usize = 1 << 20;

/// The longest id of a message sent into a turn: oso's own, a UUID.
const MAX_STEER_ID: usize = 64;

/// The longest id of an ask's request.
const MAX_REQUEST_ID: usize = 256;

/// The most items one state's carried sessions may claim.
pub const MAX_NATIVE_ITEMS: usize = MAX_NATIVE_CARRIED * (4 + MAX_ASKS + MAX_SENT);

/// A native session carried running. Its items are the state's item numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCarried {
    /// Its id, and the mode, model, effort and remote state its process has now.
    pub resume: NativeResume,
    /// Its `claude`, by its id and when it started.
    pub process: CarriedBridge,
    /// Its bridge's process, the slot ADR 0121 keeps, if it has one.
    pub bridge: Option<CarriedBridge>,
    pub turn: Turn,
    /// The CLI's last `system/init` line, and its answer to `initialize`.
    pub init: Option<usize>,
    pub control: Option<usize>,
    /// The CLI's line of its last to-do list.
    pub todo: Option<usize>,
    /// The next control request id oso sends it.
    pub next_request: u64,
    /// Each open `can_use_tool`, the oldest first.
    pub asks: Vec<CarriedAsk>,
    /// The texts sent it that it has not replayed, the oldest first.
    pub sent: Vec<usize>,
    /// Those of [`NativeCarried::sent`] sent into a turn under way (ADR 0303).
    pub steers: Vec<CarriedSteer>,
    /// How many tasks it runs in the background.
    pub background: u32,
    /// What was read past its last whole line, in base64.
    pub rest: Option<usize>,
}

/// Where a carried session's turn stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Turn {
    pub running: bool,
    /// How long it had run, in milliseconds, when it was carried.
    pub ran_ms: Option<u64>,
    pub compacting: bool,
}

/// A text sent into the turn under way that the CLI has not said it read (ADR 0303).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedSteer {
    /// Which of [`NativeCarried::sent`] it is.
    pub sent: usize,
    /// The id oso gave it.
    pub id: String,
    /// The turn it was sent into ended: it starts the next.
    pub next: bool,
}

/// An open `can_use_tool` request: its id, and the item of the CLI's line that asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedAsk {
    pub request_id: String,
    pub item: usize,
}

/// What the state says of `carried`. `None` if a start cannot be written: the session then
/// cannot be carried.
pub fn entry(carried: &NativeCarried) -> Option<Value> {
    let process = |bridge: &CarriedBridge| -> Option<Value> {
        Some(json!({ "pid": bridge.pid, "started": micros(bridge.started)? }))
    };
    let bridge = match &carried.bridge {
        Some(bridge) => process(bridge)?,
        None => Value::Null,
    };
    let mut entry = super::natives::entry(&carried.resume);
    let fields = json!({
        "process": process(&carried.process)?,
        "bridge": bridge,
        "turn": {
            "running": carried.turn.running,
            "ran_ms": carried.turn.ran_ms,
            "compacting": carried.turn.compacting,
        },
        "init": carried.init,
        "control": carried.control,
        "todo": carried.todo,
        "next_request": carried.next_request,
        "asks": carried.asks.iter().map(|ask| json!({
            "request_id": ask.request_id,
            "item": ask.item,
        })).collect::<Vec<_>>(),
        "sent": carried.sent,
        "background": carried.background,
        "rest": carried.rest,
    });
    let (Some(entry), Value::Object(fields)) = (entry.as_object_mut(), fields) else {
        return None;
    };
    entry.extend(fields);
    // Left out with none, and nothing to a reader that does not know it: the texts wait as any do.
    if !carried.steers.is_empty() {
        let steer = |it: &CarriedSteer| json!({ "sent": it.sent, "id": it.id, "next": it.next });
        let steers = carried.steers.iter().map(steer).collect();
        entry.insert("steers".into(), steers);
    }
    Some(Value::Object(std::mem::take(entry)))
}

/// Adds `entries`, each an [`entry`], to the exported `state`.
pub fn add(state: &mut Value, entries: Vec<Value>) {
    if !entries.is_empty() {
        state["native_carried"] = Value::Array(entries);
    }
}

/// What this build says of itself as `native_pipes`, in `oso-restart`'s hello and `oso dev`'s
/// `version`: 1, as it takes running native sessions over with their pipes, on Unix only, where
/// a carried process's pipes can be read (ADR 0281); nothing elsewhere.
/// A dev build's end-to-end flow has it say nothing (`OSO_DEV_NO_NATIVE_PIPES`), as an older
/// build does, so that the instance going ends and resumes its sessions (section 6); or has
/// only the instances a restart starts say nothing (`OSO_DEV_NEXT_NO_NATIVE_PIPES`), so that
/// the instance going meets an older new one (section 6's skew).
pub fn native_pipes() -> Option<u64> {
    #[cfg(feature = "dev")]
    if std::env::var_os("OSO_DEV_NO_NATIVE_PIPES").is_some()
        || (std::env::var_os("OSO_DEV_NEXT_NO_NATIVE_PIPES").is_some()
            && std::env::args_os().any(|arg| arg == super::going::TAKE_OVER))
    {
        return None;
    }
    cfg!(unix).then_some(1)
}

/// Which carried sessions' pipes one `take-pipes` line, or one `hand-over-pipes` or
/// `import-pipes` request, names: entries `first` to `first + count`, at least one and at
/// most [`super::pair::SESSIONS_A_LINE`].
///
/// # Errors
///
/// For a count or a first entry that is not a size, or out of those bounds.
pub fn batch(fields: &Map<String, Value>) -> Result<(usize, usize), String> {
    let size = |name: &str| {
        (fields.get(name).and_then(Value::as_u64))
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| format!("the pipes' {name} is not a size"))
    };
    let (first, count) = (size("first")?, size("count")?);
    if count == 0 || count > super::pair::SESSIONS_A_LINE || first + count > MAX_NATIVE_CARRIED {
        return Err(format!(
            "no batch of pipes has {count} sessions from {first}"
        ));
    }
    Ok((first, count))
}

/// The native sessions `state` names to resume, and those it carries running.
///
/// # Errors
///
/// As [`parse`].
pub(super) fn parse_both(
    state: &Map<String, Value>,
    items: &mut Items,
) -> Result<(Vec<NativeResume>, Vec<NativeCarried>), String> {
    let resumes = super::natives::parse(state);
    let carried = parse(state, items, &resumes)?;
    Ok((resumes, carried))
}

/// The sessions `state` carries running, claiming their items; none in a state without them.
///
/// # Errors
///
/// For more than [`MAX_NATIVE_CARRIED`] entries, too many asks or texts, an item that is too
/// long, named twice or not in the state, or a session also named to resume.
pub(super) fn parse(
    state: &Map<String, Value>,
    items: &mut Items,
    resumes: &[NativeResume],
) -> Result<Vec<NativeCarried>, String> {
    let Some(entries) = state.get("native_carried") else {
        return Ok(Vec::new());
    };
    let entries = entries.as_array().ok_or("native_carried is not a list")?;
    if entries.len() > MAX_NATIVE_CARRIED {
        return Err(format!(
            "the state carries more than {MAX_NATIVE_CARRIED} running sessions"
        ));
    }
    let mut carried: Vec<NativeCarried> = Vec::new();
    for entry in entries {
        let entry = entry
            .as_object()
            .ok_or("a carried session is not an object")?;
        let claimed = Claimed::parse(entry, items)?;
        let Some(session) = parse_entry(entry, claimed) else {
            continue;
        };
        let id = &session.resume.id;
        if resumes.iter().any(|resume| &resume.id == id)
            || carried.iter().any(|kept| &kept.resume.id == id)
        {
            return Err("a session is carried twice, or carried and resumed".into());
        }
        carried.push(session);
    }
    Ok(carried)
}

/// The items an entry claims, checked against their limits.
struct Claimed {
    init: Option<usize>,
    control: Option<usize>,
    todo: Option<usize>,
    asks: Vec<(Value, usize)>,
    sent: Vec<usize>,
    rest: Option<usize>,
}

impl Claimed {
    fn parse(entry: &Map<String, Value>, items: &mut Items) -> Result<Self, String> {
        let mut one = |name: &str, longest: usize| -> Result<Option<usize>, String> {
            match entry.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => claim(items, value, longest).map(Some),
            }
        };
        let (init, control, todo) = (
            one("init", MAX_CLI_LINE)?,
            one("control", MAX_CLI_LINE)?,
            one("todo", MAX_CLI_LINE)?,
        );
        let rest = one("rest", super::base64::base64_len(MAX_REST))?;
        let list = |name: &str, most: usize| -> Result<&[Value], String> {
            match entry.get(name) {
                None | Some(Value::Null) => Ok(&[]),
                Some(Value::Array(list)) if list.len() <= most => Ok(list),
                Some(_) => Err(format!("a carried session's {name} are more than {most}")),
            }
        };
        let asks = (list("asks", MAX_ASKS)?.iter())
            .map(|ask| {
                let item = ask.get("item").ok_or("an ask names no item")?;
                let id = ask.get("request_id").cloned().unwrap_or(Value::Null);
                Ok((id, claim(items, item, MAX_CLI_LINE)?))
            })
            .collect::<Result<_, String>>()?;
        let sent = (list("sent", MAX_SENT)?.iter())
            .map(|item| claim(items, item, MAX_SENT_TEXT))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            init,
            control,
            todo,
            asks,
            sent,
            rest,
        })
    }
}

/// Claims item `value`, at most `longest` bytes long.
fn claim(items: &mut Items, value: &Value, longest: usize) -> Result<usize, String> {
    let mut named = Map::new();
    named.insert("item".into(), value.clone());
    let item = items.claim(&named, None)?;
    if items.len_of(item) > longest {
        return Err(format!(
            "item {item} is longer than a carried session's {longest} bytes"
        ));
    }
    Ok(item)
}

/// The session `entry` says, if its values read.
fn parse_entry(entry: &Map<String, Value>, claimed: Claimed) -> Option<NativeCarried> {
    let resume = super::natives::parse_entry(entry)?;
    let process = parse_bridge(entry.get("process")?.as_object()?).ok()?;
    let bridge = match entry.get("bridge") {
        None | Some(Value::Null) => None,
        Some(bridge) => Some(parse_bridge(bridge.as_object()?).ok()?),
    };
    let turn = entry.get("turn")?.as_object()?;
    let flag = |name: &str| turn.get(name).and_then(Value::as_bool);
    let turn = Turn {
        running: flag("running")?,
        ran_ms: match turn.get("ran_ms") {
            None | Some(Value::Null) => None,
            Some(ms) => Some(ms.as_u64()?),
        },
        compacting: flag("compacting")?,
    };
    let asks = (claimed.asks.into_iter())
        .map(|(id, item)| {
            let id = id
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= MAX_REQUEST_ID)?;
            Some(CarriedAsk {
                request_id: id.to_owned(),
                item,
            })
        })
        .collect::<Option<_>>()?;
    let steers = steers(entry.get("steers"), claimed.sent.len())?;
    Some(NativeCarried {
        resume,
        process,
        bridge,
        turn,
        init: claimed.init,
        control: claimed.control,
        todo: claimed.todo,
        next_request: entry.get("next_request")?.as_u64()?,
        asks,
        sent: claimed.sent,
        steers,
        background: u32::try_from(entry.get("background")?.as_u64()?).ok()?,
        rest: claimed.rest,
    })
}

/// The messages sent into a turn that `value` says, each one of the `sent` texts, no two the same.
fn steers(value: Option<&Value>, sent: usize) -> Option<Vec<CarriedSteer>> {
    let list = match value {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(value) => value.as_array()?,
    };
    let mut steers: Vec<CarriedSteer> = Vec::new();
    for steer in list {
        let at = usize::try_from(steer.get("sent")?.as_u64()?).ok()?;
        let id = steer.get("id")?.as_str()?;
        let known = steers.iter().any(|it| it.sent == at || it.id == id);
        if at >= sent || known || id.is_empty() || id.len() > MAX_STEER_ID {
            return None;
        }
        steers.push(CarriedSteer {
            sent: at,
            id: id.to_owned(),
            next: steer.get("next")?.as_bool()?,
        });
    }
    Some(steers)
}

#[cfg(test)]
mod tests;
