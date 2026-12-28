//! The wakes that wait, over `oso-restart` (ADR 0302, section 8): each space's are given to the
//! state as values, and read back into the new instance's, an end's state from the fixed list.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! A wake that waits does not hold the restart: it is carried (ADR 0281, section 3, as
//! amended). What does not read again is left out.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::carry::wakes::{CarriedEnd, SpaceWakes};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::wake::carried::{Carried, Waiting};
use crate::sessions::wake::{ClockTime, Ending, Failure, State, Wakes};

impl App {
    /// What the restart's state carries of the wakes that wait, and of the last hour's.
    pub(in crate::app) fn wakes_to_carry(&self) -> Vec<SpaceWakes> {
        let now = Instant::now();
        (self.hosting.natives.waking.spaces.iter())
            .map(|(id, wakes)| (id, wakes.carried(now)))
            .filter(|(_, carried)| !carried.is_empty())
            .map(|(id, carried)| to_state(id, carried))
            .collect()
    }

    /// The wakes the instance before carried, before any end of this one's.
    pub(in crate::app) fn wakes_carried(&mut self, spaces: Vec<SpaceWakes>) {
        let now = Instant::now();
        for space in spaces {
            let Some(id) = SpaceId::parse(&space.space) else {
                continue;
            };
            let wakes = Wakes::from_carried(from_state(space), now);
            self.hosting.natives.waking.spaces.insert(id, wakes);
        }
        self.sessions_views_stale();
    }
}

fn to_state(id: &SpaceId, carried: Carried) -> SpaceWakes {
    SpaceWakes {
        space: id.as_str().to_owned(),
        ends: carried.waiting.into_iter().map(end_to_state).collect(),
        more: u64::try_from(carried.more).unwrap_or(u64::MAX),
        more_wakes: carried.more_wakes,
        sent_ago_ms: (carried.sent_ago.iter())
            .map(|ago| u64::try_from(ago.as_millis()).unwrap_or(u64::MAX))
            .collect(),
    }
}

fn end_to_state(waiting: Waiting) -> CarriedEnd {
    let ending = waiting.ending;
    let (state, exit, resets) = match ending.state {
        State::TurnEnded => ("turn_ended", None, None),
        State::Failed(Failure::ProcessEnded(exit)) => ("process_ended", exit, None),
        State::Failed(Failure::ApiError) => ("api_error", None, None),
        State::Failed(Failure::UsageLimit(at)) => {
            ("usage_limit", None, at.map(|at| (at.hour, at.minute)))
        }
    };
    CarriedEnd {
        worker: ending.worker.as_str().to_owned(),
        name: ending.name,
        state: state.to_owned(),
        exit,
        resets,
        took_ms: (ending.took).map(|took| u64::try_from(took.as_millis()).unwrap_or(u64::MAX)),
        cost_usd: (ending.cost_usd).filter(|cost| cost.is_finite() && *cost >= 0.0),
        reported: ending.reported,
        report: ending.report,
        ends: waiting.ends,
        wakes: waiting.wakes,
        barrier: waiting.barrier,
        goes_on: waiting.goes_on,
    }
}

fn from_state(space: SpaceWakes) -> Carried {
    Carried {
        waiting: space.ends.into_iter().filter_map(end_from_state).collect(),
        more: usize::try_from(space.more).unwrap_or(usize::MAX),
        more_wakes: space.more_wakes,
        sent_ago: space
            .sent_ago_ms
            .into_iter()
            .map(Duration::from_millis)
            .collect(),
    }
}

fn end_from_state(end: CarriedEnd) -> Option<Waiting> {
    let state = match end.state.as_str() {
        "turn_ended" => State::TurnEnded,
        "process_ended" => State::Failed(Failure::ProcessEnded(end.exit)),
        "api_error" => State::Failed(Failure::ApiError),
        "usage_limit" => State::Failed(Failure::UsageLimit(
            (end.resets).map(|(hour, minute)| ClockTime { hour, minute }),
        )),
        _ => return None,
    };
    Some(Waiting {
        ending: Ending {
            worker: SessionId::parse(&end.worker)?,
            name: end.name,
            state,
            took: end.took_ms.map(Duration::from_millis),
            cost_usd: end.cost_usd,
            reported: end.reported,
            report: end.report,
        },
        ends: end.ends,
        wakes: end.wakes,
        barrier: end.barrier,
        goes_on: end.goes_on,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{end_from_state, end_to_state};
    use crate::carry::wakes::STATES;
    use crate::sessions::identity::SessionId;
    use crate::sessions::wake::carried::Waiting;
    use crate::sessions::wake::{ClockTime, Ending, Failure, State};

    /// Every state goes to one of the state's names and comes back as it was.
    #[test]
    fn every_state_comes_back() {
        let states = [
            State::TurnEnded,
            State::Failed(Failure::ProcessEnded(Some(2))),
            State::Failed(Failure::ProcessEnded(None)),
            State::Failed(Failure::ApiError),
            State::Failed(Failure::UsageLimit(Some(ClockTime {
                hour: 14,
                minute: 5,
            }))),
            State::Failed(Failure::UsageLimit(None)),
        ];
        for state in states {
            let waiting = Waiting {
                ending: Ending {
                    worker: SessionId::from_random([7; 16]),
                    name: "fix-login".to_owned(),
                    state,
                    took: Some(Duration::from_millis(4_200)),
                    cost_usd: Some(0.31),
                    reported: None,
                    report: Some(3),
                },
                ends: 3,
                wakes: false,
                barrier: false,
                goes_on: true,
            };
            let carried = end_to_state(waiting.clone());
            assert!(STATES.contains(&carried.state.as_str()), "{state:?}");
            assert_eq!(end_from_state(carried), Some(waiting));
        }
    }
}
