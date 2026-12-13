//! Explaining a session's last look, or a saved screen, with the rules in force
//! (`session-explain`, `session-explain-file`), for the sessions worker.
//!
//! Must not depend on: `app` or `dispatch`.

use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;

use oso_platform::file_meta::open_for_reading;

use super::{Core, Out, SessionKey};
use crate::sessions::engine::{evaluate, evaluate_within};
use crate::sessions::explain;
use crate::sessions::screen::Evidence;

/// The largest saved screen `session-explain-file` reads.
pub const MAX_EXPLAIN_BYTES: u64 = 256 * 1024;

impl Core {
    /// The explanation of session `key`'s last look, judged again with the rules in force.
    pub(super) fn explain(&self, key: SessionKey, there: bool) -> Out {
        match self.sessions.get(&key).and_then(|s| s.evidence.as_ref()) {
            Some(evidence) => {
                let verdict = evaluate(&self.rules, evidence);
                let what = "the session's screen";
                Out::Explained(
                    Some(key),
                    explain::text(what, &self.rules, evidence, &verdict),
                    there,
                )
            }
            None => Out::Unexplained(
                Some(key),
                "Nothing of that session's screen was looked at yet".into(),
                there,
            ),
        }
    }

    /// Reads the saved screen at `path` and explains it with the rules in force.
    pub(super) fn explain_file(&self, path: &Path, there: bool) -> Out {
        match read_screen(path) {
            Ok(text) => {
                let shown = path.display().to_string();
                let evidence = Evidence::from_text(&text);
                let verdict = evaluate_within(&self.rules, &evidence, self.budget, &HashSet::new());
                Out::Explained(
                    None,
                    explain::text(&shown, &self.rules, &evidence, &verdict),
                    there,
                )
            }
            Err(why) => Out::Unexplained(
                None,
                format!("Cannot explain that screen file: {why}"),
                there,
            ),
        }
    }
}

/// The text of the regular file at `path`, of at most [`MAX_EXPLAIN_BYTES`], invalid UTF-8
/// replaced.
fn read_screen(path: &Path) -> Result<String, String> {
    let (file, metadata) = match open_for_reading(path) {
        Ok(Some(opened)) => opened,
        Ok(None) => return Err("it is not a regular file".to_owned()),
        Err(e) => return Err(e.to_string()),
    };
    let too_large = || format!("it is larger than {} KiB", MAX_EXPLAIN_BYTES / 1024);
    if metadata.len() > MAX_EXPLAIN_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(MAX_EXPLAIN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_EXPLAIN_BYTES {
        return Err(too_large());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
