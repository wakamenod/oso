//! Lending a device to an agent (ADR 0357, steps 7 and 8) on the UI thread: `a` asks whom and whether, `y`
//! makes a loan to look and `A` one to act as well, and the loan ends with its device, its buffer or its agent.
//!
//! Must not depend on: a helper, a file or what a device shows; what an agent may do with a loan is the
//! channel's.
//!
//! - A loan is of one device to one connection, which has one device at a time. Whom the person can lend
//!   to is `agent::borrowers`' to say, as for a page (ADR 0206, B6c).
//! - The question names the agent and the device, cleaned, and is not asked if the window would cut it.
//!   It drops keys in its first moments, and what it says is looked at again at the answer.
//! - A loan does not grow: one to look becomes one to act only by its end and another.
//! - Each loan and its end is a row in `*Device log*`, with nothing of what the device shows.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::DeviceLent;
use oso_core::minibuffer::PromptId;

use super::act::Kept;
use super::shown::State;
use super::which::Device;
use super::{App, Devices};
use crate::app::agent::borrowers::{Borrower, not_connected};
use crate::app::input;
use crate::app::one_line::one_line;
use crate::channel::Connection;
use crate::channel::picture::{Pace, Slow};
use crate::commands::device::{LEND_ANSWER, LEND_ANSWERS, LEND_PROMPT, LEND_YES};
use crate::sessions::identity::SessionId;

/// Said as the question has no room for all it says.
const TOO_NARROW: &str =
    "The window is too narrow to ask the whole question: nothing was lent; widen it and lend again";
/// What is said beside it of a device that oso turned on, which stays on (the author, 2026-12-31).
const STILL_ON: &str = ". It is still on: k in its window shuts it down";
/// Why a loan ended that the person ended.
const BY_PERSON: &str = "you ended it";

/// The loans there are, and the one the person is being asked about.
#[derive(Default)]
pub(super) struct Lending {
    loans: Vec<Loan>,
    asked: Option<Asked>,
}

/// A device's loan to an agent.
#[derive(Debug)]
struct Loan {
    buffer: BufferId,
    /// The device's name, which outlives its buffer.
    device: String,
    /// The agent's name, which outlives its connection.
    agent: String,
    connection: Connection,
    /// Its looks: one at a time, and at most two a second, as pictures of oso's window.
    looks: Pace,
    lent: DeviceLent,
    /// Its acts, at the same pace.
    acts: Pace,
    /// The elements of its last look, if it may act on them.
    kept: Option<Kept>,
    /// The session that asked for it, if that was not in front then: the device is where the session is.
    elsewhere: Option<SessionId>,
}

/// What the person is being asked.
#[derive(Debug)]
enum Asked {
    /// Whom to lend the device `buffer` shows to: one of these rows.
    Whom {
        buffer: BufferId,
        rows: Vec<Borrower>,
    },
    /// Whether to make `loan`, since `at`.
    Whether {
        loan: Box<Loan>,
        prompt: PromptId,
        at: Instant,
    },
}

impl Loan {
    /// One to look, of the device `buffer` shows, called `device`, to the agent `name` of `connection`.
    fn new(buffer: BufferId, device: String, (agent, connection): (String, Connection)) -> Self {
        Self {
            buffer,
            device,
            agent,
            connection,
            looks: Pace::default(),
            lent: DeviceLent::Look,
            acts: Pace::default(),
            kept: None,
            elsewhere: None,
        }
    }

    fn row(&self, time: &str, what: &str) -> String {
        format!("{time}  {}  {}  {what}", self.agent, self.device)
    }
}

impl Lending {
    fn of_buffer(&self, buffer: BufferId) -> Option<&Loan> {
        self.loans.iter().find(|loan| loan.buffer == buffer)
    }

    fn of_agent(&self, connection: Connection) -> Option<&Loan> {
        (self.loans.iter()).find(|loan| loan.connection == connection)
    }

    /// What `connection` is told if it has a device already.
    pub(super) fn has_one(&self, connection: Connection) -> Option<String> {
        let device = &self.of_agent(connection)?.device;
        Some(format!(
            "You have {device} already, and one device at a time"
        ))
    }

    /// The buffer of the device `connection` has.
    pub(super) fn lent_to(&self, connection: Connection) -> Option<BufferId> {
        self.of_agent(connection).map(|loan| loan.buffer)
    }

