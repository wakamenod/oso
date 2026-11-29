//! Whether a native session's call takes an answer now from its line, or a question from its answer
//! input (ADR 0182, "Point" 5, "Questions"): the one check of their keys, of what the line and the
//! choices show of them and of the dev state, so that a key does what they say and end-to-end flows
//! wait for what the keys check.
//!
//! Must not depend on: how a frame is drawn; the line's keys ask, and this answers. What was read is
//! asked apart.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::window::DockSlot;

use super::super::card::Current;
use crate::app::App;
use crate::app::agent::{QUIET, Typed};
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::native::request::line::{NARROWEST, Says};
use crate::sessions::worker::SessionKey;

/// Why a line takes no answer now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    /// A macro replays.
    Macro,
    /// The line is not the selected buffer point came to, or oso's window is not in front.
    NotCurrent,
    /// Its quiet moment has not passed since point came to it, since its call came, or since the
    /// key before.
    Wait,
    /// Its window shows less than all of it, or is too narrow.
    Cut,
    /// A dictation, or its fix, is under way, or its text settled too lately: a dictated text never
    /// answers.
    Dictation,
}

impl Refusal {
    /// What the echo area says of it.
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Macro => "A macro does not answer a request",
            Self::NotCurrent | Self::Wait => "Wait a moment, then answer the request",
            Self::Cut => "The window is too small to answer the request in",
            Self::Dictation => "Wait until the dictation's text settled, then answer",
        }
    }
}

/// When a key is pressed, for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) struct Pressed {
    /// The key, or the first of its sequence.
    pub(in crate::app::sessions::hosting::native) at: Instant,
    /// The one before that.
    pub(in crate::app::sessions::hosting::native) before: Option<Instant>,
}

impl Pressed {
    /// The key the person typed last, as `typed` says.
    pub(in crate::app::sessions::hosting::native) fn last(typed: Typed, now: Instant) -> Self {
        Self {
            at: typed.first.unwrap_or(now).min(now),
            before: typed.before_first,
        }
    }

    /// The next key, at `now`, after what `typed` says.
    pub(in crate::app::sessions::hosting::native) fn next(typed: Typed, now: Instant) -> Self {
        Self {
            at: now,
            before: typed.last,
        }
    }
}

/// Whether the quiet wait passed at `pressed` of what came in front at `since`: [`QUIET`] since then
/// and since the key before.
pub(in crate::app::sessions::hosting::native) fn waited(since: Instant, pressed: Pressed) -> bool {
    let quiet = |from: Instant| pressed.at >= from + QUIET;
    quiet(since) && pressed.before.is_none_or(quiet)
}

/// Since when a call may be answered: the latest of point coming to its line, of the call being shown,
/// and of oso's window coming in front. A question's, of point coming to its answer input, of its
/// block being shown, and of oso's window coming in front.
fn since(point: Instant, shown: Instant, front: Instant) -> Instant {
    point.max(shown).max(front)
}

/// What a key of a question's answer input gives (ADR 0182, "Questions", "The gate").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) enum Gives {
    /// An option taken or marked, those marked given, or the questions declined: under the whole
    /// quiet wait.
    Take,
    /// The input's text, the person's own words: not since the key before, as the person writes the
    /// answer and then gives it, but since a composition was committed and a dictated text settled.
    Own,
}

/// Since when an own answer may be given, of one that may be from `since`: the latest of that, of a
/// composition being `committed` and of a dictated text settling; none while a dictation or its fix
/// is under way, `dictated` being `Err` then.
fn own_since(
    since: Instant,
    committed: Option<Instant>,
    dictated: Result<Option<Instant>, ()>,
) -> Result<Instant, Refusal> {
    let dictated = dictated.map_err(|()| Refusal::Dictation)?;
    Ok([committed, dictated]
        .into_iter()
        .flatten()
        .fold(since, Instant::max))
}

/// Whether a key `pressed` gives what `gives` says, the quiet wait being from `since`.
fn gives_in_time(gives: Gives, since: Instant, pressed: Pressed) -> bool {
    match gives {
        Gives::Take => waited(since, pressed),
        // The key before is the person writing.
        Gives::Own => waited(
            since,
            Pressed {
                before: None,
                ..pressed
            },
        ),
    }
}

