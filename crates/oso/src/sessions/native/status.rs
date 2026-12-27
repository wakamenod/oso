//! A native session's status line (ADR 0165, part 3a): the model, its effort once noted, the
//! permission mode, how much of the context is used, what the session cost, how much of the
//! rate limit's window is used and when it resets, from what the stream and the control layer
//! say. The modeline's note shows its parts after the run's state, `Haiku 5.5 · default · ctx 3%
//! · $0.82 · 7d 28% · resets Fri 14:00`, each once known; beside the session's footer, without
//! the model and the mode, which that says.
//!
//! Must not depend on: threads, the stream or the UI; plain values over the events a caller
//! gives.
//!
//! - The model is the one that answered last, on the main thread, as plan mode answers with
//!   another (measured: Sonnet under `--model haiku`); until one answered, `system/init`'s. It
//!   is shown by the name `initialize` lists for its id, else as its id less `claude-`.
//! - The context used is the last main-thread answer's input, cache creation and cache read
//!   tokens, as `/context` counts them (measured), over that model's context window, which a
//!   turn's `result` gives; when the `result`s named one model only, its window, whatever the
//!   model's id. A synthetic answer, such as a local command's, says neither.
//! - The cost is the last `result`'s, which counts the session's earlier processes too
//!   (measured); before one, `get_usage`'s, if it is more than nothing.
//! - The window is the last `rate_limit_event`'s, as it names the window that binds; before one,
//!   the more used of `get_usage`'s two. Only `five_hour` and `seven_day` are known. Its share
//!   is in `*usage*`'s looks, a warning's from [`WARN_AT`] and critical from [`CRITICAL_AT`]
//!   (part 3a, amended), which the caller has the modeline draw ([`Tone`]).
//! - Its reset is a time of the local clock, `resets 16:30` today, `resets Fri 14:00` within the
//!   week, as the note is written again only when the stream says something, and a time left
//!   would be stale by then. A reset gone by, or more than a week away, is not said.
//! - The permission mode is `mode`'s (part 3b), which the caller gives the line to write.
//! - What the stream gives is held to what reads as itself (`wire::status_line::readable`): a
//!   model or mode that could not, or that the stream gave longer than 256 bytes, is not
//!   shown, and a number out of reason is none.
//! - The parts are joined by [`SEPARATOR`], which oso-core's modeline drops them by, from the
//!   right, in a narrow window: the two must agree, and no part may hold a dot like it.

use std::fmt::Write;
use std::ops::Range;

use oso_core::diagnostic::Severity;

use crate::sessions::driver::claude::wire::Own;
use crate::sessions::driver::claude::wire::status_line::{Kind, Model, Usage, readable};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::MAX_WINDOWS;
use crate::sessions::usage_view::{CRITICAL_AT, WARN_AT};

/// What the parts are joined with, as oso-core's modeline drops them by (part 3a).
pub const SEPARATOR: &str = " · ";
/// The most a cost may be and be shown, in US dollars.
const MAX_COST: f64 = 1e6;
/// The most a percentage may be and be shown.
const MAX_PERCENT: f64 = 999.0;
/// The furthest a reset may be and be said, in seconds: a week, the longest window, so that a
/// weekday names the coming one.
const MAX_RESET: i64 = 7 * 86_400;
/// The days of the week, from 1970-01-01's, a Thursday.
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// The part of a note in a severity's face, counted back from the note's end, as
/// `Editor::set_mode_note_tone` takes it: the window's share, from 70% (part 3a, amended).
pub type Tone = (Range<usize>, Severity);

/// The instant a note is written at, and the local time zone's offset, for when a window resets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Clock {
    /// Seconds since the epoch.
    pub now: i64,
    /// The local time zone's, from UTC, in seconds.
    pub offset: i32,
}

