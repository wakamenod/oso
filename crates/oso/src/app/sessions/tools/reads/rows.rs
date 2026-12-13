//! The rows `session_list` and `space_status` reply with (ADR 0136, "Session rows in
//! `space_status`, as amended"): a session's short row, and the page a reply holds, cut by
//! count and by bytes.
//!
//! Must not depend on: the hosted table, key presses or how a frame is drawn.

use serde_json::Value;

/// What `space_status` gives of a session whose row `session_json` made `full`: its id, name,
/// state and directory, its request, `question` and `stale` when it has them, and its `messaging_name` only
/// when it is not its name. `session_state` gives every field.
pub(super) fn short_row(full: Value) -> Value {
    let Value::Object(mut full) = full else {
        return full;
    };
    let mut short = serde_json::Map::new();
    for key in ["id", "name", "state", "directory"] {
        if let Some(value) = full.remove(key) {
            short.insert(key.to_owned(), value);
        }
    }
    for key in ["request", "question", "stale"] {
        if let Some(value) = full.remove(key).filter(|value| !value.is_null()) {
            short.insert(key.to_owned(), value);
        }
    }
    if let Some(messaging) = full.remove("messaging_name")
        && short.get("name") != Some(&messaging)
    {
        short.insert("messaging_name".to_owned(), messaging);
    }
    Value::Object(short)
}

/// A page of `rows`, each with its place in `session_list`'s order: at most `most` rows and
/// `bytes` of them as JSON, but always the first, so that every page moves on; and the place
/// of the first row left out, if one is.
pub(super) fn page(
    rows: impl Iterator<Item = (usize, Value)>,
    most: usize,
    bytes: usize,
) -> (Vec<Value>, Option<usize>) {
    let mut page = Vec::new();
    let mut used = 0;
    for (at, row) in rows {
        // Its bytes and the comma before the next.
        let size = json_len(&row) + 1;
        if !page.is_empty() && (page.len() >= most || used + size > bytes) {
            return (page, Some(at));
        }
        used += size;
        page.push(row);
    }
    (page, None)
}

/// How many bytes `value` takes as compact JSON, counted without writing it anywhere.
fn json_len(value: &Value) -> usize {
    struct Counted(usize);
    impl std::io::Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counted = Counted(0);
    // Writing a `Value` to a writer that never fails cannot fail.
    let _ = serde_json::to_writer(&mut counted, value);
    counted.0
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{json_len, page, short_row};

    /// A full row as `session_json` makes it, for a session named `name`.
    fn full(name: &str) -> Value {
        json!({
            "id": format!("id-{name}"),
            "name": name,
            "messaging_name": name,
            "directory": "~/w",
            "project": "~/w",
            "space": "fix-login",
            "state": "working",
            "age_s": 3,
            "pinned": false,
            "archived": false,
            "parent": null,
            "external": false,
            "you": false,
        })
    }

    #[test]
    fn a_short_row_keeps_what_an_orchestrator_acts_on() {
        assert_eq!(
            short_row(full("w1")),
            json!({ "id": "id-w1", "name": "w1", "state": "working", "directory": "~/w" })
        );
        // A request, a question, `stale` and a messaging name that differs are kept; a null
        // request is not.
        let mut row = full("w2");
        row["request"] = json!({ "id": "r1", "tool": "Bash" });
        row["question"] = json!("Do you want to proceed?");
        row["stale"] = json!("scrolled back");
        row["messaging_name"] = json!("w2-old");
        let short = short_row(row);
        assert_eq!(short["request"]["id"], "r1");
        assert_eq!(short["question"], "Do you want to proceed?");
        assert_eq!(short["stale"], "scrolled back");
        assert_eq!(short["messaging_name"], "w2-old");
        let mut row = full("w3");
        row["request"] = Value::Null;
        assert!(short_row(row).get("request").is_none());
    }

    #[test]
    fn a_page_stops_at_its_bytes_and_says_where_the_next_starts() {
        let rows = || (0..100).map(|at| (at, full(&format!("w{at}"))));
        let size = json_len(&full("w10")) + 1;
        let (page_of, next) = page(rows(), 256, size * 10);
        assert_eq!(page_of.len(), 10);
        assert_eq!(next, Some(10));
        // Every row fits: no next page.
        let (page_of, next) = page(rows(), 256, usize::MAX);
        assert_eq!(page_of.len(), 100);
        assert_eq!(next, None);
    }

    #[test]
    fn a_page_stops_at_its_count() {
        let rows = (0..300).map(|at| (at, json!(at)));
        let (page_of, next) = page(rows, 256, usize::MAX);
        assert_eq!(page_of.len(), 256);
        assert_eq!(next, Some(256));
    }

    #[test]
    fn a_row_larger_than_a_page_still_goes_alone() {
        let big = json!({ "input": "x".repeat(64 * 1024) });
        let rows = [(0, big), (1, full("w1"))].into_iter();
        let (page_of, next) = page(rows, 256, 32 * 1024);
        assert_eq!(page_of.len(), 1);
        assert_eq!(next, Some(1));
        let (page_of, next) = page(std::iter::empty(), 256, 1);
        assert!(page_of.is_empty());
        assert_eq!(next, None);
    }

    #[test]
    fn the_next_offset_counts_the_archived_rows_left_out() {
        // As `space_status` pages: places in `session_list`'s order, archived ones skipped.
        let archived = [false, true, true, false, false, true, false];
        let shown = (archived.iter().enumerate())
            .filter(|(_, archived)| !**archived)
            .map(|(at, _)| (at, full(&format!("w{at}"))));
        let size = json_len(&full("w0")) + 1;
        let (page_of, next) = page(shown, 256, size * 2);
        let names: Vec<&str> = page_of
            .iter()
            .map(|r| r["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["w0", "w3"]);
        // session_list from offset 4 gives w4 first.
        assert_eq!(next, Some(4));
    }

    #[test]
    fn a_rows_length_is_its_compact_json() {
        let row = full("w1");
        assert_eq!(json_len(&row), serde_json::to_vec(&row).unwrap().len());
    }
}
