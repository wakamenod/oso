//! The wakes that wait for each space's orchestrator, carried over `oso-restart` (ADR 0302,
//! section 8): each worker's waiting end, and how long ago each of the last hour's wakes went,
//! so that the new instance keeps the ends and both rates.
//!
//! Must not depend on: `app` or `sessions`; these are values. The app reads the state of an end
//! from a fixed list, and its ids as a space's and a session's.
//!
//! The field guards nothing: an older reader ignores it, and those ends then wake no one, so it
//! takes no version bump. An entry that does not read is left out, never refusing the restart,
//! as is all of it where it would not fit.

use serde_json::{Map, Value, json};

/// The most spaces a state carries wakes of.
pub const MAX_SPACES: usize = 256;

/// The most workers' ends a space's wakes carry, as the wakes keep (`wake::MAX_WORKERS`).
pub const MAX_ENDS: usize = 64;

/// The most wakes of the last hour a space's wakes carry, as the rate allows
/// (`wake::IN_AN_HOUR`).
pub const MAX_SENT: usize = 20;

/// The longest worker's name a state carries.
const MAX_NAME: usize = 256;

/// The longest space id: 32 hexadecimal digits.
const SPACE_ID: usize = 32;

/// The states an end may have, as the state names them.
pub const STATES: [&str; 4] = ["turn_ended", "process_ended", "api_error", "usage_limit"];

/// The wakes of one space.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpaceWakes {
    /// The space's id, 32 hexadecimal digits.
    pub space: String,
    pub ends: Vec<CarriedEnd>,
    /// Ends of workers past the most a space keeps, and whether one of them wakes.
    pub more: u64,
    pub more_wakes: bool,
    /// How long ago each wake of the last hour went, in milliseconds.
    pub sent_ago_ms: Vec<u64>,
}

/// One worker's waiting end.
#[derive(Debug, Clone, PartialEq)]
pub struct CarriedEnd {
    /// The worker's session id, 36 hexadecimal digits and dashes.
    pub worker: String,
    pub name: String,
    /// One of [`STATES`].
    pub state: String,
    /// A process's exit status, for `process_ended`.
    pub exit: Option<i32>,
    /// The hour and minute a usage limit resets, for `usage_limit`.
    pub resets: Option<(u8, u8)>,
    pub took_ms: Option<u64>,
    /// What the turn cost, in US dollars: a finite number at or above zero, as the writer gives
    /// and the reader takes only.
    pub cost_usd: Option<f64>,
    pub reported: Option<bool>,
    /// The number of a report it left (ADR 0352).
    pub report: Option<u64>,
    pub ends: u32,
    pub wakes: bool,
    pub barrier: bool,
    /// It waits until its worker, which went on with a queued message, goes on no more.
    pub goes_on: bool,
}

// A cost is never NaN: the writer leaves out one that is not finite, and the reader refuses it.
impl Eq for CarriedEnd {}

/// Adds the wakes of `spaces` to the exported `state`, the first [`MAX_SPACES`], unless they
/// would not fit: they never refuse the restart.
pub fn add(state: &mut Value, spaces: &[SpaceWakes]) {
    if spaces.is_empty() {
        return;
    }
    state["wakes"] = spaces.iter().take(MAX_SPACES).map(entry).collect();
    if super::fits(state).is_err() {
        log::info!("the waiting wakes are left out of the restart's state");
        if let Some(state) = state.as_object_mut() {
            state.remove("wakes");
        }
    }
}

fn entry(space: &SpaceWakes) -> Value {
    json!({
        "space": space.space,
        "ends": space.ends.iter().take(MAX_ENDS).map(end).collect::<Vec<_>>(),
        "more": space.more,
        "more_wakes": space.more_wakes,
        "sent_ago_ms": space.sent_ago_ms.iter().take(MAX_SENT).collect::<Vec<_>>(),
    })
}