impl Clock {
    /// When `at`, seconds since the epoch, is, by the local clock: `16:30` today, `Fri 14:00`
    /// later; `None` once it is gone by, or more than [`MAX_RESET`] away.
    fn said(self, at: i64) -> Option<String> {
        let ahead = at.checked_sub(self.now)?;
        if ahead <= 0 || ahead > MAX_RESET {
            return None;
        }
        let local = |seconds: i64| seconds.saturating_add(i64::from(self.offset));
        let (day, in_day) = (local(at).div_euclid(86_400), local(at).rem_euclid(86_400));
        let time = format!("{:02}:{:02}", in_day / 3600, in_day % 3600 / 60);
        if day == local(self.now).div_euclid(86_400) {
            return Some(time);
        }
        let weekday = usize::try_from(day.rem_euclid(7)).unwrap_or(0);
        Some(format!("{} {time}", WEEKDAYS[weekday]))
    }
}

/// What a native session's status line knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusLine {
    /// The models `initialize` listed, the last process's that listed any, and how many times
    /// a list came, so that completion over them (part 3c) is made again only then.
    models: Vec<Model>,
    listed: u64,
    /// The model `system/init` named last, and the one that answered last.
    init_model: Option<String>,
    answered: Option<String>,
    /// The model in force, where the backend says each change of it.
    set: Option<String>,
    /// The tokens the last main-thread answer read.
    context: Option<u64>,
    /// Each model's context window, as the last `result`s gave them.
    windows: Vec<(String, u64)>,
    /// The cost a `result` gave, and `get_usage`'s.
    cost: Option<f64>,
    asked_cost: Option<f64>,
    /// The last `rate_limit_event`'s window, its use, in percent, and when it resets.
    limit: Option<Shared>,
    /// `get_usage`'s windows, in percent, and when each resets.
    usage: [Option<(f64, Option<i64>)>; 2],
}

/// A window, how much of it is used, in percent, and when it resets, in seconds since the epoch.
type Shared = (Window, f64, Option<i64>);

/// A rate limit's window that the line knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    FiveHour,
    SevenDay,
}

impl Window {
    fn of(kind: &str) -> Option<Self> {
        match kind {
            "five_hour" => Some(Self::FiveHour),
            "seven_day" => Some(Self::SevenDay),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::FiveHour => "5h",
            Self::SevenDay => "7d",
        }
    }
}

impl StatusLine {
    /// Notes what `event` says. Returns whether the line may read differently.
    pub fn event(&mut self, event: &Event) -> bool {
        match event {
            Event::Ready { ready, .. } => noted(&mut self.init_model, &ready.model, Kind::Id),
            Event::Options(options) => {
                let now = options
                    .model
                    .as_ref()
                    .and_then(|model| model.now.as_deref());
                // The effort beside it, or the agent, may have changed alone.
                noted(&mut self.set, now.unwrap_or_default(), Kind::Id)
                    || now.is_some()
                    || options.agent.is_some()
            }
            Event::Message(answer) if answer.parent.is_none() => {
                let Some(usage) = &answer.usage else {
                    return false;
                };
                let model = noted(&mut self.answered, &usage.model, Kind::Id);
                let context = usage.context_tokens.is_some_and(|tokens| {
                    let changed = self.context != Some(tokens);
                    self.context = Some(tokens);
                    changed
                });
                model || context
            }
            Event::TurnEnded { turn: result, .. } => {
                for (model, window) in &result.windows {
                    self.window_of(model, *window);
                }
                if let Some(cost) = result.cost_usd.filter(|cost| reasonable(*cost, MAX_COST)) {
                    self.cost = Some(cost);
                }
                true
            }
            Event::Claude(Own::RateLimit(limit)) => {
                let Some(window) = Window::of(&limit.kind) else {
                    return false;
                };
                let used = limit.utilization.map(|used| used * 100.0);
                let Some(used) = used.filter(|used| reasonable(*used, MAX_PERCENT)) else {
                    return false;
                };
                let resets = limit.resets_at.and_then(|at| i64::try_from(at).ok());
                let changed = self.limit != Some((window, used, resets));
                self.limit = Some((window, used, resets));
                changed
            }
            _ => false,
        }
    }