    /// Notes that a look at the device `buffer` shows begins, or says why none may yet.
    pub(super) fn takes_look(
        &mut self,
        buffer: BufferId,
        now: Instant,
    ) -> Result<(), &'static str> {
        (self.loans.iter_mut().find(|loan| loan.buffer == buffer))
            .map_or(Ok(()), |loan| loan.looks.start(now))
    }

    /// What the device `buffer` shows is lent for.
    pub(super) fn lent_for(&self, buffer: BufferId) -> Option<DeviceLent> {
        self.of_buffer(buffer).map(|loan| loan.lent)
    }

    /// Notes that an act on the device `buffer` shows begins, or says why none may yet.
    pub(super) fn takes_act(&mut self, buffer: BufferId, now: Instant) -> Result<(), Slow> {
        (self.loans.iter_mut().find(|loan| loan.buffer == buffer))
            .map_or(Ok(()), |loan| loan.acts.begin(now))
    }

    /// That act is over, however it went.
    pub(super) fn act_over(&mut self, buffer: BufferId) {
        if let Some(loan) = self.loans.iter_mut().find(|loan| loan.buffer == buffer) {
            loan.acts.ended();
        }
    }

    /// The agent the device `buffer` shows is lent to may act on what it saw.
    pub(super) fn keeps(&mut self, buffer: BufferId, kept: Kept) {
        if let Some(loan) = self.loans.iter_mut().find(|loan| loan.buffer == buffer) {
            loan.kept = Some(kept);
        }
    }

    pub(super) fn kept(&self, buffer: BufferId) -> Option<&Kept> {
        self.of_buffer(buffer)?.kept.as_ref()
    }

    pub(super) fn take_kept(&mut self, buffer: BufferId) -> Option<Kept> {
        (self.loans.iter_mut())
            .find(|loan| loan.buffer == buffer)?
            .kept
            .take()
    }

    /// The helper types into an element of the last look, until then at the latest, or no more.
    pub(super) fn types(&mut self, buffer: BufferId, until: Option<Instant>) {
        let loan = self.loans.iter_mut().find(|loan| loan.buffer == buffer);
        if let Some(kept) = loan.and_then(|loan| loan.kept.as_mut()) {
            kept.types(until);
        }
    }

    /// The devices whose last look counts no more at `now`.
    pub(super) fn kept_until(&self, now: Instant, ends: fn(&Kept) -> Instant) -> Vec<BufferId> {
        (self.loans.iter())
            .filter(|loan| loan.kept.as_ref().is_some_and(|kept| now >= ends(kept)))
            .map(|loan| loan.buffer)
            .collect()
    }

    /// When the first of the last looks counts no more.
    pub(super) fn wakes(&self) -> Option<Instant> {
        (self.loans.iter())
            .filter_map(|loan| loan.kept.as_ref().map(Kept::ends))
            .min()
    }

    /// That look is over, however it went.
    pub(super) fn look_over(&mut self, buffer: BufferId) {
        if let Some(loan) = self.loans.iter_mut().find(|loan| loan.buffer == buffer) {
            loan.looks.ended();
        }
    }

    /// The question's prompt, and when it opened.
    fn question(&self) -> Option<(PromptId, Instant)> {
        match &self.asked {
            Some(Asked::Whether { prompt, at, .. }) => Some((*prompt, *at)),
            _ => None,
        }
    }
}

impl App {
    /// `a`: ends the loan of the device `buffer` shows, or asks whom to lend it to and whether to.
    pub(super) fn lend_device(&mut self, buffer: BufferId) {
        if self.end_device_loan(buffer, BY_PERSON) {
            return;
        }
        if let Err(why) = self.lendable(buffer) {
            return self.editor.echo(why);
        }
        let rows = self.borrowers();
        match rows.as_slice() {
            [] => (self.editor).echo("No agent is connected: agent-channel-start lets one connect"),
            [one] => self.lend_device_to(buffer, one),
            _ => {
                self.choose_borrower(LEND_PROMPT, LEND_ANSWER, &rows);
                self.devices.lending.asked = Some(Asked::Whom { buffer, rows });
            }
        }
    }

    /// `device-lend-end`: ends the loan of the device `buffer` shows.
    pub(super) fn stop_lending_device(&mut self, buffer: BufferId) {
        if !self.end_device_loan(buffer, BY_PERSON) {
            self.editor.echo("This device is not lent");
        }
    }

    /// The person chose the agent `row` names.
    pub(super) fn device_borrower_chosen(&mut self, row: &str) {
        match self.devices.lending.asked.take() {
            Some(Asked::Whom { buffer, rows }) => {
                match rows.iter().find(|chosen| chosen.name == row) {
                    Some(chosen) => self.lend_device_to(buffer, chosen),
                    None => {
                        (self.editor).echo("No agent connected has that name: nothing was lent")
                    }
                }
            }
            asked => {
                self.devices.lending.asked = asked;
                (self.editor).echo("Nothing is being lent: device-lend lends the device shown");
            }
        }
    }

    /// The name and the system of the device `buffer` shows, and whether it is an Android one, if it can be
    /// lent now, or why not.
    fn lendable(&self, buffer: BufferId) -> Result<(String, String, bool), String> {
        let shown = (self.devices.shown.iter())
            .find(|shown| shown.buffer == buffer)
            .ok_or("There is no such device any more")?;
        if !shown.is_live() {
            return Err(format!("{} is not live, so it is not lent", shown.name));
        }
        let android = shown.id.is_emulator();
        Ok((one_line(&shown.name), one_line(&shown.system), android))
    }

