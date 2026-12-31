//! An agent acts on the device the person lent it to act on (ADR 0357, step 8): `device_act` on the UI
//! thread, from the request to the touch and its answer.
//!
//! Must not depend on: a helper, or who may lend; a loan is `lending`'s, and what goes to the device
//! goes to the frames' thread.
//!
//! - Only a loan to act acts, and only while a window shows the device live.
//! - An act names an element of the agent's last look, which counts for 60 s and in the helper that gave
//!   it. Before the touch the helper says whether that element is there as it was.
//! - The person comes first: an act waits while they use the device, and their touch ends a scroll or a
//!   text. The answer says neither how they use it nor that a key came.
//! - A text is typed by the helper ([`typing`]). It is here only until it goes there.
//! - The log has the act and the element's kind, never its name, nor a text or how long it is.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::DeviceLent;
use oso_device::message::{Button, Finger, Place};
use serde_json::json;

pub(super) use kept::Kept;
use kept::Thing;
use scroll::Scroll;

use super::live::{AskKept, Does, Text};
use super::look::{NOT_LENT, kind_said};
use super::touch::{Sent, Target};
use super::{App, Devices};
use crate::channel::picture::Slow;
use crate::channel::protocol::device::{Act, On, Way};
use crate::channel::{Connection, Reply};

mod kept;
mod scroll;
mod typing;

/// How long an act waits for the person.
const WAITS: Duration = Duration::from_secs(10);
/// How long after their last touch the person still uses the device.
const AFTER_TOUCH: Duration = Duration::from_secs(1);
/// How long the helper may take to look at one of them.
const LOOKS: Duration = Duration::from_secs(3);
/// How long the helper may take to say that an act's last touch went on to the device.
const HANDS: Duration = Duration::from_secs(1);
/// How long the frame around what was acted on shows.
const SHOWS: Duration = Duration::from_secs(1);

const ONLY_LOOK: &str = "The device is lent to you to look at, not to act on: only the person changes that, who ends the loan and lends it again";
const OLD: &str = "That look does not count any more: look again";
const MOVED: &str = "It is not there any more: look again";
const SILENT: &str = "The device did not answer, and nothing was touched; try again";
const UNKNOWN: &str = "The device did not say whether it got that. It may have happened: look before you do anything again";
const NOT_SHOWN: &str = "Ask the person to show the device";
/// A window shows it, but has only just begun to.
const NOT_READY: &str = "The device is not ready yet; try again in a moment";
const NO_TOUCH: &str = "The device takes no touch: the simulator's input service does not answer";
const IN_USE: &str = "The person is using the device";
/// Of a scroll, and of a text.
const CUT_SHORT: [&str; 2] = [
    "The person is using the device: it did not scroll all the way",
    "The person is using the device: not all was typed",
];
const HIDDEN: [&str; 2] = [
    "The device is not shown any more: it did not scroll all the way",
    "The device is not shown any more: not all was typed",
];
const TOO_SMALL: &str = "It is too small to scroll";
pub(super) const BUSY: &str = "wait: the last act has not finished";
const TOO_OFTEN: &str = "wait: at most 2 acts a second; try again in a moment";
const ENDED: &str = "The loan ended before the act was over";

/// The acts under way, and what shows of those done.
#[derive(Default)]
pub(super) struct Acts {
    /// The last one's number.
    last: u64,
    open: Vec<Acting>,
    marks: Vec<Mark>,
    /// The person's last touch.
    touched: Option<(BufferId, Instant)>,
}

/// What an act does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Tap(Thing),
    /// Its text is [`Acting::text`].
    Type(Thing),
    Scroll(Way, Option<Thing>),
    Home,
}

impl Doing {
    fn thing(self) -> Option<Thing> {
        match self {
            Self::Tap(thing) | Self::Type(thing) => Some(thing),
            Self::Scroll(_, thing) => thing,
            Self::Home => None,
        }
    }

    /// As the log and the answer have it, with `verbs` for each act.
    fn said(self, [tap, types, scroll, home]: [&str; 4]) -> String {
        let of = |thing: Thing| kind_said(thing.kind);
        match self {
            Self::Tap(thing) => format!("{tap}: {}", of(thing)),
            Self::Type(thing) => format!("{types}: {}", of(thing)),
            Self::Scroll(way, thing) => {
                format!("{scroll} {}: {}", said(way), thing.map_or("screen", of))
            }
            Self::Home => home.into(),
        }
    }

