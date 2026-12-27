//! What a native session does now, in oso's words, for the row above its composer (ADR 0327, ADR
//! 0304): `⠹ 1m 32s · Bash · C-c C-k stops` while a turn runs, `done 42 s · $0.23` once it ended.
//!
//! Must not depend on: threads, the UI, the clock or how a frame is drawn; the caller gives the
//! times, the mark's frame and the key.
//!
//! - Of what the session runs, only a tool's name is said, never what it works on, and a name that
//!   is not plain ASCII is `tool`: none of the stream's text stands beside oso's words.
//! - `word`: the same in one short word of oso's, for the session's row of `*Spaces*` (ADR 0306).
//! - Where they do not fit, parts drop from the end; the mark and a state's word never do.

#[cfg(test)]
mod tests;
pub mod word;

use oso_core::minibuffer::cells_of;

use super::ending::Ended;
use super::rows::{Kind, Row, Tool, ToolState};
use crate::sessions::driver::event::call::{self, Server};

/// The most cells of a tool's name.
const NAME: usize = 24;
/// What stands between two parts.
const BETWEEN: &str = " · ";
/// Of a message sent into the turn under way.
const STEERED: &str = "steered, not read yet";

/// What a session does now.
#[derive(Debug, Clone, PartialEq)]
pub enum Doing {
    /// Its process starts.
    Starting,
    /// Its process was told to end, and has not yet.
    Stopping,
    /// Its turn was asked to stop.
    Interrupting,
    /// Its conversation is being compacted, for so many seconds.
    Compacting(u64),
    /// A turn runs: for how many seconds, what runs in it, and whether a message sent into it is
    /// not read yet (ADR 0303).
    Running {
        seconds: u64,
        what: Option<String>,
        steered: bool,
    },
    /// Its newest turn ended, and no message was sent since.
    Ended(End),
}

/// How a turn ended, in how long, and what it alone cost, where those are known.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct End {
    pub how: How,
    pub millis: Option<u64>,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Done,
    Interrupted,
    Failed,
}

/// How a piece of the words is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The mark of what runs.
    Running,
    /// All that is said quietly.
    Quiet,
    /// A key.
    Key,
    /// The word of a turn that failed.
    Failed,
}

/// A piece of the words and how it is drawn.
pub type Piece = (String, Tone);

impl Doing {
    /// Its words in at most `width` cells, `mark` being the frame of what runs and `stop` the key
    /// that stops a turn, if one does.
    pub fn words(&self, mark: &str, stop: Option<&str>, width: usize) -> Vec<Piece> {
        let mut parts = self.parts(mark, stop);
        let cells = |part: &Vec<Piece>| part.iter().map(|(text, _)| cells_of(text)).sum::<usize>();
        while parts.len() > 1 && parts.iter().map(cells).sum::<usize>() > width {
            parts.pop();
        }
        parts.into_iter().flatten().collect()
    }

    /// Its words, the first never to drop and the others from the last.
    fn parts(&self, mark: &str, stop: Option<&str>) -> Vec<Vec<Piece>> {
        let quiet = |text: String| (text, Tone::Quiet);
        match self {
            Self::Starting => vec![vec![quiet("starting…".to_owned())]],
            Self::Stopping => vec![vec![quiet("stopping…".to_owned())]],
            Self::Interrupting => vec![vec![quiet("interrupting…".to_owned())]],
            Self::Compacting(seconds) => vec![
                vec![
                    (mark.to_owned(), Tone::Running),
                    quiet(" compacting".to_owned()),
                ],
                vec![quiet(format!(" {}", clock(*seconds)))],
            ],
            Self::Running {
                seconds,
                what,
                steered,
            } => {
                let mut parts = vec![
                    vec![(mark.to_owned(), Tone::Running)],
                    vec![quiet(format!(" {}", clock(*seconds)))],
                ];
                parts.extend((what.iter()).map(|what| vec![quiet(format!("{BETWEEN}{what}"))]));
                if *steered {
                    parts.push(vec![quiet(format!("{BETWEEN}{STEERED}"))]);
                }
                parts.extend(stop.map(|key| {
                    vec![
                        quiet(BETWEEN.to_owned()),
                        (key.to_owned(), Tone::Key),
                        quiet(" stops".to_owned()),
                    ]
                }));
                parts
            }
            Self::Ended(end) => end.parts(),
        }
    }

    /// Whether its words go on as time passes: the mark turns, and the seconds count.
    pub fn moves(&self) -> bool {
        matches!(self, Self::Compacting(_) | Self::Running { .. })
    }
}

impl End {
    /// The turn's whose result is `ended`.
    pub fn of(ended: &Ended) -> Self {
        let how = if ended.result.interrupted() {
            How::Interrupted
        } else if ended.result.failed() {
            How::Failed
        } else {
            How::Done
        };
        Self {
            how,
            millis: ended.result.millis,
            cost_usd: ended.cost_usd,
        }
    }

