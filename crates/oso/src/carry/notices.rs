//! What sessions told the person and nobody has seen, carried over `oso-restart` (ADR 0393): an install and a restart are
//! what follows "tell me when the build is ready", so the notice must outlast them.
//!
//! Must not depend on: `app` or `sessions`; these are values. The app reads the id as a session's and judges the words
//! again, as it does those of a call.
//!
//! The field guards nothing: an older reader ignores it, and those notices are lost, so it takes no version bump. An entry
//! that does not read is left out, never refusing the restart, as are all of them where they would not fit.

use serde_json::{Map, Value, json};

/// The most notices a state carries, one for each session.
pub const MAX_NOTICES: usize = 256;

/// The longest words, in bytes: as many as a call of the tool gives (`sessions::tells::MAX_BYTES`).
pub const MAX_WORDS: usize = 1024;

/// One notice nobody has seen.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedNotice {
    /// The session that told it, its id 36 hexadecimal digits and dashes.
    pub session: String,
    pub words: String,
    pub failed: bool,
    /// What oso says itself, by its name, with no words: a reader that does not know it leaves the notice out.
    pub own: Option<String>,
    /// How long ago it came, in milliseconds.
    pub ago_ms: u64,
}

impl std::fmt::Debug for CarriedNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CarriedNotice({} bytes)", self.words.len())
    }
}

/// Adds `notices` to the exported `state`, the first [`MAX_NOTICES`], unless they would not fit: they never refuse the
/// restart.
pub fn add(state: &mut Value, notices: &[CarriedNotice]) {
    if notices.is_empty() {
        return;
    }
    let entry = |one: &CarriedNotice| {
        json!({
            "session": one.session,
            "words": one.words,
            "failed": one.failed,
            "own": one.own,
            "ago_ms": one.ago_ms,
        })
    };
    state["notices"] = notices.iter().take(MAX_NOTICES).map(entry).collect();
    if super::fits(state).is_err() {
        log::warn!("what sessions told the person is left out of the restart's state");
        if let Some(state) = state.as_object_mut() {
            state.remove("notices");
        }
    }
}

/// The notices `state` carries, one for each session, at most [`MAX_NOTICES`]; none if it says none.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<CarriedNotice> {
    let mut notices: Vec<CarriedNotice> = Vec::new();
    let entries = state.get("notices").and_then(Value::as_array);
    for entry in entries.into_iter().flatten().take(MAX_NOTICES) {
        let Some(one) = entry.as_object().and_then(parse_one) else {
            continue;
        };
        if notices.iter().all(|kept| kept.session != one.session) {
            notices.push(one);
        }
    }
    notices
}

fn parse_one(entry: &Map<String, Value>) -> Option<CarriedNotice> {
    let words = entry.get("words")?.as_str()?;
    (words.len() <= MAX_WORDS).then_some(())?;
    Some(CarriedNotice {
        session: super::natives::session_id(entry.get("session")?)?,
        words: words.to_owned(),
        failed: entry.get("failed")?.as_bool()?,
        own: match entry.get("own") {
            None | Some(Value::Null) => None,
            Some(own) => Some(own.as_str().filter(|own| own.len() <= 32)?.to_owned()),
        },
        ago_ms: entry.get("ago_ms")?.as_u64()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(session: u8) -> CarriedNotice {
        CarriedNotice {
            session: format!("{session:08x}-0000-4000-8000-000000000000"),
            words: "配布物 is ready, 14 min".to_owned(),
            failed: session.is_multiple_of(2),
            own: session.is_multiple_of(3).then(|| "ended".to_owned()),
            ago_ms: 61_000,
        }
    }

    fn read(state: &Value) -> Vec<CarriedNotice> {
        parse(state.as_object().unwrap())
    }

    #[test]
    fn they_come_back_as_they_went() {
        let mut state = json!({});
        add(&mut state, &[]);
        assert_eq!(state, json!({}));
        let all = [notice(1), notice(2)];
        add(&mut state, &all);
        assert_eq!(read(&state), all);
        assert_eq!(read(&json!({})), []);
    }

    #[test]
    fn an_entry_that_does_not_read_is_left_out_alone() {
        let mut state = json!({});
        add(&mut state, &[notice(1)]);
        let good = state["notices"][0].clone();
        let with = |key: &str, value: Value| {
            let mut entry = good.clone();
            entry[key] = value;
            entry
        };
        let bad = [
            json!(7),
            with("session", json!("x")),
            with("words", json!("a".repeat(MAX_WORDS + 1))),
            with("words", json!(null)),
            with("failed", json!("yes")),
            with("ago_ms", json!(-1)),
            // A second one of the same session.
            good.clone(),
        ];
        state["notices"] = std::iter::once(good.clone()).chain(bad).collect();
        assert_eq!(read(&state), [notice(1)]);
    }

    #[test]
    fn its_debug_says_no_words() {
        assert!(!format!("{:?}", notice(1)).contains("ready"));
    }
}
