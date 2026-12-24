//! `*usage*`'s text (ADR 0208): what a `get_usage` answer says, drawn as Claude Code's own
//! `/usage` dialog draws it. Each rate limit window is a line with its share used, a bar and
//! when it resets; then the usage credits, the session asked, and what has been spending the
//! limits.
//!
//! Must not depend on: threads, the clock or `app`; plain functions over a report and the
//! instant the caller gives as now.
//!
//! - Every text drawn is the report's, which `wire::usage_report` held to what reads as itself,
//!   or oso's own words.
//! - A window's bar is [`BAR`] cells wide: its used part in [`Highlight::UsageBar`], or
//!   [`Highlight::UsageWarning`] from [`WARN_AT`] percent and [`Highlight::UsageCritical`]
//!   from [`CRITICAL_AT`], or as the CLI grades it if that is worse; the rest dim.
//! - When a window resets is said as the time left, from the minute to the day.
//! - A window of a length oso knows, `session`'s five hours and a week's seven days, with its
//!   reset, has its pace: a tick, [`TICK`], on the bar's cell of the share of its time gone by,
//!   and on a line under the bar how far its use is over or under that share (ADR 0208,
//!   amended).

use std::fmt::Write as _;
use std::ops::Range;

use oso_core::syntax::Highlight;

use super::driver::claude::wire::usage_report::{
    Credits, Limit, Money, Report, SessionUse, Severity, Share, Spending,
};

/// How many cells a window's bar takes.
pub const BAR: usize = 20;
/// The share used from which a window is drawn as a warning, in percent.
pub const WARN_AT: f64 = 70.0;
/// The share used from which a window is drawn as critical, in percent.
pub const CRITICAL_AT: f64 = 90.0;
/// What marks a window's pace on its bar.
const TICK: &str = "\u{2503}";
/// How far, in percentage points, a window's use may be from its pace and be on it.
const ON_PACE: f64 = 5.0;
/// The column a line's figures start at, after its title.
const TITLE: usize = 29;
/// The column a window's bar starts at: after its title, its share and two spaces.
const BAR_COLUMN: usize = TITLE + 6;
/// The most columns a line of the breakdown takes: the float is at most 100 wide, with a
/// column of padding at each side.
const WIDTH: usize = 94;

/// `*usage*`'s text and its looks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawn {
    pub text: String,
    pub looks: Vec<(Range<usize>, Highlight)>,
}

impl Drawn {
    /// Adds `text`, in `look` if given.
    fn push(&mut self, text: &str, look: Option<Highlight>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(look) = look.filter(|_| !text.is_empty()) {
            self.looks.push((start..self.text.len(), look));
        }
    }

    /// Adds `text` dim.
    fn quiet(&mut self, text: &str) {
        self.push(text, Some(Highlight::SessionQuiet));
    }

    /// Adds `text` as a heading, and a line's end.
    fn heading(&mut self, text: &str) {
        self.push(text, Some(Highlight::SessionHeading));
        self.text.push('\n');
    }

    /// Leaves one line's end after the last part, not the blank line that parts it from a next.
    fn end(&mut self) {
        let end = self.text.trim_end_matches('\n').len();
        self.text.truncate(end);
        self.text.push('\n');
        for (range, _) in &mut self.looks {
            range.end = range.end.min(self.text.len());
        }
        self.looks.retain(|(range, _)| !range.is_empty());
    }
}

/// Who answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked<'a> {
    /// The native session of this name.
    Session(&'a str),
    /// A `claude` oso started for the question alone, whose session says nothing.
    Probe,
}

/// `*usage*` before an answer, or when none came: `note`, dim.
pub fn note(note: &str) -> Drawn {
    let mut drawn = Drawn::default();
    drawn.heading("Claude Code usage");
    drawn.quiet(&format!("  {note}\n"));
    drawn
}

