//! The row of a shell command the person ran from the composer (ADR 0374): the command, the last
//! lines it wrote and how it ended.
//!
//! Must not depend on: the UI, or what runs the command; the host says what it wrote.

use super::{Kind, RowChange, Rows};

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
    /// The last lines of what it wrote.
    pub lines: Vec<String>,
    /// Whether it wrote more than those.
    pub more: bool,
    pub how: How,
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
            lines: Vec::new(),
            more: false,
            how: How::Running,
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

impl Rows {
    /// Adds the row of `command`, which ended.
    pub fn shelled(&mut self, command: Shelled) -> RowChange {
        self.push(Kind::Shelled(Box::new(command)), 0, false)
    }
}