    fn done(self) -> String {
        self.said(["tapped", "typed", "scrolled", "pressed home"])
    }

    /// Of the words for a scroll and for a text, those for this one.
    fn cut(self, [scroll, text]: [&'static str; 2]) -> &'static str {
        match self {
            Self::Type(_) => text,
            _ => scroll,
        }
    }
}

fn said(way: Way) -> &'static str {
    let its = Way::ALL.into_iter().find(|(_, its)| *its == way);
    its.map_or("", |(word, _)| word)
}

/// An act not answered yet.
struct Acting {
    number: u64,
    buffer: BufferId,
    doing: Doing,
    /// What it types, until that goes to the helper.
    text: Option<Text>,
    since: Instant,
    stage: Stage,
    reply: Sender<Reply>,
}

enum Stage {
    /// The person uses the device.
    Waits,
    /// The helper looks at the element until then.
    Looks(Instant),
    /// The agent's finger is on the device.
    Scrolls(Box<Scroll>),
    /// The helper types, until then.
    Types(Instant),
    /// All of it was sent. Until then the helper may say that it went on to the device.
    Hands(Instant),
}

impl Stage {
    /// Whether the device is being touched.
    fn is_under_way(&self) -> bool {
        matches!(self, Self::Scrolls(_) | Self::Types(_))
    }
}

/// The frame around what an agent acted on, or around the screen.
struct Mark {
    buffer: BufferId,
    place: Option<Place>,
    until: Instant,
}

impl Acts {
    /// What the frame with `agent` is around on the device `buffer` shows, if one shows: a place or the
    /// whole screen.
    pub(super) fn marked(&self, buffer: BufferId) -> Option<Option<Place>> {
        (self.marks.iter())
            .find(|mark| mark.buffer == buffer)
            .map(|mark| mark.place)
    }

    /// Whether a text is typed on the device `buffer` shows.
    pub(super) fn types_on(&self, buffer: BufferId) -> bool {
        (self.open.iter()).any(|its| its.buffer == buffer && matches!(its.stage, Stage::Types(_)))
    }

    /// When [`App::acts_due`] has something to do, if nothing comes before.
    pub(super) fn wakes(&self) -> Option<Instant> {
        let rests = self.touched.map(|(_, at)| at + AFTER_TOUCH);
        (self.open.iter())
            .filter_map(|acting| match &acting.stage {
                Stage::Waits => {
                    let over = acting.since + WAITS;
                    // One that passed is no reason: something else keeps it waiting.
                    let rests = rests.filter(|at| *at > acting.since && *at > Instant::now());
                    Some(rests.map_or(over, |at| at.min(over)))
                }
                Stage::Looks(until) | Stage::Types(until) | Stage::Hands(until) => Some(*until),
                Stage::Scrolls(scroll) => scroll.wakes(),
            })
            .chain(self.marks.iter().map(|mark| mark.until))
            .min()
    }
}

impl Devices {
    /// The agent's finger on the device `buffer` shows comes up, if it is down.
    pub(super) fn lift_agent(&mut self, buffer: BufferId) {
        let Self { acts, live, .. } = self;
        for acting in acts.open.iter_mut().filter(|its| its.buffer == buffer) {
            if let Stage::Scrolls(scroll) = &mut acting.stage {
                scroll.lifts(&mut |sent| live.touch(sent));
            }
        }
    }

    /// Whether the person touched the device `buffer` shows within the last second, or has a finger on
    /// it.
    fn touched_now(&self, buffer: BufferId, now: Instant) -> bool {
        (self.touch.on()).is_some_and(|(on, _)| on.buffer == buffer)
            || (self.acts.touched).is_some_and(|(on, at)| on == buffer && now < at + AFTER_TOUCH)
    }

    /// The helper keeps nothing more of the look an agent could act on.
    pub(super) fn leave_kept(&mut self, buffer: BufferId) {
        if let Some(kept) = self.lending.take_kept(buffer) {
            self.leave_look(buffer, (kept.run, kept.look));
        }
    }

    /// Nor of this look, by its helper's run and its number.
    pub(super) fn leave_look(&self, buffer: BufferId, its: (u64, u32)) {
        self.ask_kept(buffer, its, Does::Leave);
    }