    fn parts(self) -> Vec<Vec<Piece>> {
        let word = match self.how {
            How::Done => ("done".to_owned(), Tone::Quiet),
            How::Interrupted => ("interrupted".to_owned(), Tone::Quiet),
            How::Failed => ("failed".to_owned(), Tone::Failed),
        };
        let mut parts = vec![vec![word]];
        parts.extend((self.millis).map(|millis| vec![(format!(" {}", took(millis)), Tone::Quiet)]));
        let cost = self.cost_usd.map(price);
        parts.extend(cost.map(|cost| vec![(format!("{BETWEEN}{cost}"), Tone::Quiet)]));
        parts
    }
}

/// What runs in a turn, its tools by the name `N` says.
enum Runs<N> {
    /// Nothing, as between two events.
    Nothing,
    /// So many calls of one name.
    Tools(N, usize),
    /// So many calls, of several names.
    Several(usize),
    /// No tool, but what streams: `thinking` or `writing`.
    Streams(&'static str),
}

/// What runs in the turn whose rows are `turn`, of the session's own: its tools, each called as
/// `name` says, else what streams.
fn runs<N: PartialEq>(turn: &[Row], name: impl Fn(&Tool) -> N) -> Runs<N> {
    let mut names: Vec<(N, usize)> = Vec::new();
    for row in turn.iter().filter(|row| row.depth == 0) {
        let Kind::Tools(tools) = &row.kind else {
            continue;
        };
        for tool in tools {
            if matches!(tool.state, ToolState::Streaming | ToolState::Running) {
                let name = name(tool);
                match names.iter_mut().find(|(known, _)| *known == name) {
                    Some((_, count)) => *count += 1,
                    None => names.push((name, 1)),
                }
            }
        }
    }
    if names.len() > 1 {
        return Runs::Several(names.iter().map(|(_, count)| count).sum());
    }
    if let Some((name, count)) = names.pop() {
        return Runs::Tools(name, count);
    }
    (turn.iter().rev())
        .filter(|row| row.depth == 0)
        .find_map(|row| match &row.kind {
            Kind::Thinking {
                streaming: true, ..
            } => Some(Runs::Streams("thinking")),
            Kind::Reply {
                streaming: true, ..
            } => Some(Runs::Streams("writing")),
            _ => None,
        })
        .unwrap_or(Runs::Nothing)
}

/// What runs in the turn whose rows are `turn`, of the session's own: its one tool, or how many,
/// else what streams; none between events.
pub fn what_runs(turn: &[Row]) -> Option<String> {
    match runs(turn, |tool| {
        tool_name(&tool.name, tool.server.as_ref(), tool.kind)
    }) {
        Runs::Nothing => None,
        Runs::Tools(name, 1) => Some(name),
        Runs::Tools(name, count) => Some(format!("{name} ×{count}")),
        Runs::Several(count) => Some(format!("{count} tools")),
        Runs::Streams(word) => Some(word.to_owned()),
    }
}

/// A tool's name as oso says it beside its own words: `server:tool` of an MCP server's, cut at
/// [`NAME`] cells; `tool` for one with more than ASCII letters, digits, `_`, `-`, `.` in it.
fn tool_name(name: &str, server: Option<&Server>, kind: call::Kind) -> String {
    let plain = |part: &str| {
        let holds = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
        !part.is_empty() && part.chars().all(holds)
    };
    let said = match server {
        // By whatever name a backend starts one.
        _ if kind == call::Kind::Agent => "Agent".to_owned(),
        Some(Server { name, tool }) if plain(name) && plain(tool) => format!("{name}:{tool}"),
        None if plain(name) => name.to_owned(),
        _ => return "tool".to_owned(),
    };
    if said.len() <= NAME {
        return said;
    }
    // ASCII alone, so a byte is a cell.
    format!("{}…", &said[..NAME - 1])
}

/// How long something has run, a second at a time: `12s`, `1m 32s`, `1h 04m`.
pub fn clock(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// How long something took: `850 ms`, `4.2 s`, `42 s`, `2 min 14 s`.
pub fn took(millis: u64) -> String {
    match millis {
        0..1000 => format!("{millis} ms"),
        1000..10_000 => format!("{}.{} s", millis / 1000, millis % 1000 / 100),
        10_000..60_000 => format!("{} s", millis / 1000),
        _ => format!("{} min {} s", millis / 60_000, millis % 60_000 / 1000),
    }
}

/// A turn's price in cents, and one below a cent as that.
fn price(usd: f64) -> String {
    if usd > 0.0 && usd < 0.01 {
        return "under $0.01".to_owned();
    }
    format!("${usd:.2}")
}