fn end(end: &CarriedEnd) -> Value {
    json!({
        "worker": end.worker,
        "name": end.name,
        "state": end.state,
        "exit": end.exit,
        "resets": end.resets.map(|(hour, minute)| [hour, minute]),
        "took_ms": end.took_ms,
        "cost_usd": end.cost_usd,
        "reported": end.reported,
        "report": end.report,
        "ends": end.ends,
        "wakes": end.wakes,
        "barrier": end.barrier,
        "goes_on": end.goes_on,
    })
}

/// The wakes `state` carries, each space once, at most [`MAX_SPACES`]; none if it says none.
/// A space or an end that does not read is left out.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<SpaceWakes> {
    let Some(entries) = state.get("wakes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut spaces: Vec<SpaceWakes> = Vec::new();
    for entry in entries.iter().take(MAX_SPACES) {
        let Some(space) = entry.as_object().and_then(parse_space) else {
            continue;
        };
        if spaces.iter().all(|kept| kept.space != space.space) {
            spaces.push(space);
        }
    }
    spaces
}

fn parse_space(entry: &Map<String, Value>) -> Option<SpaceWakes> {
    let space = entry.get("space")?.as_str()?;
    if space.len() != SPACE_ID || !space.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let ends = (entry.get("ends")?.as_array()?.iter())
        .take(MAX_ENDS)
        .filter_map(|end| end.as_object().and_then(parse_end))
        .collect();
    let sent_ago_ms = (entry.get("sent_ago_ms")?.as_array()?.iter())
        .take(MAX_SENT)
        .map(Value::as_u64)
        .collect::<Option<Vec<u64>>>()?;
    Some(SpaceWakes {
        space: space.to_owned(),
        ends,
        more: entry.get("more")?.as_u64()?,
        more_wakes: entry.get("more_wakes")?.as_bool()?,
        sent_ago_ms,
    })
}

fn parse_end(entry: &Map<String, Value>) -> Option<CarriedEnd> {
    let worker = super::natives::session_id(entry.get("worker")?)?;
    let name = entry.get("name")?.as_str()?;
    if name.len() > MAX_NAME {
        return None;
    }
    let state = entry.get("state")?.as_str()?;
    let state = (*STATES.iter().find(|known| **known == state)?).to_owned();
    // A field that is there is a value that reads, or null.
    let exit = match entry.get("exit") {
        None | Some(Value::Null) => None,
        Some(exit) => Some(i32::try_from(exit.as_i64()?).ok()?),
    };
    let resets = match entry.get("resets") {
        None | Some(Value::Null) => None,
        Some(resets) => match resets.as_array()?.as_slice() {
            [hour, minute] => Some((small(hour, 23)?, small(minute, 59)?)),
            _ => return None,
        },
    };
    let cost_usd = match entry.get("cost_usd") {
        None | Some(Value::Null) => None,
        Some(cost) => Some(cost.as_f64().filter(|c| c.is_finite() && *c >= 0.0)?),
    };
    let optional = |name: &str, read: fn(&Value) -> Option<u64>| match entry.get(name) {
        None | Some(Value::Null) => Some(None),
        Some(value) => read(value).map(Some),
    };
    Some(CarriedEnd {
        worker,
        name: name.to_owned(),
        state,
        exit,
        resets,
        took_ms: optional("took_ms", Value::as_u64)?,
        cost_usd,
        reported: match entry.get("reported") {
            None | Some(Value::Null) => None,
            Some(reported) => Some(reported.as_bool()?),
        },
        report: optional("report", Value::as_u64)?,
        ends: u32::try_from(entry.get("ends")?.as_u64()?).ok()?,
        wakes: entry.get("wakes")?.as_bool()?,
        barrier: entry.get("barrier")?.as_bool()?,
        // An older oso says nothing of it.
        goes_on: match entry.get("goes_on") {
            None | Some(Value::Null) => false,
            Some(goes_on) => goes_on.as_bool()?,
        },
    })
}

