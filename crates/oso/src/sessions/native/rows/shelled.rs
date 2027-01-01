//! The row of a shell command the person ran from the composer (ADR 0374): the command, the last
//! lines it wrote and how it ended. And that of a project's run that they handed over (ADR 0361, step 12),
//! with the first lines of what goes, as the counts of its tests come first.
//!
//! Must not depend on: the UI, or what runs the command; the host says what it wrote.

use super::{Kind, RowChange, Rows};
use crate::sessions::send::output::parted;

/// The most lines of its output a row holds.
pub const MAX_LINES: usize = 12;
/// The most characters of such a line.
const MAX_LINE: usize = 400;

/// A command of the person's, as its row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelled {
    /// Which of its session's commands it is.
    pub number: u64,
    pub command: String,
    /// It is a run of a project's, handed over.
    pub run: bool,
    /// The last lines of what it wrote, or of a run the first of what goes.
    pub lines: Vec<String>,
    /// Whether it wrote more than those.
    pub more: bool,
    pub how: How,
    pub goes: Goes,
}

/// Whether a command's output goes to the session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Goes {
    /// It went, or there is none kept to go.
    #[default]
    No,
    /// With the next message.
    Next,
    /// It may hold a secret: once the person allows it.
    Held,
    /// The person took it out.
    Out,
}

/// Where a command is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    Running,
    /// It was asked to stop.
    Stopping,
    /// It ended: whether well, what is said of that, and after how long.
    Ended {
        well: bool,
        said: String,
        millis: u64,
    },
}

impl Shelled {
    /// Command `number` of its session, which began now.
    pub fn new(number: u64, command: String) -> Self {
        Self {
            number,
            command,
            run: false,
            lines: Vec::new(),
            more: false,
            how: How::Running,
            goes: Goes::No,
        }
    }

    /// A run of `command` that ended as `how`, of which `text` goes.
    pub fn of_run(command: String, text: impl Iterator<Item = String>, how: How) -> Self {
        let mut run = Self::new(0, command);
        // As the last lines are taken, the newest first, and then put in order.
        run.wrote(text);
        run.lines.reverse();
        Self {
            run: true,
            how,
            ..run
        }
    }

    pub fn ended(&self) -> bool {
        matches!(self.how, How::Ended { .. })
    }

    /// Takes the last lines of its output from `lines`, the newest first, `more` if the output
    /// had lines before them.
    pub fn wrote(&mut self, lines: impl Iterator<Item = String>) {
        let mut newest: Vec<String> = lines.take(MAX_LINES + 1).collect();
        self.more = newest.len() > MAX_LINES;
        newest.truncate(MAX_LINES);
        newest.reverse();
        for line in &mut newest {
            if let Some((at, _)) = line.char_indices().nth(MAX_LINE) {
                line.truncate(at);
                line.push('…');
            }
        }
        self.lines = newest;
    }
}

/// Whether a row of `kind` is the person's message with outputs in it, which stand folded, as they stand
/// above it already.
pub(super) fn holds_outputs(kind: &Kind) -> bool {
    matches!(kind, Kind::Prompt(text) if parted(text).is_some())
}

impl Rows {
    /// Adds the row of `command`, which ended.
    pub fn shelled(&mut self, command: Shelled) -> RowChange {
        self.push(Kind::Shelled(Box::new(command)), 0, false)
    }

    /// Whether command `number`'s output goes changed: its row, if it has one that said otherwise.
    pub fn shelled_goes(&mut self, number: u64, goes: Goes) -> Option<RowChange> {
        let at = (self.rows.iter())
            .rposition(|row| matches!(&row.kind, Kind::Shelled(it) if it.number == number))?;
        match &mut self.rows[at].kind {
            Kind::Shelled(it) if it.goes != goes => it.goes = goes,
            _ => return None,
        }
        Some(RowChange::Changed(at))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use oso_core::rope::Rope;

    use super::*;
    use crate::sessions::driver::Driver;
    use crate::sessions::native::render::{persons_lines, render, sending_rows};
    use crate::sessions::send::output::{Output, with_blocks};

    /// The outputs in the person's message are one line, which opens on all that went.
    #[test]
    fn the_outputs_in_a_message_stand_folded_and_open() {
        let output = Output::of("ls", &Rope::from("a\nb\n"), "done".into());
        let block = output.block(Driver::Claude);
        for (wrote, shown) in [
            ("why?\nsay", "〉why?\n  say\n  ▸ output of ! ls\n"),
            ("", "〉▸ output of ! ls\n"),
        ] {
            let mut rows = Rows::new("/w".into());
            let text = with_blocks(wrote, [&*block]);
            rows.push(Kind::Prompt(text.clone()), 0, false);
            let drawn = |rows: &Rows| {
                let row = &rows.rows()[0];
                let drawn = render(row, Path::new("/w"), 80).text;
                assert_eq!(drawn.lines().count(), persons_lines(&text, row.folded));
                drawn
            };
            assert_eq!(drawn(&rows), shown);
            assert_eq!(rows.toggle(0, None), Some(RowChange::Changed(0)));
            let open = drawn(&rows);
            assert!(open.contains("▾ output of ! ls\n"), "{open}");
            assert!(open.ends_with("  ```\n  a\n  b\n  ```\n"), "{open}");
        }
        let mut rows = Rows::new("/w".into());
        rows.push(Kind::Prompt("why?".into()), 0, false);
        assert_eq!(rows.toggle(0, None), None, "nothing to open");
        // One on its way opens on no key, so it has no sign, only the sign's place.
        let mut rows = Rows::new("/w".into());
        assert_eq!(rows.sent(&with_blocks("why?", [&*block])), None);
        let sending = sending_rows(&rows, "claude").text;
        assert_eq!(sending, "… why?\n    output of ! ls\n");
    }

    #[test]
    fn a_commands_row_says_whether_its_output_goes() {
        let mut rows = Rows::new("/w".into());
        let mut command = Shelled::new(3, "ls".into());
        command.how = How::Ended {
            well: true,
            said: "done".into(),
            millis: 10,
        };
        rows.shelled(command);
        let said = |rows: &Rows| render(&rows.rows()[0], Path::new("/w"), 80).text;
        assert!(!said(&rows).contains("sen"));
        for (goes, words) in [
            (Goes::Next, "goes next · d takes it out\n"),
            (Goes::Held, "may hold a secret · + sends it\n"),
            (Goes::Out, "not sent · + sends it\n"),
        ] {
            assert_eq!(rows.shelled_goes(3, goes), Some(RowChange::Changed(0)));
            assert_eq!(rows.shelled_goes(3, goes), None, "the same");
            assert!(said(&rows).ends_with(words), "{}", said(&rows));
        }
        assert_eq!(rows.shelled_goes(4, Goes::Next), None);
    }
}
