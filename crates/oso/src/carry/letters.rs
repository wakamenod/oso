//! The messages of agents that wait for their workers, carried over `oso-restart` (ADR 0370, section 7): the worker, who
//! wrote it and their words. oso's own line is never among them: the new oso makes it.
//!
//! Must not depend on: `app` or `sessions`; these are values. The app reads the ids as sessions' and judges the text as one
//! that a tool was called with.
//!
//! The field guards nothing: an older reader ignores it, and those messages are lost, so it takes no version bump. An entry
//! that does not read is left out, never refusing the restart, as are all of them where they would not fit.

use serde_json::{Map, Value, json};

/// The most messages a state carries, one for each worker.
pub const MAX_LETTERS: usize = 256;

/// The longest text, as the tool's rule allows (`sessions::tools::message::MAX_TEXT`).
pub const MAX_TEXT: usize = 16 * 1024;

/// One waiting message.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedLetter {
    /// The session it waits for and the one that wrote it, each id 36 hexadecimal digits and dashes.
    pub worker: String,
    pub from: String,
    pub text: String,
}

impl std::fmt::Debug for CarriedLetter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CarriedLetter({} bytes)", self.text.len())
    }
}

/// Adds `letters` to the exported `state`, the first [`MAX_LETTERS`], unless they would not fit: they never refuse the
/// restart.
pub fn add(state: &mut Value, letters: &[CarriedLetter]) {
    if letters.is_empty() {
        return;
    }
    let entry = |letter: &CarriedLetter| json!({ "worker": letter.worker, "from": letter.from, "text": letter.text });
    state["letters"] = letters.iter().take(MAX_LETTERS).map(entry).collect();
    if super::fits(state).is_err() {
        log::info!("the waiting messages of agents are left out of the restart's state");
        if let Some(state) = state.as_object_mut() {
            state.remove("letters");
        }
    }
}

/// The messages `state` carries, one for each worker, at most [`MAX_LETTERS`]; none if it says none.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<CarriedLetter> {
    let mut letters: Vec<CarriedLetter> = Vec::new();
    let entries = state.get("letters").and_then(Value::as_array);
    for entry in entries.into_iter().flatten().take(MAX_LETTERS) {
        let Some(letter) = entry.as_object().and_then(parse_letter) else {
            continue;
        };
        if letters.iter().all(|kept| kept.worker != letter.worker) {
            letters.push(letter);
        }
    }
    letters
}

fn parse_letter(entry: &Map<String, Value>) -> Option<CarriedLetter> {
    let text = entry.get("text")?.as_str()?;
    (text.len() <= MAX_TEXT).then_some(())?;
    Some(CarriedLetter {
        worker: super::natives::session_id(entry.get("worker")?)?,
        from: super::natives::session_id(entry.get("from")?)?,
        text: text.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{CarriedLetter, MAX_LETTERS, MAX_TEXT, add, parse};

    const FROM: &str = "0123abcd-0123-4567-89ab-0123456789ab";

    fn letter(worker: usize) -> CarriedLetter {
        CarriedLetter {
            worker: format!("0123abcd-0123-4567-89ab-{worker:012}"),
            from: FROM.to_owned(),
            text: "fix\n\tthat".to_owned(),
        }
    }

    fn read(state: &Value) -> Vec<CarriedLetter> {
        parse(state.as_object().unwrap())
    }

    #[test]
    fn the_messages_come_back_as_they_went() {
        let letters = [letter(1), letter(2)];
        let mut state = json!({});
        add(&mut state, &letters);
        assert_eq!(read(&state), letters);
        assert_eq!(read(&json!({})), []);
    }

    #[test]
    fn what_does_not_read_is_left_out_and_each_worker_has_one() {
        let good = |at| {
            let mut state = json!({});
            add(&mut state, &[letter(at)]);
            state["letters"][0].clone()
        };
        let with = |name: &str, value: Value| {
            let mut entry = good(3);
            entry[name] = value;
            entry
        };
        let state = json!({ "letters": [
            good(1),
            with("worker", json!("me")),
            with("from", json!(7)),
            with("text", json!(null)),
            with("text", json!("a".repeat(MAX_TEXT + 1))),
            7,
            good(1),
            good(2),
        ]});
        assert_eq!(read(&state), [letter(1), letter(2)]);
        for not in [json!({ "letters": 7 }), json!({ "letters": { "a": 1 } })] {
            assert_eq!(read(&not), []);
        }
    }

    #[test]
    fn no_more_are_read_or_written_than_the_most() {
        let many: Vec<CarriedLetter> = (0..MAX_LETTERS + 5).map(letter).collect();
        let mut state = json!({});
        add(&mut state, &many);
        assert_eq!(state["letters"].as_array().unwrap().len(), MAX_LETTERS);
        let entry = state["letters"][0].clone();
        state["letters"] = (0..MAX_LETTERS + 5)
            .map(|at| {
                let mut entry = entry.clone();
                entry["worker"] = json!(letter(at).worker);
                entry
            })
            .collect();
        assert_eq!(read(&state).len(), MAX_LETTERS);
    }
}
