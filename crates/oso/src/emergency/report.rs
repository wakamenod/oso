//! What came of writing the emergency copies, as the hook, the exit and the watchdog say it
//! (ADR 0062, ADR 0279).
//!
//! Must not depend on: `app`, winit or the editor; a report holds counts and a place, and never
//! text.

use std::path::{Path, PathBuf};

/// How writing the copies went. Holds no text, so it is safe to print.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Report {
    pub(super) directory: Option<PathBuf>,
    pub(super) wrote: usize,
    /// Copies wanted that are not on disk.
    pub(super) failed: usize,
    /// Buffers at risk whose verdict forbids a copy.
    pub(super) withheld: usize,
    /// Why some or all were not written.
    pub(super) problem: Option<String>,
}

impl Report {
    pub(super) fn is_empty(&self) -> bool {
        self.wrote == 0 && self.failed == 0 && self.withheld == 0 && self.problem.is_none()
    }
}

/// The plural of `copy` or `buffer` after `count`.
pub(super) fn plural(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut lines: Vec<String> = Vec::new();
        if self.wrote > 0 {
            let place = self.directory.as_deref().unwrap_or(Path::new("?"));
            lines.push(format!(
                "oso wrote {} emergency {} in {}",
                self.wrote,
                plural(self.wrote, "copy", "copies"),
                place.display()
            ));
        }
        if self.failed > 0 {
            lines.push(format!(
                "oso could not write {} emergency {}, and that text is lost",
                self.failed,
                plural(self.failed, "copy", "copies"),
            ));
        }
        if let Some(problem) = &self.problem {
            lines.push(format!("oso: {problem}"));
        }
        if self.withheld > 0 {
            lines.push(format!(
                "oso wrote no copy of {} unsaved {} that may hold secrets",
                self.withheld,
                plural(self.withheld, "buffer", "buffers"),
            ));
        }
        f.write_str(&lines.join("\n"))
    }
}