/// `report` drawn, as `asked` answered it, at `now`, in seconds since the epoch; with the
/// breakdown of what spends the limits if `breakdown`, as it was asked for.
pub fn draw(report: &Report, now: i64, asked: Asked<'_>, breakdown: bool) -> Drawn {
    let mut drawn = Drawn::default();
    match &report.plan {
        Some(plan) => drawn.heading(&format!("Claude Code usage \u{b7} {plan}")),
        None => drawn.heading("Claude Code usage"),
    }
    limits(&mut drawn, report, now);
    drawn.text.push('\n');
    match (asked, &report.session) {
        (Asked::Session(name), Some(session)) => session_use(&mut drawn, name, session),
        (Asked::Session(_), None) => {}
        (Asked::Probe, _) => {
            drawn.quiet("No session runs: oso started a claude for this question alone.\n\n");
        }
    }
    match (&report.breakdown, breakdown) {
        (Some(spent), true) => spending(&mut drawn, spent.day.as_ref(), spent.week.as_ref()),
        (None, true) => drawn.quiet("The CLI gave no breakdown of what spends the limits.\n\n"),
        (_, false) => drawn.quiet("What spends the limits is not asked for: b asks for it.\n\n"),
    }
    drawn.end();
    drawn
}

/// The plan's limits.
fn limits(drawn: &mut Drawn, report: &Report, now: i64) {
    if !report.limits_apply {
        drawn.quiet("  Plan limits do not apply: an API key, Bedrock or Vertex is used.\n");
        return;
    }
    if report.limits.is_empty() {
        drawn.quiet("  The CLI gave no limit window.\n");
    }
    for limit in &report.limits {
        window(drawn, limit, now);
    }
    if let Some(credits) = &report.credits {
        credits_line(drawn, credits);
    }
}

/// One window's line.
fn window(drawn: &mut Drawn, limit: &Limit, now: i64) {
    drawn.push(&titled(&title(limit)), None);
    let look = look(limit.percent, limit.severity);
    let shown = limit
        .percent
        .map_or_else(|| "\u{2014}".to_owned(), |p| format!("{p:.0}%"));
    drawn.push(&format!("{shown:>4}"), look);
    drawn.text.push_str("  ");
    let filled = limit
        .percent
        .map_or(0, |percent| cells(percent / 100.0, f64::round));
    let pace = pace(limit, now);
    let used = Some(look.unwrap_or(Highlight::UsageBar));
    let bar = |drawn: &mut Drawn, range: Range<usize>| {
        let full = range.start..range.end.min(filled).max(range.start);
        drawn.push(&"\u{2588}".repeat(full.len()), used);
        drawn.quiet(&"\u{2591}".repeat(range.end - full.end));
    };
    match pace {
        Some(share) => {
            let tick = cells(share, f64::floor).min(BAR - 1);
            bar(drawn, 0..tick);
            drawn.push(TICK, Some(Highlight::SessionHeading));
            bar(drawn, tick + 1..BAR);
        }
        None => bar(drawn, 0..BAR),
    }
    if let Some(at) = limit.resets_at {
        drawn.quiet(&format!("  resets {}", time_left(at - now)));
    }
    drawn.text.push('\n');
    // On a line of its own, under the bar, so that a float of 75 columns fits the bar's line.
    if let (Some(share), Some(percent)) = (pace, limit.percent) {
        drawn.text.push_str(&format!("{:BAR_COLUMN$}", ""));
        let ahead = percent - share * 100.0;
        match ahead {
            ahead if ahead.abs() < ON_PACE => drawn.quiet("on pace"),
            ahead if ahead > 0.0 => drawn.quiet(&format!("{ahead:.0}% over pace")),
            ahead => drawn.quiet(&format!("{:.0}% under pace", -ahead)),
        }
        drawn.text.push('\n');
    }
}

/// The bar's cells for `share` of it, from 0 to 1, rounded by `round`, clamped to the bar.
fn cells(share: f64, round: fn(f64) -> f64) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share of the bar's cells, clamped to them"
    )]
    let cells = round(share * BAR as f64).clamp(0.0, BAR as f64) as usize;
    cells
}