    /// Asks something of this look at the device `buffer` shows.
    fn ask_kept(&self, buffer: BufferId, (run, look): (u64, u32), does: Does) {
        if let Some(shown) = self.shown.iter().find(|shown| shown.buffer == buffer) {
            self.live.ask_kept(AskKept {
                id: shown.id.clone(),
                run,
                look,
                does,
            });
        }
    }
}

impl App {
    /// `device_act` of `connection`'s: answered on `reply` once it is done or refused.
    pub(in crate::app) fn device_act(
        &mut self,
        connection: Connection,
        act: Act,
        reply: Sender<Reply>,
    ) {
        self.agent_log_often("device_act");
        let Some(buffer) = self.devices.lending.lent_to(connection) else {
            let _ = reply.send(Err(NOT_LENT.into()));
            return;
        };
        let now = Instant::now();
        let doing = match self.may_act(buffer, &act, now) {
            Ok(doing) => doing,
            Err(why) => {
                let row = format!("refused: {}: {why}", act.word());
                self.device_loan_logged(buffer, &row);
                let _ = reply.send(Err(why.into()));
                return;
            }
        };
        self.devices.acts.last += 1;
        self.devices.acts.open.push(Acting {
            number: self.devices.acts.last,
            buffer,
            doing,
            text: typing::text_of(&act),
            since: now,
            stage: Stage::Waits,
            reply,
        });
        self.acts_due(now);
    }

    /// What `act` does on the device `buffer` shows, or why it may not.
    fn may_act(
        &mut self,
        buffer: BufferId,
        act: &Act,
        now: Instant,
    ) -> Result<Doing, &'static str> {
        if self.devices.lending.lent_for(buffer) != Some(DeviceLent::Act) {
            return Err(ONLY_LOOK);
        }
        let run = self.acted_run(buffer)?;
        let thing = |on: &On| {
            let kept = self.devices.lending.kept(buffer).ok_or(OLD)?;
            let thing = kept.thing(on, now)?;
            // Another helper than the one that saw it.
            if thing.run == run {
                Ok(thing)
            } else {
                Err(OLD)
            }
        };
        let doing = match act {
            Act::Tap(on) => Doing::Tap(thing(on)?),
            Act::Type { on, .. } => Doing::Type(typing::field(thing(on)?)?),
            Act::Scroll(way, on) => Doing::Scroll(*way, on.as_ref().map(thing).transpose()?),
            Act::Home => Doing::Home,
        };
        (self.devices.lending.takes_act(buffer, now)).map_err(|slow| match slow {
            Slow::Busy => BUSY,
            Slow::TooOften => TOO_OFTEN,
        })?;
        Ok(doing)
    }

