//! What a tangle says (ADR 0228, "Reporting"): a line in the echo area, `Tangled 12 blocks to 3
//! files (1 unchanged)`, with the first error when a write failed, and `*Tangle*`, a row a target
//! of the latest run with its outcome, its block count, its mode when set and its path. Neither
//! holds any of the targets' text.
//!
//! Must not depend on: the editor or the thread; these only turn rows into text.

use std::fmt::Write as _;
use std::path::Path;

use super::work::{Row, shown};
use crate::saver::tangle::Outcome;

/// What a target that was not written because of a buffer says.
const CONFLICT: &str = "a buffer visiting it has unsaved changes";

/// `n` and `one`, or its plural with an `s`.
fn counted(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The word a row's outcome shows, and why it failed, if it did.
fn outcome(row: &Row) -> (&'static str, Option<&str>) {
    match &row.outcome {
        Some(Outcome::Created) => ("created", None),
        Some(Outcome::Written) => ("written", None),
        Some(Outcome::Unchanged) => ("unchanged", None),
        Some(Outcome::Failed(why)) => ("failed", Some(why)),
        None => ("conflict", Some(CONFLICT)),
    }
}

/// The echo area's line for `rows`, paths shown from `home`.
pub(super) fn said(rows: &[Row], home: &Path) -> String {
    let done: Vec<&Row> = (rows.iter())
        .filter(|row| outcome(row).1.is_none())
        .collect();
    let blocks = counted(done.iter().map(|row| row.blocks).sum(), "block");
    let unchanged = (done.iter())
        .filter(|row| row.outcome == Some(Outcome::Unchanged))
        .count();
    let unchanged = if unchanged == 0 {
        String::new()
    } else {
        format!(" ({unchanged} unchanged)")
    };
    let failed = rows
        .iter()
        .find_map(|row| outcome(row).1.map(|why| (row, why)));
    match failed {
        None => format!(
            "Tangled {blocks} to {}{unchanged}",
            counted(done.len(), "file")
        ),
        Some((row, why)) => format!(
            "Tangled {blocks} to {} of {}{unchanged}; failed: {}: {why}",
            done.len(),
            counted(rows.len(), "file"),
            shown(&row.path, home)
        ),
    }
}

/// `*Tangle*`'s text for `rows`, tangled from the Org file `name`: a line saying so, then a
/// row a target, in the order of `rows`.
pub(super) fn text(name: &str, rows: &[Row], home: &Path) -> String {
    let mut text = format!("Tangled from {name}\n");
    for row in rows {
        let (word, why) = outcome(row);
        let mode = row
            .mode
            .map_or_else(String::new, |mode| format!("{mode:04o}"));
        let _ = write!(
            text,
            "{word:<9}  {:<9}  {mode:<4}  {}",
            counted(row.blocks, "block"),
            shown(&row.path, home)
        );
        if let Some(why) = why {
            let _ = write!(text, ": {why}");
        }
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{said, text};
    use crate::app::org::work::Row;
    use crate::saver::tangle::Outcome;

    fn row(path: &str, blocks: usize, mode: Option<u32>, outcome: Option<Outcome>) -> Row {
        Row {
            path: PathBuf::from(path),
            blocks,
            mode,
            outcome,
        }
    }

    #[test]
    fn the_echo_counts_blocks_files_and_the_unchanged() {
        let home = Path::new("/home/me");
        let rows = [
            row("/home/me/.zshrc", 5, Some(0o755), Some(Outcome::Written)),
            row("/home/me/a.toml", 6, None, Some(Outcome::Created)),
            row("/etc/b", 1, None, Some(Outcome::Unchanged)),
        ];
        assert_eq!(
            said(&rows, home),
            "Tangled 12 blocks to 3 files (1 unchanged)"
        );
        assert_eq!(said(&rows[1..2], home), "Tangled 6 blocks to 1 file");
        assert_eq!(
            said(&[row("/x", 1, None, Some(Outcome::Written))], home),
            "Tangled 1 block to 1 file"
        );
    }

    #[test]
    fn the_echo_names_the_first_failure_and_counts_what_was_done() {
        let home = Path::new("/home/me");
        let rows = [
            row("/home/me/a", 4, None, Some(Outcome::Written)),
            row(
                "/home/me/x",
                3,
                None,
                Some(Outcome::Failed("Permission denied".into())),
            ),
            row("/home/me/y", 2, None, None),
            row("/home/me/b", 5, None, Some(Outcome::Unchanged)),
        ];
        assert_eq!(
            said(&rows, home),
            "Tangled 9 blocks to 2 of 4 files (1 unchanged); failed: ~/x: Permission denied"
        );
    }

    #[test]
    fn the_report_has_a_row_a_target_and_no_text_of_theirs() {
        let home = Path::new("/home/me");
        let rows = [
            row("/home/me/.zshrc", 2, Some(0o755), Some(Outcome::Written)),
            row("/home/me/a.toml", 1, None, Some(Outcome::Unchanged)),
            row("/home/me/y", 1, None, None),
        ];
        assert_eq!(
            text("init.org", &rows, home),
            concat!(
                "Tangled from init.org\n",
                "written    2 blocks   0755  ~/.zshrc\n",
                "unchanged  1 block          ~/a.toml\n",
                "conflict   1 block          ~/y: a buffer visiting it has unsaved changes\n",
            )
        );
    }
}
