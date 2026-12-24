//! Whether a native session's call takes an answer now from its line, or its questions a send or a
//! digit's pick from their float (ADR 0182, "Point" 5; ADR 0310, "The gate"): the one check of their
//! keys, of what the line shows of them and of the dev state, so that a key does what they say and
//! end-to-end flows wait for what the keys check.
//!
//! Must not depend on: how a frame is drawn; the line's keys ask, and this answers. What was read is
//! asked apart.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::frame::WindowRegions;
use oso_core::window::DockSlot;

use super::super::card::Current;
use crate::app::App;
use crate::app::agent::{QUIET, Typed};
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::native::request::line::{NARROWEST, Point, Says};
use crate::sessions::worker::SessionKey;

/// The columns a line above the composer's float has in the window of `host`, a conversation whose
/// text is at most `most` cells wide: as many as that text, with the wrap's mark (ADR 0327, ADR 0353).
/// A conversation's gutter is only the margin that centres it, which the line is not over ("The
/// text's place, as amended").
fn over_text(host: &WindowRegions, most: Option<usize>) -> usize {
    let text = host.text.columns;
    most.map_or(text, |most| text.min(most.saturating_add(1)))
}

/// Why a line takes no answer now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native::permissions) enum Refusal {
    /// A macro replays.
    Macro,
    /// The line is not the selected buffer point came to, or oso's window is not in front.
    NotCurrent,
    /// Its quiet moment has not passed since point came to it, since its call came, or since the
    /// key before.
    Wait,
    /// A questions' float's picks changed in the quiet moment before the send (ADR 0310).
    Changed,
    /// A questions' float showed in the quiet moment before a digit (ADR 0310).
    Soon,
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
            Self::Changed => "Not sent: the picks just changed. Send again in half a second",
            Self::Soon => "The questions just showed: read them, then pick",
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
/// and of oso's window coming in front. Questions', of point coming to their float, of their block
/// being shown, and of oso's window coming in front.
fn since(point: Instant, shown: Instant, front: Instant) -> Instant {
    point.max(shown).max(front)
}

/// What a key of a questions' float gives (ADR 0310, "The gate").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) enum Gives {
    /// A digit's pick that sends nothing: not in the float's first quiet wait, nor from a macro.
    Pick,
    /// The send, a pick that sends, or the questions declined: under the whole quiet wait, since the
    /// float showed, since the picks last changed, and since a composition was committed and a
    /// dictated text settled; never while a dictation is under way.
    Send,
}

