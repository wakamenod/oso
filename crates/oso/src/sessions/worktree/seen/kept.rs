//! What a report's file holds of the files oso saw, and what is read again from one (ADR 0352, section 11).
//!
//! Must not depend on: files, git's runs, threads, the UI or the app; plain values in and out.
//!
//! - It holds ids, modes and paths: no file's text, and no name of a file that may hold secrets.
//! - Any program of the user's can write such a file, so an id that is none is refused.

use serde_json::{Map, Value, json};

use super::{Differ, Files, MAX_KEPT};
use crate::git::Id;

impl Files {
    /// It as a value; `list` with the files that differ, by which a later look can count those that changed.
    pub fn kept(&self, list: bool) -> Value {
        json!({
            "tree": self.tree,
            "commit": self.commit,
            "secret": self.secret,
            "differ": self.differ.as_ref().filter(|_| list),
        })
    }

    /// What [`Files::kept`] made `value` of; `None` if it is none.
    pub fn again(value: &Value) -> Option<Self> {
        let id = |key: &str| known_id(value.get(key)?.as_str()?);
        Some(Self {
            tree: id("tree")?,
            commit: id("commit")?,
            secret: usize::try_from(value.get("secret")?.as_u64()?).ok()?,
            differ: match value.get("differ")? {
                Value::Null => None,
                Value::Object(files) => Some(differ(files)?),
                _ => return None,
            },
        })
    }
}

fn differ(files: &Map<String, Value>) -> Option<Differ> {
    if files.len() > MAX_KEPT {
        return None;
    }
    let one = |(path, what): (&String, &Value)| {
        let what = what.as_str()?;
        let (mode, id) = what.split_once(' ')?;
        let octal = mode.len() == 6 && mode.bytes().all(|b| (b'0'..=b'7').contains(&b));
        (octal && known_id(id).is_some()).then(|| (path.clone(), what.to_owned()))
    };
    files.iter().map(one).collect()
}

/// `text` if it is a whole id of git's.
fn known_id(text: &str) -> Option<String> {
    Id::parse(text.as_bytes()).map(|id| id.as_str().to_owned())
}