    /// The run of the live picture of the device `buffer` shows, if a window shows it and it takes
    /// touches.
    pub(super) fn acted_run(&self, buffer: BufferId) -> Result<u64, &'static str> {
        let shown = (self.devices.shown.iter()).find(|shown| shown.buffer == buffer);
        let seen = self.device_seen(buffer).0 && !self.watch.out_of_sight();
        let shown = shown.filter(|_| seen).ok_or(NOT_SHOWN)?;
        shown.touchable().ok_or(match shown {
            _ if shown.refuses() => NO_TOUCH,
            _ if shown.gets_ready() => NOT_READY,
            _ => NOT_SHOWN,
        })
    }

    /// Whether the person uses the device `buffer` shows.
    fn person_uses(&self, buffer: BufferId, now: Instant) -> bool {
        self.editor.device_with_keys() == Some(buffer)
            || self.editor.device_hinted() == Some(buffer)
            || self.devices.pastes_to(buffer)
            || self.devices.touched_now(buffer, now)
    }

    /// The person touches the device `buffer` shows, or presses its button: an agent's finger comes up
    /// first, and a text ends.
    pub(super) fn person_touches(&mut self, buffer: BufferId) {
        self.devices.acts.touched = Some((buffer, Instant::now()));
        let under_way = (self.devices.acts.open.iter())
            .find(|its| its.buffer == buffer && its.stage.is_under_way())
            .map(|its| (its.number, its.doing));
        if let Some((number, doing)) = under_way {
            self.act_ends(number, Err(doing.cut(CUT_SHORT)));
        }
    }

    /// Does what is due of the acts at `now`, and takes away a frame whose second is over.
    pub(super) fn acts_due(&mut self, now: Instant) {
        let marks = self.devices.acts.marks.len();
        self.devices.acts.marks.retain(|mark| now < mark.until);
        if self.devices.acts.marks.len() != marks {
            self.request_redraw();
        }
        for buffer in self.devices.lending.kept_until(now, Kept::ends) {
            self.devices.leave_kept(buffer);
        }
        let open: Vec<u64> = (self.devices.acts.open.iter())
            .map(|acting| acting.number)
            .collect();
        for number in open {
            self.act_goes_on(number, now);
        }
    }

    fn act_goes_on(&mut self, number: u64, now: Instant) {
        let find = |its: &&Acting| its.number == number;
        let Some(acting) = self.devices.acts.open.iter().find(find) else {
            return;
        };
        let (buffer, doing, since) = (acting.buffer, acting.doing, acting.since);
        if let Stage::Hands(until) = acting.stage {
            // Nothing that happens now takes back what was sent.
            if now >= until {
                self.act_ends(number, Err(UNKNOWN));
            }
            return;
        }
        let under_way = acting.stage.is_under_way();
        let run = match self.acted_run(buffer) {
            Ok(run) => run,
            Err(_) if under_way => return self.act_ends(number, Err(doing.cut(HIDDEN))),
            Err(why) => return self.act_ends(number, Err(why)),
        };
        if doing.thing().is_some_and(|thing| thing.run != run) {
            return self.act_ends(number, Err(OLD));
        }
        let uses = self.person_uses(buffer, now);
        let Devices { acts, live, .. } = &mut self.devices;
        let Some(acting) = acts.open.iter_mut().find(|its| its.number == number) else {
            return;
        };
        match &mut acting.stage {
            Stage::Waits if uses => {
                if now >= since + WAITS {
                    self.act_ends(number, Err(IN_USE));
                }
            }
            Stage::Waits => match doing.thing() {
                Some(thing) => {
                    acting.stage = Stage::Looks(now + LOOKS);
                    self.look_before(number, buffer, thing);
                }
                None => self.act_now(number, now),
            },
            Stage::Looks(until) if now >= *until => self.act_ends(number, Err(SILENT)),
            Stage::Looks(_) => {}
            Stage::Scrolls(_) | Stage::Types(_) if uses => {
                self.act_ends(number, Err(doing.cut(CUT_SHORT)));
            }
            Stage::Types(until) if now >= *until => self.act_ends(number, Err(typing::PARTLY)),
            Stage::Types(_) | Stage::Hands(_) => {}
            Stage::Scrolls(scroll) => {
                scroll.goes_on(now, &mut |sent| live.touch(sent));
                if scroll.is_over() {
                    self.asks_handed(number, run, now);
                }
            }
        }
    }

    /// Has the helper look at `thing` for the act of this number.
    fn look_before(&self, number: u64, buffer: BufferId, thing: Thing) {
        let at = thing.at;
        let does = Does::Look { number, at };
        (self.devices).ask_kept(buffer, (thing.run, thing.look), does);
    }

    /// The helper looked at the element of the act of this number.
    pub(super) fn act_looked(&mut self, number: u64, there: Option<bool>, now: Instant) {
        let Some(acting) = (self.devices.acts.open.iter_mut())
            .find(|its| its.number == number && matches!(its.stage, Stage::Looks(_)))
        else {
            return;
        };
        // Either way it goes on from here: the person may have begun to use the device, and then it
        // waits and the helper looks once more.
        acting.stage = Stage::Waits;
        let buffer = acting.buffer;
        match there {
            None => self.act_ends(number, Err(SILENT)),
            Some(false) => self.act_ends(number, Err(MOVED)),
            Some(true) => match self.acted_run(buffer) {
                Err(why) => self.act_ends(number, Err(why)),
                Ok(_) if self.person_uses(buffer, now) => {}
                Ok(_) => self.act_now(number, now),
            },
        }
    }

    /// All of the act of this number was sent to the picture of this `run`: it is done once the helper says
    /// that this went on to the device.
    fn asks_handed(&mut self, number: u64, run: u64, now: Instant) {
        let Devices {
            acts, live, shown, ..
        } = &mut self.devices;
        let Some(acting) = acts.open.iter_mut().find(|its| its.number == number) else {
            return;
        };
        acting.stage = Stage::Hands(now + HANDS);
        if let Some(shown) = shown.iter().find(|its| its.buffer == acting.buffer) {
            live.ask_handed(shown.id.clone(), run, number);
        }
    }

    /// The helper said whether the act of this number went `on` to the device, or ended before it did.
    pub(super) fn act_handed(&mut self, number: u64, on: bool) {
        let waits = |its: &Acting| its.number == number && matches!(its.stage, Stage::Hands(_));
        if self.devices.acts.open.iter().any(waits) {
            self.act_ends(number, if on { Ok(()) } else { Err(UNKNOWN) });
        }
    }

    /// Does the act of this number, which nothing holds back any more.
    fn act_now(&mut self, number: u64, now: Instant) {
        let Some((buffer, doing)) = (self.devices.acts.open.iter())
            .find(|its| its.number == number)
            .map(|its| (its.buffer, its.doing))
        else {
            return;
        };
        let target = self.acted_run(buffer).ok().and_then(|run| {
            let shown = self.devices.shown.iter().find(|its| its.buffer == buffer)?;
            Some(Target {
                id: shown.id.clone(),
                run,
                shape: shown.shape(),
                buffer,
                window: self.editor.tiled().0.id(),
            })
        });
        let Some(target) = target else {
            return self.act_ends(number, Err(NOT_SHOWN));
        };
        let run = target.run;
        self.devices.acts.marks.retain(|mark| mark.buffer != buffer);
        self.devices.acts.marks.push(Mark {
            buffer,
            place: doing.thing().map(|thing| thing.place),
            until: now + SHOWS,
        });
        self.request_redraw();
        let live = &self.devices.live;
        match doing {
            Doing::Home => live.press(target.id, target.run, Button::Home),
            Doing::Tap(thing) | Doing::Type(thing) => {
                for finger in [Finger::Down, Finger::Up] {
                    live.touch(Sent {
                        id: target.id.clone(),
                        run: target.run,
                        finger,
                        at: thing.place.middle(),
                    });
                }
                if let Doing::Type(_) = doing {
                    return self.types_into(number, thing, now);
                }
            }
            Doing::Scroll(way, thing) => {
                let place = thing.map(|thing| thing.place);
                let begun = Scroll::begins(target, (way, place), now, &mut |sent| live.touch(sent));
                let Some(scroll) = begun else {
                    self.devices.acts.marks.retain(|mark| mark.buffer != buffer);
                    return self.act_ends(number, Err(TOO_SMALL));
                };
                let mut open = self.devices.acts.open.iter_mut();
                if let Some(acting) = open.find(|its| its.number == number) {
                    acting.stage = Stage::Scrolls(Box::new(scroll));
                }
                return;
            }
        }
        self.asks_handed(number, run, now);
    }

    /// The act of this number is over: its finger comes up, it is logged and answered.
    fn act_ends(&mut self, number: u64, how: Result<(), &'static str>) {
        let open = &mut self.devices.acts.open;
        let Some(at) = open.iter().position(|its| its.number == number) else {
            return;
        };
        let mut acting = open.remove(at);
        match &mut acting.stage {
            Stage::Scrolls(scroll) => {
                let live = &self.devices.live;
                scroll.lifts(&mut |sent| live.touch(sent));
            }
            Stage::Types(_) => self.typing_ends(acting.buffer, acting.doing),
            Stage::Waits | Stage::Looks(_) | Stage::Hands(_) => {}
        }
        self.devices.lending.act_over(acting.buffer);
        let (row, answer) = match how {
            Ok(()) => {
                let done = acting.doing.done();
                (done.clone(), Ok(json!({ "done": done })))
            }
            Err(why) => {
                let act = acting.doing.said(["tap", "type", "scroll", "home"]);
                let how = if why == UNKNOWN {
                    "not known"
                } else {
                    "refused"
                };
                (format!("{how}: {act}: {why}"), Err(why.to_owned()))
            }
        };
        self.device_loan_logged(acting.buffer, &row);
        let _ = acting.reply.send(answer);
    }

    /// The acts on the device `buffer` shows end for `why`.
    fn ends_acts(&mut self, buffer: BufferId, why: &'static str) {
        let open: Vec<u64> = (self.devices.acts.open.iter())
            .filter(|acting| acting.buffer == buffer)
            .map(|acting| acting.number)
            .collect();
        for number in open {
            self.act_ends(number, Err(why));
        }
    }

    /// The loan of the device `buffer` shows ends: so does an act, and nothing of a look is kept.
    pub(super) fn end_device_acts(&mut self, buffer: BufferId) {
        self.ends_acts(buffer, ENDED);
        self.devices.leave_kept(buffer);
    }
}

#[cfg(test)]
mod tests;
