//! The plan's usage asked of a `claude` started for the question alone (ADR 0208), when no
//! native session runs to ask: `initialize` and `get_usage` over the control protocol, and no
//! prompt, so no model is called and no token is spent.
//!
//! Must not depend on: `app`, `dispatch` or `config`; the caller gives what the configuration
//! says, and runs [`run`] on a thread of its own.
//!
//! - The run is `oneshot`'s, kept to itself: no tool, no MCP server, no project setting, no
//!   session kept, Remote Control off, in a new private directory in [`USAGE_PROBE`], which the
//!   sessions list leaves out and an exit or a restart stops.
//! - Its input is oso's own two lines, and nothing else; its standard input then ends, and the
//!   CLI ends once it answered (measured, CLI 2.1.332: about 2 s, the breakdown included).
//! - Its answer is read as a native session's are (`wire`): the line that answers oso's
//!   `get_usage`, by its id.

use std::path::PathBuf;
use std::time::Duration;

use super::driver::claude::wire::control::{Request, request};
use super::driver::claude::wire::usage_report::Report;
use super::driver::claude::wire::{Own, parse};
use super::driver::event::Event;
use super::oneshot::{self, Oneshot, Running, USAGE_PROBE};

/// How long the answer may take: the run is killed past it.
pub const LIMIT: Duration = Duration::from_secs(15);
/// The most bytes of the run's output read: `initialize`'s answer lists every command, agent
/// and model, and `get_usage`'s the breakdown.
const MAX_OUTPUT: usize = 4 * 1024 * 1024;
/// The id `get_usage` is asked with, after `initialize`'s.
const ASKED: u64 = 1;

/// What a question needs.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The breakdown of what spends the limits is asked for.
    pub breakdown: bool,
    /// The person's terminal settings, whose shell runs `claude` as a session's does.
    pub terminal: crate::terminal::shell::Settings,
    /// `[sessions] claude`, if set.
    pub claude: Option<PathBuf>,
    /// `[sessions] env`.
    pub session_env: Vec<String>,
    /// oso's state directory.
    pub state: PathBuf,
    /// The run's own directory's name, under [`USAGE_PROBE`].
    pub name: String,
    /// Where the run keeps its `claude`, for an exit to stop it.
    pub running: Running,
}

/// What the run reads on its standard input: `initialize`, then `get_usage`.
pub fn input(breakdown: bool) -> Vec<u8> {
    let mut input = request(0, Request::Initialize);
    input.push_str(&request(ASKED, Request::UsageReport { breakdown }));
    input.into_bytes()
}

/// Asks `ask`'s question within [`LIMIT`], on the caller's thread, which it holds as long.
///
/// # Errors
///
/// Why no usage came, for the echo area: it names no path.
pub fn run(ask: &Ask) -> Result<Report, String> {
    let input = input(ask.breakdown);
    let output = oneshot::run(&Oneshot {
        terminal: &ask.terminal,
        claude: ask.claude.as_deref(),
        session_env: &ask.session_env,
        state: &ask.state,
        directory: USAGE_PROBE,
        name: &ask.name,
        arguments: oneshot::control_arguments(),
        input: &input,
        limit: LIMIT,
        max_answer: MAX_OUTPUT,
        running: &ask.running,
    })?;
    answer(&output)
}

/// What the run's `output` answered to `get_usage`.
///
/// # Errors
///
/// Why it holds no usage: no answer, a refusal, or an answer that says none.
pub fn answer(output: &[u8]) -> Result<Report, String> {
    for line in output.split(|b| *b == b'\n') {
        let Event::Claude(Own::Answer(answer)) = parse(line) else {
            continue;
        };
        if answer.id != Some(ASKED) {
            continue;
        }
        if let Some(why) = answer.error {
            return Err(format!("the CLI refused: {why}"));
        }
        return answer
            .report
            .map(|report| *report)
            .ok_or_else(|| "its answer held no usage".to_owned());
    }
    Err("it did not answer".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{answer, input};

    #[test]
    fn the_input_is_initialize_then_get_usage() {
        let lines = String::from_utf8(input(false)).unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains(r#""request_id":"oso-0""#), "{}", lines[0]);
        assert!(
            lines[0].contains(r#""subtype":"initialize""#),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains(r#""request_id":"oso-1""#), "{}", lines[1]);
        assert!(
            lines[1].contains(r#""skip_behaviors":true"#),
            "{}",
            lines[1]
        );
        let asked = String::from_utf8(input(true)).unwrap();
        assert!(!asked.contains("skip_behaviors"), "{asked}");
    }

    #[test]
    fn the_answer_is_the_line_that_answers_get_usage() {
        let usage = r#"{"session":{"total_cost_usd":0},"rate_limits_available":true,"rate_limits":{"limits":[{"kind":"weekly_all","percent":54}]}}"#;
        let line = |id: &str, body: &str| {
            format!(
                r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{body}}}}}"#
            )
        };
        let output = [
            line("oso-0", r#"{"commands":[]}"#),
            "not json".to_owned(),
            line("oso-7", usage),
            line("oso-1", usage),
        ]
        .join("\n");
        let report = answer(output.as_bytes()).unwrap();
        assert_eq!(report.limits[0].percent, Some(54.0));
        let refused = r#"{"type":"control_response","response":{"subtype":"error","request_id":"oso-1","error":"nope"}}"#;
        assert_eq!(
            answer(refused.as_bytes()),
            Err("the CLI refused: nope".to_owned())
        );
        assert_eq!(
            answer(line("oso-1", r#"{"commands":[]}"#).as_bytes()),
            Err("its answer held no usage".to_owned())
        );
        assert_eq!(answer(b""), Err("it did not answer".to_owned()));
    }
}