    /// `initialize` listed `models`.
    pub fn initialized(&mut self, models: Vec<Model>) {
        self.models = models;
        self.listed += 1;
    }

    /// The models `initialize` listed, and how many times a list came (part 3c).
    pub fn models(&self) -> (&[Model], u64) {
        (&self.models, self.listed)
    }

    /// `get_usage` answered `usage`.
    pub fn usage_answered(&mut self, usage: Usage) {
        let percent = |used: Option<f64>, resets| {
            used.filter(|used| reasonable(*used, MAX_PERCENT))
                .map(|used| (used, resets))
        };
        let [five, seven] = usage.resets_at;
        self.usage = [
            percent(usage.five_hour, five),
            percent(usage.seven_day, seven),
        ];
        self.asked_cost = usage
            .cost_usd
            .filter(|cost| *cost > 0.0 && reasonable(*cost, MAX_COST));
    }

    /// Notes `model`'s context window, replacing what an earlier `result` gave.
    fn window_of(&mut self, model: &str, window: u64) {
        if let Some(known) = self.windows.iter_mut().find(|(known, _)| known == model) {
            known.1 = window;
        } else if self.windows.len() < MAX_WINDOWS {
            self.windows.push((model.to_owned(), window));
        }
    }

    /// The model shown: the one in force where the backend says it, the one that answered last, else
    /// `system/init`'s.
    pub fn model(&self) -> Option<&str> {
        let set = self.set.as_deref().or(self.answered.as_deref());
        set.or(self.init_model.as_deref())
    }

    /// The whole note and the one beside the footer, which says the model and the mode itself, after
    /// `front`, the parts before the line's, written at `clock`; with `mode` and `effort` as
    /// [`Self::write`] has them. With them, the part of both in a severity's face: both end alike.
    pub fn notes(
        &self,
        front: &str,
        (mode, effort): (Option<&str>, Option<&str>),
        clock: Clock,
    ) -> ([String; 2], Option<Tone>) {
        let (mut whole, mut beside) = (front.to_owned(), front.to_owned());
        let tone = self.write(mode, effort, clock, &mut whole);
        self.write_rest(clock, &mut beside);
        ([whole, beside], tone)
    }

    /// The line's parts, joined by [`SEPARATOR`], into `out`, after what it holds, with `mode`
    /// as the permission mode, which `mode::ModeState` holds (part 3b), and `effort` as the
    /// effort level, which no stream field gives and `choice::Choice` notes (part 3c, the
    /// author's Q-C1), shown after the model: nothing for a part not known. Returns the part
    /// in a severity's face, as [`Self::write_rest`] does.
    fn write(
        &self,
        mode: Option<&str>,
        effort: Option<&str>,
        clock: Clock,
        out: &mut String,
    ) -> Option<Tone> {
        if self.model().is_some() {
            part(out);
            self.write_model(effort, out);
        }
        if let Some(mode) = mode {
            part(out);
            out.push_str(mode);
        }
        self.write_rest(clock, out)
    }

    /// The model, and `effort` after it, at the end of `out`: nothing while no model is known.
    pub fn write_model(&self, effort: Option<&str>, out: &mut String) {
        let Some(model) = self.model() else {
            return;
        };
        out.push_str(&display_name(&self.models, model));
        if let Some(effort) = effort.filter(|e| readable(e, Kind::Word)) {
            out.push(' ');
            out.push_str(effort);
        }
    }

