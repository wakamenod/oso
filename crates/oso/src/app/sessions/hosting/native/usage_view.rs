//! `*usage*` in the app (ADR 0208): `claude-usage` shows Claude Code's plan usage in a buffer
//! float, asked of a running native session's CLI with `get_usage`, else of a `claude` started
//! for the question alone. The text is `sessions::usage_view`'s, the probe
//! `sessions::usage_probe`'s.
//!
//! Must not depend on: key presses or how a frame is drawn; the probe runs on a thread of its
//! own.
//!
//! - Who is asked: the native session of the window the float came from, its transcript or
//!   composer, else the one with the lowest key among those that run on tier 2, else a probe.
//! - One question at a time: another while one waits says so, but `b`'s is asked once the
//!   answer waited for comes. A session's waits
//!   [`ANSWER_WAIT`]; a probe is killed past its own limit, and stopped at an exit or a
//!   restart.
//! - An answer is drawn when it comes, open or not; with none, the float says why while it
//!   showed no answer yet, else the echo area does and the last answer stays.
//! - The session's answer is the status line's too: its windows and cost are noted there.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oso_core::buffer::{BufferId, Mode};
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::syntax::Highlights;

use super::Native;
use crate::app::{App, UserEvent};
use crate::sessions::driver::claude::wire::control::Answer;
use crate::sessions::driver::claude::wire::usage_report::Report;
use crate::sessions::driver::features::Feature;
use crate::sessions::driver::request::Request;
use crate::sessions::oneshot::{self, Running};
use crate::sessions::usage_probe;
use crate::sessions::usage_view::{Asked, Drawn, draw, note};
use crate::sessions::worker::SessionKey;

/// `*usage*`'s name.
const NAME: &str = "*usage*";
/// How long a session has to answer.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(15);
/// Where the float goes: centred, as jejeje's, at most 100 columns and 75%, 30 rows and 60%.
pub(super) const PLACE: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};
/// What the float says while it waits.
const ASKING: &str = "Asking the CLI\u{2026}";

/// What `*usage*` keeps.
#[derive(Debug, Default)]
pub(in crate::app) struct UsageView {
    buffer: Option<BufferId>,
    /// The breakdown of what spends the limits is not asked for (`b`).
    no_breakdown: bool,
    /// An answer is drawn: a failed question then leaves it.
    drawn: bool,
    asking: Option<Asking>,
    /// `b` came while a question waited: ask again once it is answered.
    again: bool,
    /// How many probes were started, which tells the answer of the last one.
    probes: u64,
    /// The probe that runs, for an exit to stop it.
    probe: Option<Running>,
}

/// The question that waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    /// Request `id` of session `key`, to be answered by `by`.
    Session {
        key: SessionKey,
        id: u64,
        by: Instant,
    },
    /// The probe of this number.
    Probe(u64),
}

/// What a probe answered, by its number.
#[derive(Debug)]
pub(crate) struct Probed(u64, Result<Box<Report>, String>);

/// Notes what `answer`, to `*usage*`'s request `id`, refused with `error` if `Some`, says, in
/// `native`: kept for [`App::usage_answered`], and noted on the status line.
pub(super) fn report_answered(
    native: &mut Native,
    id: u64,
    error: Option<String>,
    answer: &mut Answer,
) {
    if let Some(usage) = answer.usage.take() {
        super::status::usage_noted(native, usage);
    }
    let report = match error {
        Some(why) => Err(format!("the CLI refused: {why}")),
        None => (answer.report.take()).ok_or_else(|| "its answer held no usage".to_owned()),
    };
    native.status.report = Some((id, report));
}

impl App {
    /// `claude-usage`: shows `*usage*` in its float, and asks.
    pub(in crate::app) fn usage_show(&mut self) {
        let id = match self.hosting.natives.usage.buffer {
            Some(id) if self.editor.buffer(id).is_some() => id,
            _ => {
                let id = self.editor.add_internal_buffer(NAME, Mode::Usage);
                // Its long lines wrap at the float's width, not past its edge (ADR 0193).
                self.editor.set_wraps(id, true);
                self.hosting.natives.usage.buffer = Some(id);
                self.hosting.natives.usage.drawn = false;
                self.write_usage(&note(ASKING));
                id
            }
        };
        if let Err(why) = self.editor.open_buffer_float(id, PLACE) {
            return self.editor.error(format!("Cannot show {NAME}: {why}"));
        }
        self.ask_usage_report();
    }