/// Since when a send may be, of one that may be from `since`: the latest of that, of a composition
/// being `committed` and of a dictated text settling; none while a dictation or its fix is under
/// way, `dictated` being `Err` then.
fn send_since(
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

/// Since when a call could be answered, `since` being so for its line: in the `composer`, where the
/// person writes, also not since a composition or a dictated text, as a send (ADR 0308).
pub(in crate::app::sessions::hosting::native::permissions) fn answer_since(
    composer: bool,
    since: Instant,
    committed: Option<Instant>,
    dictated: Result<Option<Instant>, ()>,
) -> Result<Instant, Refusal> {
    if composer {
        send_since(since, committed, dictated)
    } else {
        Ok(since)
    }
}

/// Why a digit `pressed` picks nothing in a float that showed at `opened`, if it picks nothing.
fn pick_refusal(opened: Instant, pressed: Pressed) -> Option<Refusal> {
    (pressed.at < opened + QUIET).then_some(Refusal::Soon)
}

/// Why a send `pressed` is refused, if it is, its quiet wait being from `since` and the picks
/// having last changed at `changed`.
fn send_refusal(since: Instant, changed: Option<Instant>, pressed: Pressed) -> Option<Refusal> {
    let since = changed.map_or(since, |changed| changed.max(since));
    if waited(since, pressed) {
        return None;
    }
    let by_picks = changed.is_some_and(|changed| changed == since && pressed.at < changed + QUIET);
    Some(if by_picks {
        Refusal::Changed
    } else {
        Refusal::Wait
    })
}

/// When a line dim now for the quiet wait alone is lit: [`QUIET`] after what came in front at
/// `since`, and after the last key.
fn lit_at(since: Instant, last: Option<Instant>) -> Instant {
    last.map_or(since, |last| last.max(since)) + QUIET
}

impl App {
    /// Why session `key`'s call takes no answer from a key `pressed` so at `line`, its line or the
    /// session's composer, if it takes none. The one check for both; from the composer, where the
    /// person writes, also not since a composition or a dictated text (ADR 0308).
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
        let since = match self.place_since(key, current) {
            Ok(since) => since,
            Err(refusal) => return Some(refusal),
        };
        if !waited(since, pressed) {
            return Some(Refusal::Wait);
        }
        // Whole only since it was last looked at: the person has not seen it.
        (!current.whole || !self.line_shows_all(key)).then_some(Refusal::Cut)
    }

    /// Since when session `key`'s call could be answered where point is, `current`, its line or the
    /// session's composer; or why it could not, whatever the time.
    fn place_since(&self, key: SessionKey, current: Current) -> Result<Instant, Refusal> {
        let since = self
            .request_since(key, current)
            .ok_or(Refusal::NotCurrent)?;
        let composer = self.composer_session(current.place).is_some();
        let dictated = self.dictation_quiet_since();
        answer_since(composer, since, self.composition_committed(), dictated)
    }

    /// Since when session `key`'s line, with point on it, waits to take a key: what its keys are judged
    /// by. None while it takes none whatever the time: oso's window is not in front.
    pub(super) fn line_since(&self, key: SessionKey) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let current = (permissions.current).filter(|now| now.key == key)?;
        self.request_since(key, current)
    }

    /// Since when the call session `key` shows could be answered where point is, `current`: the latest
    /// of point coming there, of the call being shown, of oso's window coming in front, and, longer, of
    /// a prompt an agent opened closing. Worked out here, whatever was noted when. None with no call,
    /// or with oso's window not in front.
    fn request_since(&self, key: SessionKey, current: Current) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let ask = permissions.asks.shown(key)?;
        let shown = ask.shown.filter(|_| ask.asked.is_some())?;
        // A question's block came as it was put in, which the one before it answered did not.
        let came = (permissions.requests.of(key)).map_or(shown, |waiting| waiting.came.max(shown));
        let since = since(current.since, came, self.window_seen_since()?);
        Some(self.waits_after_agents(since))
    }

    /// Why session `key`'s questions' float, `float`, gives nothing from a key `pressed` so of what
    /// `gives` says, if it gives nothing: a digit's pick, nothing in the float's first quiet wait
    /// or from a macro; a send, as a line's keys, and also not since the float showed, since the
    /// picks last changed, since a composition was committed or a dictation's text settled, and
    /// never while one is under way. What was read is asked apart.
    pub(super) fn question_refusal(
        &self,
        key: SessionKey,
        float: BufferId,
        pressed: Pressed,
        gives: Gives,
    ) -> Option<Refusal> {
        if self.editor.macro_replaying() {
            return Some(Refusal::Macro);
        }
        let permissions = &self.hosting.natives.permissions;
        let floated = permissions
            .requests
            .of(key)
            .and_then(|w| w.floated.as_ref());
        let Some(opened) = floated.and_then(|floated| floated.opened) else {
            return Some(Refusal::NotCurrent);
        };
        if gives == Gives::Pick {
            return pick_refusal(opened, pressed);
        }
        let current = (permissions.current).filter(|now| now.key == key && now.place == float);
        let Some(current) = current else {
            return Some(Refusal::NotCurrent);
        };
        let Some(since) = self.line_since(key) else {
            return Some(Refusal::NotCurrent);
        };
        let committed = self.composition_committed();
        let since = match send_since(since.max(opened), committed, self.dictation_quiet_since()) {
            Ok(since) => since,
            Err(refusal) => return Some(refusal),
        };
        let changed = floated.and_then(|floated| floated.changed);
        if let Some(refusal) = send_refusal(since, changed, pressed) {
            return Some(refusal);
        }
        (!current.whole || !self.questions_shown(key)).then_some(Refusal::Cut)
    }

    /// The key pressed last, if session `key`'s questions' float, `float`, gives what `gives` says of
    /// it; else the echo area says why.
    pub(super) fn question_admits(
        &mut self,
        key: SessionKey,
        float: BufferId,
        gives: Gives,
    ) -> Option<Pressed> {
        let pressed = Pressed::last(self.person_typed_at(), Instant::now());
        let Some(refusal) = self.question_refusal(key, float, pressed, gives) else {
            return Some(pressed);
        };
        log::debug!("native sessions: a question took no answer: {refusal:?}");
        if refusal == Refusal::NotCurrent {
            self.note_current_card();
        }
        self.editor.message(refusal.message());
        None
    }

    /// The key pressed last, if session `key`'s line takes an answer of it; else the line says why.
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
        self.refuse(key, refusal.shortly(), refusal.message());
        None
    }

    /// Whether session `key`'s line's window shows every row of it, at the width it is written at.
    pub(in crate::app::sessions::hosting::native::permissions) fn line_shows_all(
        &self,
        key: SessionKey,
    ) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let waiting = self.hosting.natives.permissions.requests.of(key);
        let Some((width, rows)) = waiting.and_then(super::Waiting::written) else {
            return false;
        };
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
            && (columns >= NARROWEST && columns >= width && regions.text.rows >= rows)
            && (scroll.start, scroll.left) == (0, 0)
    }

    /// The width session `key`'s line is written at, if a window carries it: that of the text it lies
    /// over, also where it is carved, so that its rows, which say whether the float has
    /// room, never turn on whether it shows.
    pub(super) fn line_width(&self, key: SessionKey) -> Option<usize> {
        let native = self.hosting.natives.map.get(&key)?;
        let (_, regions) = carrier(&self.editor, native.buffer, DockSlot::Card)?;
        Some(over_text(regions, self.editor.session_text_width()))
    }

    /// What session `key`'s line, `line`, says now.
    pub(super) fn line_says(&self, key: SessionKey, line: BufferId) -> Says {
        let pressed = Pressed::next(self.person_typed_at(), Instant::now());
        let selected = self.editor.tiled().0.buffer();
        let point = match () {
            () if selected == line => Point::Line,
            () if self.composer_session(selected) == Some(key) => Point::Composer,
            () => Point::Elsewhere,
        };
        let answers =
            point != Point::Elsewhere && self.request_refusal(key, selected, pressed).is_none();
        Says {
            point,
            answers,
            titled: self.title_in_view(key),
            refused: self.refused(key),
        }
    }

    /// When the line in front is lit, its wait alone keeping it dim.
    pub(in crate::app::sessions::hosting::native) fn line_lit_deadline(&self) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        let current = permissions.current?;
        let waiting = permissions.requests.of(current.key)?;
        let (says, ..) = waiting.drawn.line.as_ref()?;
        let dim = says.point != Point::Elsewhere && !says.answers;
        let since = self.place_since(current.key, current).ok()?;
        let last = self.agent_person_typed();
        // Past it, what keeps it dim is no wait.
        dim.then(|| lit_at(since, last))
            .filter(|at| *at > Instant::now())
    }

    /// Whether the selected line, if one is, takes an answer now, or the questions' float a send:
    /// what its keys check, with the next key the answer, and what was read of its call. For
    /// end-to-end flows.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn request_state(&self) -> Option<serde_json::Value> {
        let line = self.editor.tiled().0.buffer();
        let key = (self.line_session(line))
            .or_else(|| self.questions_session(self.editor.window().buffer()))
            .or_else(|| {
                let waiting = &self.hosting.natives.permissions.requests.waiting;
                waiting.first().map(|waiting| waiting.key)
            })?;
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        let shown = ask.in_block()?;
        let pressed = Pressed::next(self.person_typed_at(), Instant::now());
        let (read, of) = shown.reading.lines();
        if ask.asking().is_some() {
            return self.questions_state(key, pressed);
        }
        let refusal = self.request_refusal(key, line, pressed);
        Some(serde_json::json!({
            // Whether oso's window is in front and not covered, as the window system said.
            "seen": self.window_seen_since().is_some(),
            "takes_answer": refusal.is_none(),
            "refusal": refusal.map(|refusal| format!("{refusal:?}")),
            "plan": ask.plan().is_some(),
            // What its first rows say, none of them long.
            "text": (shown.body.text.lines().take(4))
                .map(|row| row.chars().take(80).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n"),
            "allows": refusal.is_none() && shown.reading.allows(),
            "may_ask": refusal.is_none() && shown.reading.may_ask(),
            "read": read,
            "of": of,
            "last_in_view": shown.reading.last_in_view(),
            "line": self.hosting.natives.permissions.requests.of(key)
                .and_then(|waiting| waiting.drawn.line.as_ref())
                .map(|(_, _, line)| line.shown.text.clone()),
            // Why the person's last key did not answer, where the line says so.
            "refused": self.refused(key),
        }))
    }

    /// What session `key`'s questions' float takes now, of a key `pressed` so, and what it shows.
    /// For end-to-end flows.
    #[cfg(feature = "dev")]
    fn questions_state(&self, key: SessionKey, pressed: Pressed) -> Option<serde_json::Value> {
        use crate::sessions::native::request::picks::Spot;
        let ask = self.hosting.natives.permissions.asks.shown(key)?;
        let picks = ask.asking()?.picks();
        let float = self.hosting.natives.map.get(&key).and_then(|n| n.questions);
        let floated = (self.hosting.natives.permissions.requests.of(key))
            .and_then(|waiting| waiting.floated.as_ref());
        let refusal = |gives| float.map(|float| self.question_refusal(key, float, pressed, gives));
        let (send, pick) = (refusal(Gives::Send), refusal(Gives::Pick));
        let count = picks.asked().len();
        let all_read = floated.is_some_and(|floated| floated.all_read(count));
        let answered = picks.unanswered().is_none();
        let spot = match picks.spot() {
            Spot::Option { question, option } => serde_json::json!([question, option]),
            Spot::Other(question) => serde_json::json!([question, "other"]),
            Spot::Send => serde_json::json!("send"),
        };
        let line = self
            .hosting
            .natives
            .permissions
            .requests
            .of(key)
            .and_then(|waiting| waiting.drawn.line.as_ref())
            .map(|(_, _, line)| line.shown.text.clone());
        Some(serde_json::json!({
            "seen": self.window_seen_since().is_some(),
            "question": true,
            "float": self.questions_shown(key),
            "spot": spot,
            "picked": (0..count)
                .map(|q| (0..picks.asked()[q].options.len()).filter(|&o| picks.picked(q, o)).collect())
                .collect::<Vec<Vec<usize>>>(),
            "own": (0..count).map(|q| picks.own(q).is_some()).collect::<Vec<bool>>(),
            "read": (0..count)
                .map(|q| floated.is_some_and(|floated| floated.read(q)))
                .collect::<Vec<bool>>(),
            "takes_send": send == Some(None) && all_read && answered,
            "takes_pick": pick == Some(None),
            "refusal": send.flatten().map(|refusal| format!("{refusal:?}")),
            "pick_refusal": pick.flatten().map(|refusal| format!("{refusal:?}")),
            "text": floated.and_then(|f| f.drawn()).map(|drawn| drawn.shown.text.clone()),
            "line": line,
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::float::Floated;
    use super::{
        Pressed, QUIET, Refusal, Typed, answer_since, lit_at, over_text, pick_refusal,
        send_refusal, send_since, since, waited,
    };
    use crate::sessions::native::request::float::{Says, float};
    use crate::sessions::native::request::picks::Picks;
    use crate::sessions::native::request::questions::tests::asked;

    /// A request's line is written as wide as it is laid out above the composer's float, in a window of
    /// any width, so that its answers' keys and how much was read of its call are all in it: over the
    /// text and past the margin that centres it (ADR 0327, ADR 0353).
    #[test]
    fn a_line_is_as_wide_as_the_text_it_lies_over() {
        use oso_core::buffer::Mode;
        use oso_core::editor::Editor;
        use oso_core::frame::FrameSize;
        use oso_core::window::DockSlot;
        let mut editor = Editor::default();
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let input = editor.add_internal_buffer("*compose: s*".to_owned(), Mode::Composer);
        editor.set_dock(host, DockSlot::Composer, Some(input));
        let line = editor.add_internal_buffer("*request: s*".to_owned(), Mode::Request);
        editor.set_dock(host, DockSlot::Card, Some(line));
        for (most, centred) in [None, Some(40), Some(100)]
            .into_iter()
            .flat_map(|most| [(most, false), (most, true)])
        {
            editor.set_session_text_width(most);
            editor.set_session_text_centred(centred);
            for columns in [30, 41, 42, 45, 100, 101, 102, 240] {
                editor.set_frame_size(FrameSize { rows: 30, columns });
                let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
                let line = editor.dock_window(host, DockSlot::Card).unwrap();
                let its = editor.regions(line).unwrap().text;
                let carrier = editor.regions(editor.window().id()).unwrap();
                let wide = over_text(carrier, most);
                assert_eq!(
                    (its.column, its.columns),
                    (carrier.text.column, wide),
                    "{most:?} {columns}"
                );
                assert!(
                    most.is_none_or(|most| wide <= most + 1),
                    "{most:?} {columns}"
                );
                let float = editor.frame().floated(composer).unwrap();
                assert_eq!(
                    (its.row + its.rows, its.columns),
                    (float.row, float.columns + 2)
                );
            }
        }
    }

    /// A send, and a pick that sends, waits until every question was read: all its rows in the
    /// float's view (ADR 0310, "Read"). A float shorter than its rows has the questions below read
    /// only once it is scrolled to them; a row half in view is not read.
    #[test]
    fn nothing_is_sent_until_every_question_was_read() {
        let mut first = asked("Which size?", &["Small", "Large"], false);
        first.header = "Size".to_owned();
        let mut second = asked("Which colors?", &["Red", "Green", "Blue"], true);
        second.header = "Hue".to_owned();
        let says = Says { unread: true };
        let written = float(&Picks::new(vec![first, second]), says, 60);
        let (one, two) = (written.rows_of(0), written.rows_of(1));
        assert!(one.end <= two.start, "{one:?} {two:?}");
        let mut floated = Floated::default();
        floated.wrote(says, 60, written);
        assert_eq!(floated.unread(2), Some(0), "nothing in view yet");
        // In view down to the second question's last row but one: only the first is read.
        assert!(floated.look((0, two.end - 1), 2, |_, _| false));
        assert!(floated.read(0) && !floated.read(1));
        assert_eq!(floated.unread(2), Some(1));
        assert!(!floated.all_read(2));
        // Scrolled on to the last row: both are read, and stay read.
        assert!(floated.look((two.end - 1, 1), 2, |_, _| false));
        assert_eq!(floated.unread(2), None);
        assert!(floated.all_read(2));
        assert!(
            !floated.look((0, 1), 2, |_, _| false),
            "nothing new came to be read"
        );
        // A call of one single-choice question: its pick sends, and waits for the same.
        let written = float(
            &Picks::new(vec![asked("Which name?", &["Ann", "Bob"], false)]),
            says,
            60,
        );
        let rows = written.rows_of(0);
        let mut floated = Floated::default();
        floated.wrote(says, 60, written);
        assert!(!floated.look((rows.start, rows.len() - 1), 1, |_, _| false));
        assert_eq!(floated.unread(1), Some(0));
        assert!(floated.look((rows.start, rows.len()), 1, |_, _| false));
        assert_eq!(floated.unread(1), None);
    }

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

    /// From the composer, a chord answers no call sooner than the quiet wait after a composition was
    /// committed or a dictated text settled, and none while a dictation is under way; on the line, as
    /// ever (ADR 0308).
    #[test]
    fn a_chord_in_the_composer_waits_for_what_was_written_there() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (committed, dictated) in [(Some(at(900)), None), (None, Some(at(900)))] {
            let composer = answer_since(true, at(0), committed, Ok(dictated));
            assert_eq!(composer, Ok(at(900)));
            assert_eq!(
                answer_since(false, at(0), committed, Ok(dictated)),
                Ok(at(0))
            );
        }
        assert_eq!(
            answer_since(true, at(0), None, Err(())),
            Err(Refusal::Dictation)
        );
        assert_eq!(answer_since(false, at(0), None, Err(())), Ok(at(0)));
    }

    /// A call that shows just before a chord, or between its keys, is not answered by it, however long
    /// point has been in the composer.
    #[test]
    fn a_chord_answers_no_call_that_just_came() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let chord = |first, last| {
            let mut typed = Typed::default();
            typed.key(at(first), false);
            typed.key(at(last), true);
            Pressed::last(typed, at(last))
        };
        let came = since(at(0), at(10_000), at(0));
        assert!(!waited(came, chord(9_900, 10_600)), "between its keys");
        assert!(!waited(came, chord(10_499, 11_200)), "just before it");
        assert!(waited(came, chord(10_500, 10_600)));
    }

    /// A digit picks nothing in the float's first quiet wait, whatever came before (ADR 0310).
    #[test]
    fn a_digit_picks_nothing_in_the_floats_first_quiet_wait() {
        let opened = Instant::now();
        let at = |ms: u64| opened + Duration::from_millis(ms);
        let pressed = |ms| Pressed {
            at: at(ms),
            before: Some(at(0)),
        };
        assert_eq!(pick_refusal(opened, pressed(499)), Some(Refusal::Soon));
        assert_eq!(pick_refusal(opened, pressed(500)), None);
        // A digit typed for something else just before the float opened picks nothing.
        let before = Pressed {
            at: opened - Duration::from_millis(10),
            before: None,
        };
        assert_eq!(pick_refusal(opened, before), Some(Refusal::Soon));
    }

    /// The send waits the whole quiet wait: since the float showed, since the key before, and since
    /// the picks last changed, which it says (ADR 0310, "The gate").
    #[test]
    fn a_send_waits_since_the_float_the_key_before_and_the_last_pick() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pressed = |ms, before: Option<u64>| Pressed {
            at: at(ms),
            before: before.map(at),
        };
        let shown = since(at(0), at(0), at(0));
        assert_eq!(
            send_refusal(shown, None, pressed(400, None)),
            Some(Refusal::Wait)
        );
        assert_eq!(send_refusal(shown, None, pressed(600, None)), None);
        // A digit picked at 700, then the send at 900: the picks changed.
        let refused = send_refusal(shown, Some(at(700)), pressed(900, Some(700)));
        assert_eq!(refused, Some(Refusal::Changed));
        assert_eq!(
            send_refusal(shown, Some(at(700)), pressed(1200, Some(700))),
            None
        );
        // The key before, not a pick, keeps it waiting too.
        let refused = send_refusal(shown, Some(at(100)), pressed(1000, Some(800)));
        assert_eq!(refused, Some(Refusal::Wait));
        // Each of the three coming late: the float selected, the block, the front.
        for late in [(600, 0, 0), (0, 600, 0), (0, 0, 600)] {
            let since = since(at(late.0), at(late.1), at(late.2));
            assert!(
                send_refusal(since, None, pressed(1000, None)).is_some(),
                "{late:?}"
            );
            assert!(
                send_refusal(since, None, pressed(1100, None)).is_none(),
                "{late:?}"
            );
        }
    }

    /// A send waits since a composition was committed and a dictated text settled, and never while
    /// one is under way.
    #[test]
    fn a_send_waits_since_a_commit_and_a_dictation() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let pressed = |ms| Pressed {
            at: at(ms),
            before: None,
        };
        let shown = since(at(0), at(0), at(0));
        let from = send_since(shown, Some(at(300)), Ok(None)).unwrap();
        assert!(send_refusal(from, None, pressed(700)).is_some());
        assert!(send_refusal(from, None, pressed(800)).is_none());
        let from = send_since(shown, None, Ok(Some(at(400)))).unwrap();
        assert!(send_refusal(from, None, pressed(800)).is_some());
        assert!(send_refusal(from, None, pressed(900)).is_none());
        assert_eq!(send_since(shown, None, Err(())), Err(Refusal::Dictation));
    }
}