    /// The line's parts after the model and the mode, as [`Self::write`] does, with when the
    /// window resets, as of `clock`. Returns the window's share, counted back from the end, with
    /// the severity whose face draws it, from [`WARN_AT`].
    fn write_rest(&self, clock: Clock, out: &mut String) -> Option<Tone> {
        if let Some(used) = self.context_used() {
            part(out);
            let _ = write!(out, "ctx {used:.0}%");
        }
        if let Some(cost) = self.cost.or(self.asked_cost) {
            part(out);
            out.push_str(&dollars(cost));
        }
        let (window, used, resets) = self.window()?;
        part(out);
        let start = out.len();
        let _ = write!(out, "{} {used:.0}%", window.label());
        let end = out.len();
        if let Some(at) = resets.and_then(|at| clock.said(at)) {
            part(out);
            out.push_str("resets ");
            out.push_str(&at);
        }
        let severity = match used {
            used if used >= CRITICAL_AT => Severity::Error,
            used if used >= WARN_AT => Severity::Warning,
            _ => return None,
        };
        Some((out.len() - end..out.len() - start, severity))
    }

    /// How much of the shown model's context window is used, in percent, once both are known.
    fn context_used(&self) -> Option<f64> {
        let used = self.context?;
        let model = self.model()?;
        let window = match self.windows.as_slice() {
            [(_, only)] => Some(*only),
            windows => (windows.iter())
                .find(|(known, _)| known == model)
                .map(|(_, window)| *window),
        };
        let window = window.filter(|window| *window > 0)?;
        #[expect(clippy::cast_precision_loss, reason = "a percentage's precision")]
        let percent = used as f64 * 100.0 / window as f64;
        Some(percent.min(MAX_PERCENT))
    }

    /// The window shown, its use and its reset: the last event's, else the more used of
    /// `get_usage`'s.
    fn window(&self) -> Option<Shared> {
        if self.limit.is_some() {
            return self.limit;
        }
        let five = |(used, resets)| (Window::FiveHour, used, resets);
        let seven = |(used, resets)| (Window::SevenDay, used, resets);
        match self.usage {
            [Some(f), Some(s)] if f.0 > s.0 => Some(five(f)),
            [_, Some(s)] => Some(seven(s)),
            [Some(f), None] => Some(five(f)),
            [None, None] => None,
        }
    }
}

/// Starts a part in `out`, after the ones it holds.
fn part(out: &mut String) {
    if !out.is_empty() {
        out.push_str(SEPARATOR);
    }
}

/// Notes `text` in `held`, a part of kind `kind`; returns whether that changed it. Empty, it
/// says nothing; given but not readable as itself, the part is no more shown, rather than
/// left saying what the CLI no more says.
fn noted(held: &mut Option<String>, text: &str, kind: Kind) -> bool {
    if text.is_empty() {
        return false;
    }
    let text = Some(text).filter(|text| readable(text, kind));
    if held.as_deref() == text {
        return false;
    }
    *held = text.map(str::to_owned);
    true
}

/// Whether `value` is a number from 0 to `max`, and not -0, which would show as `-0`.
fn reasonable(value: f64, max: f64) -> bool {
    value.is_finite() && value.is_sign_positive() && value <= max
}

/// The name model `id` is shown by: the name `models` lists for it, an alias's rather than
/// `default`'s, which names no model; else the id less `claude-`.
fn display_name(models: &[Model], id: &str) -> String {
    let named = |model: &&Model| model.value == id || model.resolved == id;
    let listed = (models.iter().filter(named))
        .min_by_key(|model| (model.value == "default", model.value != id));
    match listed {
        Some(model) => model.display.clone(),
        None => id.strip_prefix("claude-").unwrap_or(id).to_owned(),
    }
}

/// `cost` in US dollars: `$0.82`, and whole from $10, `$12`. A turn's row says its cost to the
/// hundredth of a cent (`render`); the line says it short, as a modeline's part.
fn dollars(cost: f64) -> String {
    if cost >= 9.995 {
        format!("${cost:.0}")
    } else {
        format!("${cost:.2}")
    }
}

#[cfg(test)]
mod tests;