    /// `usage-refresh`: asks again.
    pub(in crate::app) fn usage_refresh(&mut self) {
        if self.ask_usage_report() {
            self.editor.message(ASKING);
        }
    }

    /// `usage-toggle-breakdown`: turns the breakdown on or off, and asks again.
    pub(in crate::app) fn usage_toggle_breakdown(&mut self) {
        let usage = &mut self.hosting.natives.usage;
        usage.no_breakdown = !usage.no_breakdown;
        let said = if usage.no_breakdown {
            "What spends the limits: not asked for"
        } else {
            "What spends the limits: asked for"
        };
        if usage.asking.is_some() {
            usage.again = true;
            return self
                .editor
                .message(format!("{said}, once the CLI has answered"));
        }
        self.ask_usage_report();
        self.editor.message(said);
    }

    /// The question waited for is settled: `b`'s, if one came meanwhile, is asked now.
    fn usage_settled(&mut self) {
        if std::mem::take(&mut self.hosting.natives.usage.again) {
            self.ask_usage_report();
        }
    }

    /// Asks for the usage: a session that runs, else a probe. Whether it asked.
    fn ask_usage_report(&mut self) -> bool {
        if self.hosting.natives.usage.asking.is_some() {
            self.editor.message("The CLI is being asked already");
            return false;
        }
        let breakdown = !self.hosting.natives.usage.no_breakdown;
        let request = Request::UsageReport { breakdown };
        for key in self.usage_candidates() {
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                continue;
            };
            let (Some(stream), Some(control)) = (native.stream.as_ref(), native.control.as_mut())
            else {
                continue;
            };
            let id = control.ask(request);
            if stream.request(id, request).is_ok() {
                let by = Instant::now() + ANSWER_WAIT;
                self.hosting.natives.usage.asking = Some(Asking::Session { key, id, by });
                return true;
            }
            control.forget(id);
        }
        self.start_usage_probe(breakdown)
    }

    /// The native sessions to ask, in turn: the one of the window beneath the float, then the
    /// others by key; each that runs on tier 2, its stream there to write to.
    fn usage_candidates(&self) -> Vec<SessionKey> {
        let beneath = self.editor.tiled().0.buffer();
        let natives = &self.hosting.natives.map;
        let mut keys: Vec<SessionKey> = (natives.iter())
            .filter(|(_, native)| {
                native.stream.is_some()
                    && native.has(Feature::UsageLimits)
                    && (native.control.as_ref())
                        .is_some_and(|c| c.has(Request::UsageReport { breakdown: true }))
            })
            .map(|(key, _)| *key)
            .collect();
        keys.sort_unstable();
        let of_beneath = |key: &SessionKey| {
            let native = &natives[key];
            native.buffer == beneath || native.composing.buffer == Some(beneath)
        };
        if let Some(at) = keys.iter().position(of_beneath) {
            let key = keys.remove(at);
            keys.insert(0, key);
        }
        keys
    }

    /// Starts a probe on a thread of its own. Whether it started.
    fn start_usage_probe(&mut self, breakdown: bool) -> bool {
        let Some(state) = self.hosting.state_directory() else {
            self.usage_failed("no CLI could be asked: oso has no state directory");
            return false;
        };
        let usage = &mut self.hosting.natives.usage;
        usage.probes += 1;
        let number = usage.probes;
        let running = Running::default();
        let ask = usage_probe::Ask {
            breakdown,
            terminal: self.terminal_settings(),
            claude: self.configuration.session_claude().map(Into::into),
            session_env: self.configuration.session_env().to_vec(),
            state,
            name: format!("{}-{number}", std::process::id()),
            running: Arc::clone(&running),
        };
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-usage-probe".into())
            .spawn(move || {
                // Every probe answers, so that none is left waited for.
                let answer = std::panic::catch_unwind(|| usage_probe::run(&ask))
                    .unwrap_or_else(|_| Err("it stopped short".to_owned()));
                waker.send(UserEvent::UsageProbed(Probed(number, answer.map(Box::new))));
            });
        if let Err(e) = started {
            log::error!("cannot start the usage probe's thread: {e}");
            self.usage_failed("its thread did not start");
            return false;
        }
        let usage = &mut self.hosting.natives.usage;
        usage.asking = Some(Asking::Probe(number));
        usage.probe = Some(running);
        true
    }

    /// The probe `probed` answered.
    pub(in crate::app) fn usage_probed(&mut self, Probed(number, answer): Probed) {
        let usage = &mut self.hosting.natives.usage;
        if usage.asking != Some(Asking::Probe(number)) {
            return;
        }
        usage.asking = None;
        usage.probe = None;
        match answer {
            Ok(report) => self.draw_usage(&report, Asked::Probe),
            Err(why) => self.usage_failed(&why),
        }
        self.usage_settled();
    }

    /// Native session `key`'s answer, kept by [`report_answered`], if it is `*usage*`'s.
    pub(super) fn usage_answered(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some((id, report)) = native.status.report.take() else {
            return;
        };
        let asked = self.hosting.natives.usage.asking;
        if !matches!(asked, Some(Asking::Session { key: k, id: i, .. }) if k == key && i == id) {
            return;
        }
        self.hosting.natives.usage.asking = None;
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        match report {
            Ok(report) => self.draw_usage(&report, Asked::Session(&name)),
            Err(why) => self.usage_failed(&why),
        }
        self.usage_settled();
    }

    /// When a session's answer stops being waited for, if one is.
    pub(super) fn usage_view_deadline(&self) -> Option<Instant> {
        match self.hosting.natives.usage.asking {
            Some(Asking::Session { by, .. }) => Some(by),
            Some(Asking::Probe(_)) | None => None,
        }
    }

    /// Gives up a session's answer not come by `now`.
    pub(super) fn usage_view_due(&mut self, now: Instant) {
        let Some(Asking::Session { key, id, by }) = self.hosting.natives.usage.asking else {
            return;
        };
        if now < by {
            return;
        }
        self.hosting.natives.usage.asking = None;
        if let Some(control) =
            (self.hosting.natives.map.get_mut(&key)).and_then(|native| native.control.as_mut())
        {
            control.forget(id);
        }
        self.usage_failed("the session did not answer");
        self.usage_settled();
    }

    /// Stops the probe that runs, at an exit or a restart: nothing of it outlives oso.
    pub(in crate::app) fn leave_usage_probe(&mut self) {
        let usage = &mut self.hosting.natives.usage;
        if let Some(running) = usage.probe.take() {
            oneshot::stop(&running);
        }
        usage.asking = None;
        usage.again = false;
    }

    /// Draws `report`, as `asked` answered it.
    fn draw_usage(&mut self, report: &Report, asked: Asked<'_>) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        let breakdown = !self.hosting.natives.usage.no_breakdown;
        self.write_usage(&draw(report, now, asked, breakdown));
        self.hosting.natives.usage.drawn = true;
        self.request_redraw();
    }

    /// No answer came, as `why` says: in the float while it showed none yet, else in the echo
    /// area, the last answer staying.
    fn usage_failed(&mut self, why: &str) {
        let said = format!("No usage: {why}");
        if self.hosting.natives.usage.drawn {
            return self.editor.message(said);
        }
        self.write_usage(&note(&said));
        self.request_redraw();
    }

    /// Writes `drawn` into `*usage*`, if it is there.
    fn write_usage(&mut self, drawn: &Drawn) {
        let Some(id) = self.hosting.natives.usage.buffer else {
            return;
        };
        let mut highlights = Highlights::new(drawn.text.len());
        for (range, look) in &drawn.looks {
            highlights.replace(range.clone(), [(range.len(), Some(*look))]);
        }
        // Only what changed, so that the float's cursor and region stay where they are.
        self.editor
            .rewrite_internal_text(id, &drawn.text, highlights);
    }
}