    /// Why `connection`, called `name`, is lent no other device, if it has one.
    fn has_device(&self, connection: Connection, name: &str) -> Option<String> {
        let device = &self.devices.lending.of_agent(connection)?.device;
        Some(format!(
            "Nothing was lent: {name} has {device}, and one device at a time"
        ))
    }

    /// Asks whether to lend the device `buffer` shows to `borrower`, or says why it cannot be.
    fn lend_device_to(&mut self, buffer: BufferId, borrower: &Borrower) {
        let name = &borrower.name;
        let (device, system, android) = match self.lendable(buffer) {
            Ok(called) => called,
            Err(why) => return self.editor.echo(why),
        };
        let Some(connection) = self.borrower_connection(borrower) else {
            return (self.editor).echo(not_connected(name, "call oso's device_look"));
        };
        if let Some(why) = self.has_device(connection, name) {
            return self.editor.echo(why);
        }
        let question = question((&device, &system), android, name);
        // Cut, it could hide the agent or what that sees.
        if !self.editor.keyed_question_fits(&question, LEND_ANSWERS) {
            return self.editor.echo(TOO_NARROW);
        }
        match self.editor.ask_keyed(question, LEND_YES, LEND_ANSWERS) {
            Ok(prompt) => {
                let loan = Loan::new(buffer, device, (name.clone(), connection));
                self.devices.lending.asked = Some(Asked::Whether {
                    loan: Box::new(loan),
                    prompt,
                    at: Instant::now(),
                });
            }
            Err(why) => self.editor.echo(why.to_string()),
        }
    }

    /// The person said yes: the device is lent for what they chose, if it is still live and its agent
    /// connected.
    pub(super) fn device_lend_confirmed(&mut self, lent: DeviceLent) {
        let Some(Asked::Whether { loan, .. }) = self.devices.lending.asked.take() else {
            return self.editor.echo("Nothing was asked: device-lend asks");
        };
        if !self.agent_connected(loan.connection) {
            return (self.editor).echo(format!("Nothing was lent: {} left", loan.agent));
        }
        if let Err(why) = self.lendable(loan.buffer) {
            return self.editor.echo(why);
        }
        let has_loan = self.devices.lending.of_buffer(loan.buffer).is_some();
        if has_loan || self.has_device(loan.connection, &loan.agent).is_some() {
            return self.editor.echo("Nothing was lent: it is lent already");
        }
        let connection = loan.connection;
        self.lend_now(*loan, lent);
        self.device_lent_by_hand(connection);
    }

    /// Lends the device `buffer` shows, which is `device`, to the agent `to` for `lent`, as the person
    /// answered its ask (ADR 0382). The caller looked whether it is free, and the agent without one.
    pub(super) fn make_device_loan(
        &mut self,
        buffer: BufferId,
        device: &Device,
        to: (String, Connection),
        (lent, elsewhere): (DeviceLent, Option<SessionId>),
    ) {
        let mut loan = Loan::new(buffer, one_line(&device.name), to);
        loan.elsewhere = elsewhere;
        self.lend_now(loan, lent);
    }

    /// Makes `loan`, for `lent`, and says so.
    fn lend_now(&mut self, mut loan: Loan, lent: DeviceLent) {
        loan.lent = lent;
        let (row, act) = match lent {
            DeviceLent::Look => ("lent", ""),
            DeviceLent::Act => ("lent to act", ", to act on"),
        };
        self.device_logged(&loan, row);
        self.editor.set_device_lent(loan.buffer, Some(lent));
        let (device, agent) = (&loan.device, &loan.agent);
        let place = self.device_elsewhere(loan.buffer, loan.elsewhere.as_ref());
        let said = match place {
            Some(place) => {
                let way = self.way_to_spaces();
                format!("{device} is lent to {agent}{act}, in {place}{way}")
            }
            None => format!("{device} is lent to {agent}{act}: a ends the loan"),
        };
        self.editor.echo(said);
        self.devices.lending.loans.push(loan);
    }