/// The share of `limit`'s window gone by at `now`, from 0 to 1, for a window whose length oso
/// knows, with its reset within that length: `None` for any other.
fn pace(limit: &Limit, now: i64) -> Option<f64> {
    let length: i64 = match limit.kind.as_str() {
        _ if limit.model.is_some() => 7 * 86_400,
        "session" => 5 * 3600,
        kind if kind.starts_with("weekly") => 7 * 86_400,
        _ => return None,
    };
    let left = limit.resets_at?.checked_sub(now)?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a share of at most a week's seconds"
    )]
    let share = 1.0 - left as f64 / length as f64;
    (0 < left && left <= length).then_some(share)
}

/// The look of a window's share used, `percent`, which the CLI grades `severity`: none while
/// it has room.
fn look(percent: Option<f64>, severity: Severity) -> Option<Highlight> {
    let used = percent.unwrap_or(0.0);
    if severity == Severity::Critical || used >= CRITICAL_AT {
        Some(Highlight::UsageCritical)
    } else if severity == Severity::Warning || used >= WARN_AT {
        Some(Highlight::UsageWarning)
    } else {
        None
    }
}

/// A window's title, from its kind and model.
fn title(limit: &Limit) -> String {
    if let Some(model) = &limit.model {
        return format!("Current week ({model})");
    }
    match limit.kind.as_str() {
        "session" => "Current session".to_owned(),
        "weekly_all" => "Current week (all models)".to_owned(),
        "weekly_opus" => "Current week (Opus)".to_owned(),
        "weekly_sonnet" => "Current week (Sonnet only)".to_owned(),
        "" => "Limit".to_owned(),
        kind => capitalized(&kind.replace('_', " ")),
    }
}

/// `text` with its first letter in capitals.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `title` indented and padded to the figures' column, with two spaces after it at least.
fn titled(title: &str) -> String {
    format!("  {title:<width$}  ", width = TITLE - 4)
}

/// The time left until a reset `seconds` away, in words.
pub fn time_left(seconds: i64) -> String {
    if seconds <= 0 {
        return "any moment".to_owned();
    }
    let minutes = seconds / 60;
    let (hours, days) = (minutes / 60, minutes / 1440);
    match () {
        () if minutes == 0 => "in under a minute".to_owned(),
        () if hours == 0 => format!("in {minutes}m"),
        () if days == 0 && minutes % 60 == 0 => format!("in {hours}h"),
        () if days == 0 => format!("in {hours}h {}m", minutes % 60),
        () if hours % 24 == 0 => format!("in {days}d"),
        () => format!("in {days}d {}h", hours % 24),
    }
}

/// The usage credits' line.
fn credits_line(drawn: &mut Drawn, credits: &Credits) {
    let used = credits.used.map_or_else(|| "\u{2014}".to_owned(), amount);
    drawn.push(
        &format!(
            "{}{used} / {}",
            titled("Usage credits"),
            amount(credits.limit)
        ),
        None,
    );
    if !credits.enabled {
        match &credits.reason {
            Some(reason) => drawn.quiet(&format!("  (off: {reason})")),
            None => drawn.quiet("  (off)"),
        }
    }
    drawn.text.push('\n');
}

/// `money` as an amount: `$12.50`.
pub fn amount(money: Money) -> String {
    let scale = 10_u64.pow(u32::from(money.exponent));
    let sign = if money.dollars { "$" } else { "" };
    let (whole, part) = (money.minor / scale, money.minor % scale);
    match money.exponent {
        0 => format!("{sign}{whole}"),
        places => format!(
            "{sign}{whole}.{part:0places$}",
            places = usize::from(places)
        ),
    }
}