/// A number from 0 to `most`.
fn small(value: &Value, most: u8) -> Option<u8> {
    u8::try_from(value.as_u64()?).ok().filter(|n| *n <= most)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{CarriedEnd, MAX_ENDS, SpaceWakes, add, parse};

    const SPACE: &str = "0123456789abcdef0123456789abcdef";
    const WORKER: &str = "0123abcd-0123-4567-89ab-0123456789ab";

    fn end() -> CarriedEnd {
        CarriedEnd {
            worker: WORKER.to_owned(),
            name: "fix-login".to_owned(),
            state: "usage_limit".to_owned(),
            exit: None,
            resets: Some((14, 5)),
            took_ms: Some(42_000),
            cost_usd: Some(0.31),
            reported: Some(true),
            report: Some(2),
            ends: 2,
            wakes: true,
            barrier: false,
            goes_on: true,
        }
    }

    fn space() -> SpaceWakes {
        SpaceWakes {
            space: SPACE.to_owned(),
            ends: vec![end()],
            more: 1,
            more_wakes: true,
            sent_ago_ms: vec![10_000, 600_000],
        }
    }

    fn round_trip(spaces: &[SpaceWakes]) -> Vec<SpaceWakes> {
        let mut state = json!({});
        add(&mut state, spaces);
        parse(state.as_object().unwrap())
    }

    #[test]
    fn the_wakes_come_back_as_they_went() {
        assert_eq!(round_trip(&[space()]), vec![space()]);
        assert_eq!(round_trip(&[]), Vec::new());
    }

    /// An older oso wrote no `goes_on`: its end is held by nothing.
    #[test]
    fn an_older_state_says_nothing_of_a_worker_that_goes_on() {
        let mut state = json!({});
        add(&mut state, &[space()]);
        let old = state["wakes"][0]["ends"][0].as_object_mut().unwrap();
        assert_eq!(old.remove("goes_on"), Some(json!(true)));
        let back = parse(state.as_object().unwrap());
        assert_eq!(
            back[0].ends,
            [CarriedEnd {
                goes_on: false,
                ..end()
            }]
        );
        state["wakes"][0]["ends"][0]["goes_on"] = json!("yes");
        assert!(parse(state.as_object().unwrap())[0].ends.is_empty());
    }

    /// An end or a space that does not read is left out; the rest still come back.
    #[test]
    fn what_does_not_read_is_left_out() {
        let mut state = json!({});
        add(&mut state, &[space()]);
        let good = state["wakes"][0].clone();
        let ends = |change: fn(&mut Value)| {
            let mut entry = good.clone();
            change(&mut entry["ends"][0]);
            let state = json!({ "wakes": [entry] });
            parse(state.as_object().unwrap())[0].ends.len()
        };
        assert_eq!(ends(|_| {}), 1);
        assert_eq!(ends(|end| end["state"] = json!("stopped")), 0);
        assert_eq!(ends(|end| end["worker"] = json!("not an id")), 0);
        assert_eq!(ends(|end| end["resets"] = json!([24, 0])), 0);
        assert_eq!(ends(|end| end["cost_usd"] = json!(-1.0)), 0);
        assert_eq!(ends(|end| end["exit"] = json!(1_i64 << 40)), 0);
        assert_eq!(ends(|end| end["name"] = json!("n".repeat(300))), 0);
        let mut bad_space = good.clone();
        bad_space["space"] = json!("../x");
        let state = json!({ "wakes": [bad_space, good.clone(), good] });
        assert_eq!(parse(state.as_object().unwrap()).len(), 1, "once a space");
        let state = json!({ "wakes": "nothing" });
        assert!(parse(state.as_object().unwrap()).is_empty());
    }

    #[test]
    fn a_space_carries_at_most_its_workers() {
        let mut many = space();
        many.ends = vec![end(); MAX_ENDS + 5];
        assert_eq!(round_trip(&[many])[0].ends.len(), MAX_ENDS);
    }
}