    /// Ends the loan of the device `buffer` shows for `why`, said and logged: whether there was one.
    pub(super) fn end_device_loan(&mut self, buffer: BufferId, why: &str) -> bool {
        if self.devices.lending.of_buffer(buffer).is_none() {
            return false;
        }
        // While its log and what the helper keeps are still known by it.
        self.end_device_acts(buffer);
        let loans = &mut self.devices.lending.loans;
        let Some(at) = loans.iter().position(|loan| loan.buffer == buffer) else {
            return false;
        };
        let loan = loans.remove(at);
        self.end_device_looks(buffer);
        self.editor.set_device_lent(buffer, None);
        self.device_logged(&loan, &format!("the loan ended: {why}"));
        let on = (self.devices.of_buffer(buffer))
            .is_some_and(|shown| shown.turned_on && matches!(shown.state, State::On(_)));
        let still = if on { STILL_ON } else { "" };
        // The person does not see the device then, and may have several places.
        let place = (self.device_elsewhere(buffer, loan.elsewhere.as_ref()))
            .map_or_else(String::new, |place| format!(" in {place}"));
        let said = format!("The loan of {}{place} ended: {why}{still}", loan.device);
        self.editor.echo(said);
        self.request_redraw();
        true
    }

    /// `connection` left, or every one with `None`: its loan ends.
    pub(in crate::app) fn device_borrower_gone(&mut self, connection: Option<Connection>) {
        self.device_asker_gone(connection);
        let lent: Vec<BufferId> = (self.devices.lending.loans.iter())
            .filter(|loan| connection.is_none_or(|gone| gone == loan.connection))
            .map(|loan| loan.buffer)
            .collect();
        for buffer in lent {
            self.end_device_loan(buffer, "its agent left");
        }
    }

    /// Ends the loans of devices that went, and forgets a question that closed with no `y`, or closes
    /// it if the window is now too small for all of it.
    pub(super) fn settle_device_loans(&mut self) {
        for (buffer, why) in self.devices.ended_loans() {
            self.end_device_loan(buffer, why);
        }
        let Some((asked, _)) = self.devices.lending.question() else {
            return;
        };
        if !(self.editor.prompts().iter()).any(|open| open.id() == asked) {
            self.devices.lending.asked = None;
            return;
        }
        let cut = (self.editor.prompt_layout()).is_some_and(|layout| layout.label_cut);
        if cut && self.asks_to_lend(asked) {
            self.devices.lending.asked = None;
            while self.asks_to_lend(asked) {
                self.editor.quit();
            }
            self.editor.echo(TOO_NARROW);
            self.request_redraw();
        }
    }

    /// Whether the question `asked` is the prompt in front.
    fn asks_to_lend(&self, asked: PromptId) -> bool {
        (self.editor.prompt()).is_some_and(|open| open.id() == asked)
    }

    /// Whether a key, as `y`, is dropped as the question to lend a device just opened, or as a held
    /// key's repeat.
    pub(in crate::app) fn device_question_drops(&self, repeat: bool) -> bool {
        (self.devices.lending.question()).is_some_and(|(asked, at)| {
            self.asks_to_lend(asked) && input::drops(at, Instant::now(), repeat)
        })
    }

    /// A row of `*Device log*` for the loan of the device `buffer` shows.
    pub(super) fn device_loan_logged(&mut self, buffer: BufferId, what: &str) {
        let time = self.agent_log_time();
        if let Some(loan) = self.devices.lending.of_buffer(buffer) {
            let row = loan.row(&time, what);
            self.editor.device_log(&row);
        }
    }

    /// A row of `*Device log*`: when, the agent, the device, and what happened.
    fn device_logged(&mut self, loan: &Loan, what: &str) {
        let row = loan.row(&self.agent_log_time(), what);
        self.editor.device_log(&row);
    }
}

impl Devices {
    /// The loans of devices that are shown no more, or are off or gone, and why each ends.
    fn ended_loans(&self) -> Vec<(BufferId, &'static str)> {
        let why = |loan: &Loan| {
            let shown = self.shown.iter().find(|shown| shown.buffer == loan.buffer);
            match shown.map(|shown| &shown.state) {
                None => Some("its buffer was killed"),
                Some(State::Off) => Some("the device is off"),
                Some(State::Gone) => Some("the device is gone"),
                Some(_) => None,
            }
        };
        (self.lending.loans.iter())
            .filter_map(|loan| Some((loan.buffer, why(loan)?)))
            .collect()
    }
}

/// The question whether to lend `device`, of `system`, to the agent called `name`, and for what (the
/// author, 2026-12-30). Of an Android device it promises only what an agent can do there by now (the author,
/// 2027-01-01).
fn question((device, system): (&str, &str), android: bool, name: &str) -> String {
    if android {
        return format!(
            "Lend {device} ({system}) to {name}? Until you end it, it sees all the device shows: accounts \
             signed in there and what you type there, also while its window is not shown. With A it also \
             presses Home, Back and Recents and scrolls there as you, while its window is shown, and oso \
             does not ask before each act."
        );
    }
    format!(
        "Lend {device} ({system}) to {name}? Until you end it, it sees all the device shows: accounts \
         signed in there and what you type there, also while its window is not shown. With A it also \
         taps and types there as you, in password fields too, while its window is shown, and oso does \
         not ask before each act."
    )
}

#[cfg(test)]
mod tests;
