//! What a worker told its orchestrator, in the wakes: whether it wrote to it with `SendMessage` (ADR 0302), and the reports
//! that turns left (ADR 0352, section 6). An end tells of a new one with it, and one that the person's own interrupt ended
//! lists it for the next wake.
//!
//! Must not depend on: key presses or how a frame is drawn, or a report's words: only its number is told.

use super::{Ending, State};
use crate::app::App;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Hosted;
use crate::sessions::wake::Rule;
use crate::sessions::worker::SessionKey;

impl App {
    /// Whether one of `sent_to`, the names that `worker` wrote to with `SendMessage`, is its orchestrator's. `None` where that
    /// is not known, or where no `SendMessage` could reach one: a wake says nothing of it then.
    pub(super) fn wrote_to_orchestrator(
        &self,
        at: usize,
        worker: &Hosted,
        sent_to: Option<&[String]>,
    ) -> Option<bool> {
        let sent = sent_to?;
        let names = self.orchestrator_names(at, worker);
        (!names.is_empty()).then(|| sent.iter().any(|to| names.contains(to)))
    }

    /// The names a worker's `SendMessage` reaches its orchestrator by: the space `at`'s current
    /// orchestrator's and the one that started `worker`'s, as Claude Code knows them.
    fn orchestrator_names(&self, at: usize, worker: &Hosted) -> Vec<String> {
        let current = (self.watch.spaces().stored(at)).and_then(|s| s.orchestrator.clone());
        let table = self.hosting.table();
        [current.as_ref(), worker.parent.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|id| table.iter().find(|session| session.id == *id))
            .filter(|session| session.driver == Driver::Claude)
            .map(|session| self.messaging_name(session))
            .collect()
    }

    /// The native turns that the person ended since the last look: a report each left is listed.
    pub(super) fn list_reports_of_ended(&mut self) {
        let ended: Vec<SessionKey> = (self.hosting.natives.map.iter_mut())
            .filter_map(|(key, native)| std::mem::take(&mut native.turn.persons).then_some(*key))
            .collect();
        for key in ended {
            self.list_report(key);
        }
    }

    /// The person ended session `key`'s turn: a new report it left goes with the next wake, and wakes no one.
    pub(super) fn list_report(&mut self, key: SessionKey) {
        let Some(worker) = self.hosting.table().get(key) else {
            return;
        };
        let Some(number) = self.hosting.new_report(&worker.id) else {
            return;
        };
        let Some((at, space)) = self.wake_space_of(worker) else {
            return;
        };
        let rule = self.wake_rule_of(worker);
        if self.configuration.wake_rule().is_none()
            || self.orchestrator_wakes_off(at)
            || rule == Rule::None
        {
            return;
        }
        let id = worker.id.clone();
        let ending = Ending {
            worker: id.clone(),
            name: worker.name.clone(),
            state: State::TurnEnded,
            took: None,
            cost_usd: None,
            reported: None,
            report: Some(number),
        };
        let wakes = (self.hosting.natives.waking.spaces.entry(space)).or_default();
        wakes.listed(ending);
        if wakes.tells(&id, number) {
            self.hosting.report_told(&id);
        }
        self.draw_wake(at);
    }

    /// Whether a report of a worker that `starter` starts now, with the rule `rule` if given, wakes it.
    pub(in crate::app) fn report_wakes_starter(
        &self,
        starter: &Hosted,
        rule: Option<Rule>,
    ) -> bool {
        let rule = rule.unwrap_or_else(|| self.configuration.default_wake_rule());
        rule.wakes_on_a_report() && self.takes_wakes(starter)
    }

    /// Whether a report of session `key` wakes its orchestrator as its turn ends, as things are now.
    pub(in crate::app) fn report_wakes(&self, key: SessionKey) -> bool {
        (self.hosting.table().get(key)).is_some_and(|worker| {
            self.wake_space_of(worker).is_some_and(|(at, _)| {
                self.configuration.wake_rule().is_some()
                    && !self.orchestrator_wakes_off(at)
                    && self.wake_rule_of(worker).wakes_on_a_report()
            })
        })
    }
}