/// When a line dim now for the quiet wait alone is lit: [`QUIET`] after what came in front at
/// `since`, and after the last key.
fn lit_at(since: Instant, last: Option<Instant>) -> Instant {
    last.map_or(since, |last| last.max(since)) + QUIET
}

impl App {
    /// Why session `key`'s line, `line`, takes no answer from a key `pressed` so, if it takes none.
    pub(super) fn request_refusal(
        &self,
        key: SessionKey,
        line: BufferId,
        pressed: Pressed,
    ) -> Option<Refusal> {
        if self.editor.macro_replaying() {
            return Some(Refusal::Macro);
        }
        let permissions = &self.hosting.natives.permissions;
        let current = (permissions.current).filter(|now| now.key == key && now.place == line);
        let Some(current) = current else {
            return Some(Refusal::NotCurrent);
        };
        let Some(since) = self.line_since(key) else {
            return Some(Refusal::NotCurrent);
        };
        if !waited(since, pressed) {
            return Some(Refusal::Wait);
        }
        // Whole only since it was last looked at: the person has not seen it.
        (!current.whole || !self.line_shows_all(key)).then_some(Refusal::Cut)
    }

    /// Since when session `key`'s line, with point on it, waits to take a key: what its keys, text typed
    /// as point came and a press of the mouse are judged by. None while it takes none whatever the time:
    /// no frame showed point that went there by itself, or oso's window is not in front.
    pub(super) fn line_since(&self, key: SessionKey) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let current = (permissions.current).filter(|now| now.key == key)?;
        let seen = !permissions.requests.point.unseen(key);
        self.request_since(key, current).filter(|_| seen)
    }

    /// Since when the call session `key` shows could be answered where point is, `current`: the latest
    /// of point coming there, of the call being shown, of oso's window coming in front, and, longer, of
    /// a prompt an agent opened closing. Worked out here, whatever was noted when. None with no call,
    /// or with oso's window not in front.
    fn request_since(&self, key: SessionKey, current: Current) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let ask = permissions.asks.shown(key)?;
        let shown = ask.shown.filter(|_| ask.request().is_some())?;
        // A question's block came as it was put in, which the one before it answered did not.
        let came = (permissions.requests.drawn.iter())
            .find(|drawn| drawn.key == key)
            .map_or(shown, |drawn| drawn.came.max(shown));
        let since = since(current.since, came, self.window_seen_since()?);
        Some(self.waits_after_agents(since))
    }

    /// Why session `key`'s answer input, `answer`, gives nothing from a key `pressed` so of what
    /// `gives` says, if it gives nothing: as a line's keys, and an own answer not since the key
    /// before, but since a composition was committed and a dictation's text settled, and never while
    /// one is under way. What was read is asked apart.
    pub(super) fn question_refusal(
        &self,
        key: SessionKey,
        answer: BufferId,
        pressed: Pressed,
        gives: Gives,
    ) -> Option<Refusal> {
        if self.editor.macro_replaying() {
            return Some(Refusal::Macro);
        }
        let permissions = &self.hosting.natives.permissions;
        let current = (permissions.current).filter(|now| now.key == key && now.place == answer);
        let Some(current) = current else {
            return Some(Refusal::NotCurrent);
        };
        let Some(since) = self.line_since(key) else {
            return Some(Refusal::NotCurrent);
        };
        let since = match gives {
            Gives::Take => since,
            Gives::Own => {
                let committed = self.composition_committed();
                match own_since(since, committed, self.dictation_quiet_since()) {
                    Ok(since) => since,
                    Err(refusal) => return Some(refusal),
                }
            }
        };
        if !gives_in_time(gives, since, pressed) {
            return Some(Refusal::Wait);
        }
        (!current.whole || !self.line_shows_all(key)).then_some(Refusal::Cut)
    }

    /// The key pressed last, if session `key`'s answer input gives what `gives` says of it; else the
    /// echo area says why.
    pub(super) fn question_admits(
        &mut self,
        key: SessionKey,
        answer: BufferId,
        gives: Gives,
    ) -> Option<Pressed> {
        let pressed = Pressed::last(self.person_typed_at(), Instant::now());
        let Some(refusal) = self.question_refusal(key, answer, pressed, gives) else {
            return Some(pressed);
        };
        log::debug!("native sessions: a question took no answer: {refusal:?}");
        if refusal == Refusal::NotCurrent {
            self.note_current_card();
        }
        self.editor.message(refusal.message());
        None
    }

    /// The key pressed last, if session `key`'s line takes an answer of it; else the echo area says
    /// why.
    pub(super) fn request_admits(&mut self, key: SessionKey, line: BufferId) -> Option<Pressed> {
        let pressed = Pressed::last(self.person_typed_at(), Instant::now());
        let Some(refusal) = self.request_refusal(key, line, pressed) else {
            return Some(pressed);
        };
        log::debug!("native sessions: a request took no answer: {refusal:?}");
        // Point came to it with this key: the wait starts now.
        if refusal == Refusal::NotCurrent {
            self.note_current_card();
        }
        self.editor.message(refusal.message());
        None
    }

    /// Whether a key that types, pressed now in a question's answer input, comes before its block was
    /// there [`QUIET`]: it is refused, and the echo area says so, so that a question is answered by
    /// what is typed once it shows (ADR 0182, "The gate").
    pub(in crate::app) fn answer_typed_too_soon(&mut self) -> bool {
        let selected = self.editor.tiled().0.buffer();
        let Some(key) = self.answer_session(selected) else {
            return false;
        };
        let permissions = &self.hosting.natives.permissions;
        let asking = (permissions.asks.shown(key)).is_some_and(|ask| ask.asking().is_some());
        let came = (permissions.requests.drawn.iter())
            .find(|drawn| drawn.key == key)
            .map(|drawn| drawn.came);
        let soon = came.is_none_or(|came| std::time::Instant::now() < came + QUIET);
        if !asking || !soon {
            return false;
        }
        self.editor
            .message("The question just came: read it, then type your answer");
        true
    }

    /// Whether session `key`'s line's window shows every row of it, at the width it is written at.
    pub(in crate::app::sessions::hosting::native::permissions) fn line_shows_all(
        &self,
        key: SessionKey,
    ) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let drawn = &self.hosting.natives.permissions.requests.drawn;
        let drawn = drawn.iter().find(|drawn| drawn.key == key);
        let Some((width, rows)) = drawn.and_then(super::Drawn::written) else {
            return false;
        };
        // The choices take no answer under the narrowest.
        let narrow =
            drawn.is_some_and(|drawn| drawn.chosen.written().is_some() && !drawn.chosen.takes());
        let Some(id) = self.editor.dock_window(native.buffer, DockSlot::Card) else {
            return false;
        };
        let (Some(window), Some(regions)) = (self.editor.window_by_id(id), self.editor.regions(id))
        else {
            return false;
        };
        let wraps = (self.editor.buffer(window.buffer())).is_some_and(|buffer| buffer.wraps());
        let scroll = window.scroll();
        let columns = regions.text.columns;
        Some(window.buffer()) == native.line
            && !wraps
            && !narrow
            && (columns >= NARROWEST && columns >= width && regions.text.rows >= rows)
            && (scroll.start, scroll.left) == (0, 0)
    }

    /// The width session `key`'s line is written at, if a window carries it.
    pub(super) fn line_width(&self, key: SessionKey) -> Option<usize> {
        let native = self.hosting.natives.map.get(&key)?;
        let (_, regions) = carrier(&self.editor, native.buffer, DockSlot::Card)?;
        Some(regions.gutter.columns + regions.text.columns)
    }

    /// What session `key`'s line, `line`, says now.
    pub(super) fn line_says(&self, key: SessionKey, line: BufferId) -> Says {
        let pressed = Pressed::next(self.person_typed_at(), Instant::now());
        Says {
            here: self.editor.tiled().0.buffer() == line,
            answers: self.request_refusal(key, line, pressed).is_none(),
        }
    }

    /// When the line in front is lit, its wait alone keeping it dim.
    pub(in crate::app::sessions::hosting::native) fn line_lit_deadline(&self) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let current = permissions.current?;
        let drawn = permissions
            .requests
            .drawn
            .iter()
            .find(|drawn| drawn.key == current.key)?;
        // A question's choices, while its answer input has the composer's place, else the line.
        let dim = match drawn.chosen.dim() {
            Some(dim) => dim,
            None => {
                let (says, ..) = drawn.line.as_ref()?;
                says.here && !says.answers
            }
        };
        let since = self.request_since(current.key, current)?;
        let last = self.agent_person_typed();
        // Past it, what keeps it dim is no wait.
        dim.then(|| lit_at(since, last))
            .filter(|at| *at > Instant::now())
    }

    /// Whether the selected line, if one is, takes an answer now: what its keys check, with the next
    /// key the answer, and what was read of its call. For end-to-end flows.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn request_state(&self) -> Option<serde_json::Value> {
        let line = self.editor.tiled().0.buffer();
        let key = (self.line_session(line))
            .or_else(|| self.answer_session(line))
            .or_else(|| {
                let drawn = &self.hosting.natives.permissions.requests.drawn;
                drawn.first().map(|drawn| drawn.key)
            })?;
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        let request = ask.request()?;
        let pressed = Pressed::next(self.person_typed_at(), Instant::now());
        let (read, of) = request.reading.lines();
        if let Some(asking) = ask.asking() {
            let refusal = |gives| self.question_refusal(key, line, pressed, gives);
            let (take, own) = (refusal(Gives::Take), refusal(Gives::Own));
            let questions = asking.questions();
            let places = request.block.asked();
            let option_read = |at: usize| {
                (places.and_then(|places| places.options.get(at)))
                    .is_some_and(|rows| request.reading.read(rows.clone()))
            };
            let options = questions.current().map_or(0, |asked| asked.options.len());
            let drawn = &self.hosting.natives.permissions.requests.drawn;
            let drawn = drawn.iter().find(|drawn| drawn.key == key);
            return Some(serde_json::json!({
                "seen": self.window_seen_since().is_some(),
                "question": true,
                "answering": self.answering(key),
                "place": [questions.place().0, questions.place().1],
                "mark": match questions.mark() {
                    crate::sessions::native::request::questions::Mark::Option(at) => {
                        serde_json::json!(at)
                    }
                    crate::sessions::native::request::questions::Mark::Input => {
                        serde_json::json!("input")
                    }
                },
                "marked": (0..options).filter(|&at| questions.marked(at)).collect::<Vec<_>>(),
                "takes": take.is_none(),
                "gives_own": own.is_none(),
                "refusal": take.map(|refusal| format!("{refusal:?}")),
                "own_refusal": own.map(|refusal| format!("{refusal:?}")),
                "question_read": places.is_some_and(|places| request.reading.read(places.question.clone())),
                "options_read": (0..options).filter(|&at| option_read(at)).collect::<Vec<_>>(),
                "read": read,
                "of": of,
                "choices": drawn.and_then(|drawn| drawn.chosen.text()),
                "line": drawn
                    .and_then(|drawn| drawn.line.as_ref())
                    .map(|(_, _, line)| line.shown.text.clone()),
            }));
        }
        let refusal = self.request_refusal(key, line, pressed);
        Some(serde_json::json!({
            // Whether oso's window is in front and not covered, as the window system said.
            "seen": self.window_seen_since().is_some(),
            "takes_answer": refusal.is_none(),
            "refusal": refusal.map(|refusal| format!("{refusal:?}")),
            "allows": refusal.is_none() && request.allows_call(),
            "may_ask": refusal.is_none() && request.may_ask_unread(),
            "read": read,
            "of": of,
            "last_in_view": request.reading.last_in_view(),
            "line": self.hosting.natives.permissions.requests.drawn.iter()
                .find(|drawn| drawn.key == key)
                .and_then(|drawn| drawn.line.as_ref())
                .map(|(_, _, line)| line.shown.text.clone()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        Gives, Pressed, QUIET, Refusal, Typed, gives_in_time, lit_at, own_since, since, waited,
    };

    #[test]
    fn an_answer_waits_since_what_came_in_front_and_since_the_key_before() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        let pressed = |ms, before: Option<u64>| Pressed {
            at: at(ms),
            before: before.map(at),
        };
        assert!(waited(
            since,
            Pressed {
                at: since + QUIET,
                before: None,
            }
        ));
        assert!(!waited(since, pressed(499, None)));
        assert!(!waited(since, pressed(900, Some(500))));
        assert!(waited(since, pressed(1000, Some(500))));
        // What came after the key was pressed was not what it answers.
        assert!(!waited(at(700), pressed(600, None)));
        assert_eq!(lit_at(since, None), since + QUIET);
        assert_eq!(lit_at(since, Some(at(300))), at(300) + QUIET);
        assert_eq!(lit_at(at(300), Some(since)), at(300) + QUIET);
    }

    /// A key pressed before the call it would answer was shown, as another was, or before oso's window
    /// came in front, answers nothing, whatever was noted of point.
    #[test]
    fn a_call_is_answered_by_no_key_pressed_before_it_could_be() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pressed = Pressed {
            at: at(1000),
            before: None,
        };
        assert!(waited(since(at(0), at(0), at(0)), pressed));
        for late in [(1001, 0, 0), (0, 1001, 0), (0, 0, 1001), (0, 501, 0)] {
            let since = since(at(late.0), at(late.1), at(late.2));
            assert!(!waited(since, pressed), "{late:?}");
        }
    }

    #[test]
    fn a_chord_waits_to_its_first_key() {
        let since = Instant::now();
        let at = |ms: u64| since + Duration::from_millis(ms);
        // `C-c` in the wait, `C-k` after it.
        let typed = Typed {
            last: Some(at(900)),
            before: Some(at(400)),
            first: Some(at(400)),
            before_first: None,
        };
        assert!(!waited(since, Pressed::last(typed, at(901))));
        // Both after it, right after one another.
        let typed = Typed {
            last: Some(at(660)),
            before: Some(at(600)),
            first: Some(at(600)),
            ..typed
        };
        assert!(waited(since, Pressed::last(typed, at(661))));
        // The next key is one of its own.
        assert!(!waited(since, Pressed::next(typed, at(1100))));
        assert!(waited(since, Pressed::next(typed, at(1160))));
    }

    /// A question's option is taken, or those marked given, under the whole quiet wait: since its
    /// block came, since point came to the answer input, since oso's window came in front, and since
    /// the key before (ADR 0182, "The gate").
    #[test]
    fn taking_an_option_waits_since_the_block_the_input_the_front_and_the_key_before() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pressed = |ms, before: Option<u64>| Pressed {
            at: at(ms),
            before: before.map(at),
        };
        // Each of the three coming late: the input selected, the block, the front.
        for late in [(600, 0, 0), (0, 600, 0), (0, 0, 600)] {
            let since = since(at(late.0), at(late.1), at(late.2));
            assert!(
                !gives_in_time(Gives::Take, since, pressed(1000, None)),
                "{late:?}"
            );
            assert!(
                gives_in_time(Gives::Take, since, pressed(1100, None)),
                "{late:?}"
            );
        }
        let since = since(at(0), at(0), at(0));
        assert!(
            !gives_in_time(Gives::Take, since, pressed(1000, Some(700))),
            "the key before"
        );
        assert!(gives_in_time(Gives::Take, since, pressed(1000, Some(500))));
    }

    /// An own answer is given not since the key before, as the person writes it and then gives it,
    /// but since a composition was committed and a dictated text settled, and never while one is
    /// under way.
    #[test]
    fn an_own_answer_waits_since_a_commit_and_a_dictation_not_since_the_key_before() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pressed = |ms, before: Option<u64>| Pressed {
            at: at(ms),
            before: before.map(at),
        };
        let since = since(at(0), at(0), at(0));
        // Typed right up to it.
        let own = own_since(since, None, Ok(None)).unwrap();
        assert!(gives_in_time(Gives::Own, own, pressed(600, Some(590))));
        assert!(
            !gives_in_time(Gives::Own, own, pressed(400, None)),
            "the wait itself"
        );
        // A composition committed a moment before.
        let own = own_since(since, Some(at(300)), Ok(None)).unwrap();
        assert!(!gives_in_time(Gives::Own, own, pressed(700, None)));
        assert!(gives_in_time(Gives::Own, own, pressed(800, None)));
        // A dictated text settled a moment before.
        let own = own_since(since, None, Ok(Some(at(400)))).unwrap();
        assert!(!gives_in_time(Gives::Own, own, pressed(800, None)));
        assert!(gives_in_time(Gives::Own, own, pressed(900, None)));
        // A dictation under way.
        assert_eq!(own_since(since, None, Err(())), Err(Refusal::Dictation));
    }
}
