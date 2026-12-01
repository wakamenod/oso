//! A web page's buffer as a restart carries it (ADR 0206, B2c): its name, the address its page
//! showed and its title, which the new instance puts back, to load when the buffer is shown.
//! Nothing else of a page is carried: its history, its scroll and its forms stay behind.
//!
//! Must not depend on: `app`; this only reads the state.

use serde_json::{Map, Value};

/// The longest name, address and title a page entry may hold, in bytes: an address as CEF
/// told it, cut to 4096 UTF-16 units, may take three bytes a unit.
const MOST_NAME: usize = 1024;
const MOST_ADDRESS: usize = 3 * 4096;
const MOST_TITLE: usize = 3 * 512;

/// A web page's buffer to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntry {
    pub name: String,
    pub address: String,
    pub title: String,
}

/// The page `entry`, a buffer's, holds, if any.
pub(super) fn parse(entry: &Map<String, Value>) -> Result<Option<PageEntry>, String> {
    let page = match entry.get("page") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(page)) => page,
        Some(_) => return Err("a buffer's page is not an object".into()),
    };
    let text = |name: &str, most: usize| match page.get(name) {
        Some(Value::String(text)) if text.len() <= most => Ok(text.clone()),
        _ => Err(format!(
            "a page's {name} is not a string of at most {most} bytes"
        )),
    };
    Ok(Some(PageEntry {
        name: text("name", MOST_NAME)?,
        address: text("address", MOST_ADDRESS)?,
        title: text("title", MOST_TITLE)?,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{PageEntry, parse};

    #[test]
    fn a_page_entry_is_read_whole_or_refused() {
        let entry = |page| json!({ "id": 1, "path": null, "page": page });
        let read = |value: serde_json::Value| parse(value.as_object().unwrap());
        assert_eq!(read(json!({ "id": 1, "path": null })), Ok(None));
        assert_eq!(
            read(entry(
                json!({ "name": "*web: x*", "address": "https://x/", "title": "X" })
            )),
            Ok(Some(PageEntry {
                name: "*web: x*".into(),
                address: "https://x/".into(),
                title: "X".into(),
            }))
        );
        assert!(read(entry(json!("https://x/"))).is_err());
        assert!(read(entry(json!({ "name": "*web*", "address": "https://x/" }))).is_err());
        let long = "a".repeat(3 * 4096 + 1);
        assert!(
            read(entry(
                json!({ "name": "*web*", "address": long, "title": "" })
            ))
            .is_err()
        );
    }
}
