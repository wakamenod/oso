//! A web page's buffer as a restart carries it (ADR 0206, B2c): its name, the address its page
//! showed, its title, whether it is withheld from agents (ADR 0198), its sides' keys and
//! whether it is the calendar's (ADR 0253), which the new instance puts back, to load when the
//! buffer is shown.
//! Nothing else of a page is carried: its history, its scroll and its forms stay behind.
//!
//! Must not depend on: `app`; this writes and reads the state's entry, and the app gives it
//! the page's values.

use serde_json::{Map, Value};

/// The longest name, address and title a page entry may hold, in bytes: an address as CEF
/// told it, cut to 4096 UTF-16 units, may take three bytes a unit.
const MOST_NAME: usize = 1024;
const MOST_ADDRESS: usize = 3 * 4096;
const MOST_TITLE: usize = 3 * 512;
/// The most sides a page entry names, and the longest key of one: a space's id is 32 bytes.
const MOST_OWNERS: usize = 64;
const MOST_KEY: usize = 64;

/// A web page's buffer to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntry {
    pub name: String,
    pub address: String,
    pub title: String,
    /// Opened from text withheld from agents. Required from version 6 on; false in a version 5
    /// state that left it out, which only an instance from before withheld pages wrote.
    pub withheld: bool,
    /// The keys of the sides whose page it is (ADR 0253): none when an instance before this one
    /// left them out. A key of more than [`MOST_KEY`] bytes, or past the first [`MOST_OWNERS`],
    /// is left out.
    pub owners: Vec<String>,
    /// The calendar's page (ADR 0253): false when an instance before this one left it out.
    pub calendar: bool,
}

/// Adds each of `pages`, by its buffer's id, to the exported `state`'s buffers: to the stand-in
/// a window that shows it already has, else as a buffer of its own, which no window shows.
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
pub fn add(state: &mut Value, pages: &[(u64, PageEntry)]) {
    let Some(buffers) = state.get_mut("buffers").and_then(Value::as_array_mut) else {
        return;
    };
    for (id, page) in pages {
        let page = self::state(page);
        let stand_in = (buffers.iter_mut())
            .find(|entry| entry["id"].as_u64() == Some(*id) && entry["path"].is_null());
        match stand_in {
            Some(entry) => entry["page"] = page,
            None => buffers.push(serde_json::json!({ "id": id, "path": null, "page": page })),
        }
    }
}

/// `page` as a buffer's `page` field keeps it. Every field is written, `withheld` above all:
/// from version 6 on, a page entry without it is refused.
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
fn state(page: &PageEntry) -> Value {
    serde_json::json!({
        "name": page.name,
        "address": page.address,
        "title": page.title,
        "withheld": page.withheld,
        "owners": page.owners,
        "calendar": page.calendar,
    })
}

/// The page `entry`, a buffer's, holds, if any, in a state of `version`.
pub(super) fn parse(entry: &Map<String, Value>, version: u64) -> Result<Option<PageEntry>, String> {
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
        withheld: match page.get("withheld") {
            None if version >= 6 => return Err("a page does not say whether it is withheld".into()),
            None => false,
            Some(Value::Bool(withheld)) => *withheld,
            Some(_) => return Err("a page's withheld is not a boolean".into()),
        },
        owners: (page.get("owners").and_then(Value::as_array))
            .map(|owners| {
                (owners.iter().take(MOST_OWNERS))
                    .filter_map(Value::as_str)
                    .filter(|key| key.len() <= MOST_KEY)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        calendar: match page.get("calendar") {
            None => false,
            Some(Value::Bool(calendar)) => *calendar,
            Some(_) => return Err("a page's calendar is not a boolean".into()),
        },
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{PageEntry, parse};

    /// From version 6 on, a page says whether it is withheld, and one that does not is refused;
    /// a version 5 page that does not was never withheld.
    #[test]
    fn a_page_without_withheld_is_refused_from_version_6() {
        let entry = |page| json!({ "id": 1, "path": null, "page": page });
        let read = |value: serde_json::Value, version| parse(value.as_object().unwrap(), version);
        let without = entry(json!({ "name": "*web*", "address": "https://x/", "title": "" }));
        let error = read(without.clone(), 6).unwrap_err();
        assert!(error.contains("withheld"), "{error}");
        assert_eq!(
            read(without, 5).map(|page| page.map(|page| page.withheld)),
            Ok(Some(false))
        );
        for withheld in [true, false] {
            let page = json!({
                "name": "*web*", "address": "https://x/", "title": "", "withheld": withheld,
            });
            assert_eq!(
                read(entry(page), 6).map(|page| page.map(|page| page.withheld)),
                Ok(Some(withheld))
            );
        }
    }

    #[test]
    fn a_page_entry_is_read_whole_or_refused() {
        let entry = |page| json!({ "id": 1, "path": null, "page": page });
        let read = |value: serde_json::Value| parse(value.as_object().unwrap(), 5);
        assert_eq!(read(json!({ "id": 1, "path": null })), Ok(None));
        assert_eq!(
            read(entry(
                json!({ "name": "*web: x*", "address": "https://x/", "title": "X" })
            )),
            Ok(Some(PageEntry {
                name: "*web: x*".into(),
                address: "https://x/".into(),
                title: "X".into(),
                withheld: false,
                owners: Vec::new(),
                calendar: false,
            }))
        );
        // The calendar's (ADR 0253).
        assert_eq!(
            read(entry(
                json!({ "name": "*web*", "address": "https://x/", "title": "", "calendar": true })
            ))
            .map(|page| page.map(|page| page.calendar)),
            Ok(Some(true))
        );
        assert!(
            read(entry(
                json!({ "name": "*web*", "address": "https://x/", "title": "", "calendar": "yes" })
            ))
            .is_err()
        );
        // Its sides' keys (ADR 0253): a key too long, or one not a string, is left out.
        let long = "a".repeat(65);
        assert_eq!(
            read(entry(json!({
                "name": "*web*", "address": "http://x/", "title": "",
                "owners": ["plain", long, 7, "0123"],
            })))
            .map(|page| page.map(|page| page.owners)),
            Ok(Some(vec!["plain".to_owned(), "0123".to_owned()]))
        );
        // Withheld, as a page from a native session's reply is (ADR 0198).
        assert_eq!(
            read(entry(
                json!({ "name": "*web*", "address": "http://x/", "title": "", "withheld": true })
            ))
            .map(|page| page.map(|page| page.withheld)),
            Ok(Some(true))
        );
        assert!(
            read(entry(
                json!({ "name": "*web*", "address": "http://x/", "title": "", "withheld": 1 })
            ))
            .is_err()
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
