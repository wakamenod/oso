//! `*Agent*`'s rows (ADR 0085): each with the time since the channel started, which
//! `*Browser log*` begins its rows with too (ADR 0206, B6a), and those that can come many times
//! a second at most once every few seconds.
//!
//! Must not depend on: the channel's connections; these only write rows.

use std::time::{Duration, Instant};

use super::OFTEN;
use crate::app::App;

impl App {
    /// Logs `row`, which can come many times a second, at most once every few seconds, with
    /// how many came since.
    pub(in crate::app) fn agent_log_often(&mut self, row: &'static str) {
        let now = Instant::now();
        let (at, count) = self.agent.often.entry(row).or_insert((None, 0));
        *count += 1;
        if at.is_none_or(|at| now.duration_since(at) >= OFTEN) {
            let count = std::mem::take(count);
            *at = Some(now);
            let times = if count > 1 {
                format!(" ({count} times)")
            } else {
                String::new()
            };
            self.agent_log(&format!("{row}{times}"));
        }
    }

    /// Adds a row to `*Agent*`, with the time since the channel started.
    pub(in crate::app) fn agent_log(&mut self, row: &str) {
        let time = self.agent_log_time();
        self.editor.agent_log(&format!("{time}  {row}"));
    }

    /// How long the channel has been on, as `*Agent*` and `*Browser log*` begin their rows:
    /// `+MM:SS`.
    pub(in crate::app) fn agent_log_time(&self) -> String {
        let since = self.agent.started.map_or(Duration::ZERO, |at| at.elapsed());
        let seconds = since.as_secs();
        format!("+{:02}:{:02}", seconds / 60, seconds % 60)
    }
}