/// The session asked, named `name`.
fn session_use(drawn: &mut Drawn, name: &str, session: &SessionUse) {
    drawn.heading(&format!("Session {name}"));
    drawn.push(
        &format!(
            "  ${:.4} \u{b7} api {} \u{b7} wall {} \u{b7} +{} \u{2212}{} lines\n",
            session.cost_usd,
            duration(session.api_ms),
            duration(session.wall_ms),
            session.lines_added,
            session.lines_removed,
        ),
        None,
    );
    for model in &session.models {
        drawn.push(
            &format!(
                "{}in {} \u{b7} out {} \u{b7} cache {} r / {} w\n",
                titled(&model.model),
                count(model.input),
                count(model.output),
                count(model.cache_read),
                count(model.cache_write),
            ),
            None,
        );
    }
    drawn.text.push('\n');
}

/// `ms` milliseconds, short: `4.0s`, `2m14s`, `1h05m`.
fn duration(ms: Option<u64>) -> String {
    let Some(ms) = ms else {
        return "\u{2014}".to_owned();
    };
    let seconds = ms / 1000;
    match seconds {
        0..60 => format!("{}.{}s", seconds, ms % 1000 / 100),
        60..3600 => format!("{}m{:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h{:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// `n` with its thousands apart: `12,515`.
pub fn count(n: Option<u64>) -> String {
    let Some(n) = n else {
        return "\u{2014}".to_owned();
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What has been spending the limits, over the last day and week.
fn spending(drawn: &mut Drawn, day: Option<&Spending>, week: Option<&Spending>) {
    drawn.heading("What spends the limits");
    drawn.quiet(
        "  Approximate: the sessions on this machine only, not other devices or claude.ai.\n",
    );
    for (title, span) in [("Last 24 hours", day), ("Last 7 days", week)] {
        let Some(span) = span else { continue };
        drawn.push("  ", None);
        drawn.heading(title);
        drawn.push(
            &format!(
                "    {} requests \u{b7} {} sessions\n",
                count(span.requests),
                count(span.sessions)
            ),
            None,
        );
        let behaviors: Vec<_> = (span.behaviors.iter())
            .map(|share| format!("{} {:.0}%", behavior(&share.name), share.percent))
            .collect();
        drawn.push(&joined("    ", &behaviors), None);
        for (label, shares) in [
            ("agents", &span.agents),
            ("skills", &span.skills),
            ("plugins", &span.plugins),
            ("MCP servers", &span.mcp_servers),
        ] {
            shares_line(drawn, label, shares);
        }
    }
    drawn.text.push('\n');
}

/// What the CLI's behaviour `key` is called.
fn behavior(key: &str) -> String {
    match key {
        "long_context" => "long context".to_owned(),
        "subagent_heavy" => "subagent heavy".to_owned(),
        "high_parallel" => "many at once".to_owned(),
        "cron" => "active for hours".to_owned(),
        "cache_miss" => "cache misses".to_owned(),
        "always_on_context" => "always-on context".to_owned(),
        key => key.replace('_', " "),
    }
}

/// A line of `shares` under `label`, if there are any.
fn shares_line(drawn: &mut Drawn, label: &str, shares: &[Share]) {
    let items: Vec<_> = (shares.iter())
        .map(|share| format!("{} {:.0}%", share.name, share.percent))
        .collect();
    drawn.push(&joined(&format!("    {label:<14}"), &items), None);
}

/// `items` after `first`, joined by a dot and broken before [`WIDTH`] columns, each line after
/// the first indented as far as `first` is wide; nothing for no item.
fn joined(first: &str, items: &[String]) -> String {
    let indent = first.chars().count();
    let (mut out, mut column) = (first.to_owned(), indent);
    for (at, item) in items.iter().enumerate() {
        let wide = item.chars().count();
        if at > 0 && column + 3 + wide > WIDTH {
            let _ = write!(out, "\n{:indent$}", "");
            column = indent;
        } else if at > 0 {
            out.push_str(" \u{b7} ");
            column += 3;
        }
        out.push_str(item);
        column += wide;
    }
    if items.is_empty() {
        return String::new();
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests;
