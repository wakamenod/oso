//! What oso reads of a page's answers when it runs one of its scripts in an isolated world of
//! the page's main frame (ADR 0206, B4b, B4c, "Find in a page"): the main frame's id, the value a script gave
//! back, and the word oso gives each session, which every answer must carry, so that an answer
//! from a world whose script a page wrote is not taken.
//!
//! Must not depend on: the app, CEF or the window; these read answers only.

use serde_json::Value;

/// A word for one session of hints, of a page's text or of a find that a page cannot guess: the standard library's hasher,
/// whose keys are random for each process, over the time now.
pub(super) fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    hasher.write_u128(now.map_or(0, |since| since.as_nanos()));
    format!("{:016x}", hasher.finish())
}

/// The main frame's id in a `Page.getFrameTree` answer.
pub(super) fn main_frame(answer: &Value) -> Option<String> {
    let id = answer.get("frameTree")?.get("frame")?.get("id")?.as_str()?;
    (!id.is_empty() && id.len() <= 128).then(|| id.to_owned())
}

/// The value a `Runtime.evaluate` answer gives back, unless the script threw.
pub(super) fn value(answer: &Value) -> Option<&Value> {
    if answer.get("exceptionDetails").is_some() {
        return None;
    }
    answer.get("result")?.get("value")
}

/// Whether the script's `value` carries this session's word, `nonce`.
pub(super) fn carries(value: &Value, nonce: &str) -> bool {
    value.get("nonce").and_then(Value::as_str) == Some(nonce)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{carries, main_frame, nonce, value};

    #[test]
    fn only_the_expected_shapes_are_read() {
        let frame = json!({"frameTree": {"frame": {"id": "A1B2"}, "childFrames": []}});
        assert_eq!(main_frame(&frame).as_deref(), Some("A1B2"));
        assert_eq!(
            main_frame(&json!({"frameTree": {"frame": {"id": 3}}})),
            None
        );
        let threw = json!({"result": {"value": {"count": 1}}, "exceptionDetails": {}});
        assert_eq!(value(&threw), None);
        // Only an answer with the session's word is the session's.
        let word = nonce();
        assert_eq!(word.len(), 16);
        assert_ne!(word, nonce());
        assert!(carries(&json!({"nonce": word, "count": 1}), &word));
        assert!(!carries(
            &json!({"nonce": "0000000000000000", "count": 1}),
            &word
        ));
        assert!(!carries(&json!({"count": 1}), &word));
    }
}
