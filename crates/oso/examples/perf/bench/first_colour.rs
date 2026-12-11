//! The phase that opens a large Markdown, Rust and JSON file in a window that is already up,
//! and times its first screen with colour from its highlights, once all of it has loaded (ADR
//! 0278): a small parse of the shown range colours it before the whole first parse ends. Only
//! reported.
//!
//! Must not depend on: anything but the harness's own pacing, from the module above, and its
//! temporary directory, which is removed however the phase ends.

use std::path::Path;

use serde_json::{Value, json};

use super::{FRAME_TIMEOUT, LOAD_TIMEOUT, has_frame, us_to_ms};
use crate::app::App;
use crate::files::TempDir;
use crate::report::Report;

/// Each file's size: large, and under the 2 MiB a buffer may have to be highlighted.
const BYTES: usize = 2_000_000;

/// Markdown with headings, inline markup, a list and a fence of Rust.
const MARKDOWN: &str = "# A heading\n\nSome *text*, **strong**, `code` and [a link](https://example.com).\n\n- an item\n- another\n\n```rust\nfn main() {\n    let x = 1;\n}\n```\n\n## Another heading\n\nMore text that runs on for a while, as a paragraph of prose does.\n\n";

/// Rust with comments, strings, attributes and items.
const RUST: &str = r#"/// A point on the grid.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub row: usize,
    pub column: usize,
}

impl Point {
    /// The point below.
    pub fn below(self, rows: usize) -> Option<Self> {
        let row = self.row.checked_add(rows)?;
        // Kept on the grid.
        Some(Self { row, ..self })
    }
}

fn describe(point: Point) -> String {
    format!("{}:{}\n", point.row, point.column)
}

"#;

/// Opens each file `runs` times, each in a new process, as `first_colour_*_ms`.
pub(super) fn first_colour(exe: &Path, runs: usize, report: &mut Report) -> Result<(), String> {
    let dir = TempDir::new("first-colour")
        .map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let files = [
        ("markdown", "big.md", repeated(MARKDOWN)),
        ("rust", "big.rs", repeated(RUST)),
        ("json", "big.json", json_text()),
    ];
    for (name, file, text) in files {
        let path = dir.file(file);
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        let path = path.to_str().ok_or("the temporary path is not UTF-8")?;
        let mut colour = Vec::new();
        for _ in 0..runs {
            let mut app = App::start(exe, None)?;
            app.wait_until("first frame", FRAME_TIMEOUT, has_frame)?;
            app.call("open-file", Some(json!({ "path": path })))?;
            let coloured = |t: &Value| t["load"]["first_colour_us"].is_u64();
            let timings = app.wait_until("first colour", LOAD_TIMEOUT, coloured)?;
            colour.extend(us_to_ms(&timings["load"]["first_colour_us"]));
            app.stop();
        }
        report.add(&format!("first_colour_{name}_ms"), colour);
    }
    Ok(())
}

/// `unit` repeated, cut at a line to at most [`BYTES`].
fn repeated(unit: &str) -> String {
    let text = unit.repeat(BYTES / unit.len() + 1);
    let end = text[..BYTES].rfind('\n').map_or(0, |at| at + 1);
    text[..end].to_owned()
}

/// A JSON object of about [`BYTES`], shaped as a grammar's file: a few keys, then one large
/// object of small ones.
fn json_text() -> String {
    let item = |n: usize| {
        format!(
            "    \"rule{n}\": {{\"type\": \"SEQ\", \"count\": 12, \"ok\": true, \"members\": [\"a\", null]}}"
        )
    };
    let count = (BYTES - 100) / (item(100_000).len() + 2);
    let items: Vec<String> = (0..count).map(item).collect();
    let items = items.join(",\n");
    format!("{{\n  \"name\": \"x\",\n  \"rules\": {{\n{items}\n  }},\n  \"total\": 3\n}}\n")
}
