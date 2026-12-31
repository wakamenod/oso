//! An agent asks for a device (ADR 0382): `device_ask` on the UI thread. The person gets one question, and
//! their answer shows the device and lends it, asks about another, or refuses.
//!
//! Must not depend on: a helper, a program or what a device shows; a loan is `lending`'s, and the devices'
//! thread lists.
//!
//! - Only a session that oso hosts may ask, by the bridge it was proven with. One ask waits at a time.
//! - Nothing is shown or lent before the person's own key. The devices are listed again after it, and the
//!   agent, the device and its loan looked at again.
//! - No agent is told which devices there are: the question's label is withheld, and `*Device log*` has
//!   the names for the person alone.
//! - The loan begins at the yes, and the agent is answered once the device is on. A boot that fails, takes too
//!   long or is waited for no more ends the loan; the boot itself goes on, as any.
//! - For a session whose place is not in front the device shows there (`away`), and `C-g` in front does not
//!   end the wait for its boot.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, DeviceAnswer, DeviceLent};
use oso_core::minibuffer::PromptId;
use serde_json::{Value, json};

use super::App;
use super::shown::State;
use super::which::{Device, Power};
use super::worker::{Asked as Listed, Job};
use crate::app::one_line::one_line;
use crate::channel::{Connection, Reply, question};
use crate::commands::device_ask::{ANOTHER, ANOTHER_PROMPT, ANSWER, ANSWERS};
use crate::sessions::identity::SessionId;

mod limits;
mod pick;

use limits::{Limits, REFUSED};
use pick::pick;

const HOSTED_ONLY: &str = "device_ask is only for a session oso started. The person can lend you a device with M-x device-lend";
const NO_LIST: &str = "oso could not list the simulators; try again";
const TOO_NARROW: &str =
    "The person's window is too narrow to ask the whole question; try again later";
const CLOSED: &str = "The question was closed before the person answered it";
pub(super) const NO_ROOM: &str =
    "There is no room for the device's window: ask the person to make some";
const WENT: &str = "The device went off or was lent before the person answered: ask again";
const NOT_ON: &str = "It did not turn on";
const LATE: &str =
    "It was not on after 180 s, and the loan ended. It may still come on: ask again in a while";
const STOPPED: &str = "The person stopped waiting for it, and the loan ended. It may still come on";
const ENDED: &str = "The loan ended before the device was on";
/// How long the simulator kept for a package is looked for.
const KEPT_WITHIN: Duration = Duration::from_secs(5);
/// What the agent is told of a loan.
const LENT_AWAY: &str = "Your session is not in front of the person, so they do not see the device yet. Look with device_look; device_act works once they go there. Install and start your app from your own shell, by the udid.";
const LENT: &str = "The person can end the loan at any time. Look with device_look. Install and start your app from your own shell, by the udid.";

/// Who may ask, and the ask under way.
#[derive(Default)]
pub(super) struct Asking {
    limits: Limits,
    /// The ask, and how far it came.
    ask: Option<(Ask, Stage)>,
}

/// An ask that was not answered yet.
struct Ask {
    connection: Connection,
    session: SessionId,
    /// The session's name, as the person gave it.
    name: String,
    reply: Sender<Reply>,
}

enum Stage {
    /// The simulators are listed, to find the one it names, or the one to propose.
    Listing {
        wanted: Option<String>,
        listed: bool,
        kept: Kept,
    },
    /// Its question is to be put once the person is free; `go` where they are at it already.
    Ready { device: Device, go: bool },
    /// The question waits for the person or is open.
    Asked { device: Device, prompt: PromptId },
    /// The person chooses another device in the list `prompt`; `rows` are what it has.
    Choosing {
        device: Device,
        prompt: PromptId,
        rows: Vec<(String, Device)>,
    },
    /// They said yes, and the simulators are listed again.
    Agreed { device: Device, lent: DeviceLent },
    /// It is lent and shown in `buffer`, and its boot is waited for; `stopped` once the person does not.
    Booting {
        device: Device,
        lent: DeviceLent,
        buffer: BufferId,
        stopped: bool,
    },
}

/// The simulator kept for the Flutter package of the session's directory.
enum Kept {
    /// It is looked for since then.
    Sought(Instant),
    Known(Option<String>),
}

impl Asking {
    /// `C-g`: the boots of the devices that these buffers show are waited for no more.
    pub(super) fn stopped(&mut self, seen: &[BufferId]) {
        if let Some((
            _,
            Stage::Booting {
                stopped, buffer, ..
            },
        )) = &mut self.ask
            && seen.contains(buffer)
        {
            *stopped = true;
        }
    }
}

impl Ask {
    fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}

impl App {
    /// `device_ask` of `connection`'s, for the device it names: answered on `reply` once the person has.
    pub(super) fn device_ask(
        &mut self,
        connection: Connection,
        wanted: Option<String>,
        reply: Sender<Reply>,
    ) {
        if let Err(why) = self.start_device_ask(connection, wanted, &reply) {
            let _ = reply.send(Err(why));
        }
    }

    fn start_device_ask(
        &mut self,
        connection: Connection,
        wanted: Option<String>,
        reply: &Sender<Reply>,
    ) -> Result<(), String> {
        let Some((session, name)) = (self.hosting.table().by_connection(connection))
            .map(|session| (session.id.clone(), session.name.clone()))
        else {
            self.agent_log("device_ask: refused, from no session of oso's");
            return Err(HOSTED_ONLY.into());
        };
        self.agent_log(&format!("device_ask: from {}", one_line(&name)));
        self.admit_device_ask(&session)?;
        self.devices
            .asking
            .limits
            .admits(&session, Instant::now())?;
        if let Some(why) = self.devices.lending.has_one(connection) {
            return Err(why);
        }
        if self.send_device(Job::List(Listed::Simulators)).is_none() {
            return Err(NO_LIST.into());
        }
        let ask = Ask {
            connection,
            session,
            name,
            reply: reply.clone(),
        };
        let kept = match wanted {
            Some(_) => Kept::Known(None),
            None => self.seek_kept(connection),
        };
        let listing = Stage::Listing {
            wanted,
            listed: false,
            kept,
        };
        self.devices.asking.ask = Some((ask, listing));
        Ok(())
    }

    /// Has the simulator looked for that is kept for the package of `connection`'s session.
    fn seek_kept(&mut self, connection: Connection) -> Kept {
        let place = self.trusted_place_of(connection);
        if place.is_some_and(|(from, root)| self.find_asked_simulator(&from, root)) {
            self.wake_after(KEPT_WITHIN);
            Kept::Sought(Instant::now())
        } else {
            Kept::Known(None)
        }
    }

    /// The simulator of this ID is kept for the package, or none.
    pub(in crate::app) fn device_ask_kept(&mut self, id: Option<String>) {
        if let Some((_, Stage::Listing { kept, .. })) = &mut self.devices.asking.ask {
            *kept = Kept::Known(id);
            self.find_asked_device();
        }
    }

    /// Finds the device that was asked for, once all is known that it needs: its question comes next.
    fn find_asked_device(&mut self) {
        let found = match &self.devices.asking.ask {
            Some((
                _,
                Stage::Listing {
                    wanted,
                    listed: true,
                    kept: Kept::Known(kept),
                },
            )) => {
                let shown = self.simulator_in_pane().map(|shown| shown.id);
                let proposed: Vec<String> = shown.into_iter().chain(kept.clone()).collect();
                pick(wanted.as_deref(), &self.free_simulators(), &proposed)
            }
            _ => return,
        };
        let Some((ask, _)) = self.devices.asking.ask.take() else {
            return;
        };
        match found {
            Ok(device) => {
                self.devices.asking.ask = Some((ask, Stage::Ready { device, go: false }));
            }
            Err(why) => ask.answer(Err(why.into())),
        }
    }

    /// Whether an agent's ask for a device is under way: another question of an agent's waits for it.
    pub(in crate::app) fn device_ask_waits(&self) -> bool {
        self.devices.asking.ask.is_some()
    }

    /// The simulators that are lent to nobody.
    fn free_simulators(&self) -> Vec<Device> {
        let devices = &self.devices;
        let lent = |device: &Device| {
            (devices.shown.iter()).any(|shown| {
                shown.id == device.id && devices.lending.lent_for(shown.buffer).is_some()
            })
        };
        (devices.known.iter())
            .filter(|device| !device.id.is_emulator() && !lent(device))
            .cloned()
            .collect()
    }

    /// The simulators were listed, or were not if not `came`: finds the one that was asked for, or carries
    /// the yes out.
    pub(super) fn device_ask_listed(&mut self, came: bool) {
        let Some((ask, stage)) = self.devices.asking.ask.take() else {
            return;
        };
        let stage = match stage {
            Stage::Listing { .. } | Stage::Agreed { .. } if !came => {
                return ask.answer(Err(NO_LIST.into()));
            }
            Stage::Listing { wanted, kept, .. } => Stage::Listing {
                wanted,
                listed: true,
                kept,
            },
            Stage::Agreed { device, lent } => match self.lend_asked(&ask, &device, lent) {
                Ok((buffer, true)) => {
                    let lent = self.asked_and_lent(&device, buffer, lent);
                    return ask.answer(Ok(lent));
                }
                Ok((buffer, false)) => Stage::Booting {
                    device,
                    lent,
                    buffer,
                    stopped: false,
                },
                Err(why) => {
                    self.device_ask_logged(&ask.name, &device, &format!("not lent: {why}"));
                    let said = format!("Nothing was lent to {}: {why}", one_line(&ask.name));
                    self.editor.echo(said);
                    return ask.answer(Err(why));
                }
            },
            stage => stage,
        };
        self.devices.asking.ask = Some((ask, stage));
        self.find_asked_device();
    }

    /// Shows `device`, turning it on if it is off, and lends it for `lent`, if all is as it was asked: its
    /// buffer, and whether it is on already.
    fn lend_asked(
        &mut self,
        ask: &Ask,
        device: &Device,
        lent: DeviceLent,
    ) -> Result<(BufferId, bool), String> {
        let free = self.free_simulators();
        // One the question said is on is not turned on by a yes to that.
        let as_asked = |now: &Device| now.power == Power::On || device.power != Power::On;
        let Some(device) = (free.iter())
            .find(|now| now.id == device.id && as_asked(now))
            .cloned()
        else {
            return Err(WENT.into());
        };
        if !self.agent_connected(ask.connection) {
            return Err("it left".into());
        }
        if let Some(why) = self.devices.lending.has_one(ask.connection) {
            return Err(why);
        }
        let away = self.session_space_away(ask.connection);
        let away = away.map(|(_, own)| (ask.connection, own));
        self.open_device_at(&device, away)?;
        let (buffer, on) = (self.devices.of_id(&device.id))
            .and_then(|shown| match shown.state {
                State::On(_) => Some((shown.buffer, true)),
                _ => shown.boot.is_some().then_some((shown.buffer, false)),
            })
            .ok_or(NOT_ON)?;
        self.make_device_loan(
            buffer,
            &device,
            (question::session(&one_line(&ask.name)), ask.connection),
            (lent, away.map(|_| ask.session.clone())),
        );
        Ok((buffer, on))
    }

    /// What the agent is told of `device`, which is on, shown in `buffer` and lent for `lent`.
    fn asked_and_lent(&mut self, device: &Device, buffer: BufferId, lent: DeviceLent) -> Value {
        let shown = self.device_seen(buffer).0;
        json!({
            "device": one_line(&device.name),
            "system": one_line(&device.system),
            "udid": device.id.text(),
            "lent": match lent { DeviceLent::Look => "look", DeviceLent::Act => "act" },
            "turned_on": (self.devices.of_buffer(buffer)).is_some_and(|shown| shown.turned_on),
            "shown": shown,
            "note": if shown { LENT } else { LENT_AWAY },
        })
    }

    /// The device `buffer` shows is lent to `connection` and was turned on for it: whether it is on, or why
    /// it is lent no more; `None` while its boot goes on.
    fn asked_boot(
        &mut self,
        (connection, buffer): (Connection, BufferId),
        stopped: bool,
    ) -> Option<Result<(), &'static str>> {
        if self.devices.lending.lent_to(connection) != Some(buffer) {
            return Some(Err(ENDED));
        }
        let (ends, why) = match boot_ended(&self.devices.of_buffer(buffer)?.state, stopped)? {
            Ok(()) => return Some(Ok(())),
            Err(ended) => ended,
        };
        self.end_device_loan(buffer, ends);
        Some(Err(why))
    }

    /// The person's key at the question.
    pub(super) fn device_ask_answered(&mut self, answer: DeviceAnswer) {
        let Some((ask, stage)) = self.devices.asking.ask.take() else {
            return self.editor.echo("Nothing is asked: the agent left");
        };
        let Stage::Asked { device, .. } = stage else {
            self.devices.asking.ask = Some((ask, stage));
            return self.editor.echo("Nothing is asked: device_ask asks");
        };
        let stage = match answer {
            DeviceAnswer::Lend(lent) => {
                self.device_ask_logged(&ask.name, &device, "asked for: you said yes");
                if self.send_device(Job::List(Listed::Simulators)).is_none() {
                    return ask.answer(Err(NO_LIST.into()));
                }
                Stage::Agreed { device, lent }
            }
            DeviceAnswer::Another => self.choose_another_device(device),
            DeviceAnswer::Refuse => {
                self.device_ask_logged(&ask.name, &device, "asked for: you refused");
                self.agent_log("device_ask: refused");
                self.devices.asking.limits.refuse(ask.session.clone());
                return ask.answer(Err(REFUSED.into()));
            }
        };
        self.devices.asking.ask = Some((ask, stage));
    }

    /// Opens the list of the simulators that are free, in place of the question about `device`.
    fn choose_another_device(&mut self, device: Device) -> Stage {
        let free = self.free_simulators();
        let rows: Vec<(String, Device)> =
            super::choose::rows(&free).into_iter().zip(free).collect();
        let items: Arc<[Candidate]> = (rows.iter())
            .map(|(row, device)| {
                Candidate::new(row.as_str(), "", super::choose::note(device).as_str())
            })
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let opened = (self.dispatcher).read_for_host(&mut self.editor, ANOTHER, |editor| {
            editor.open_completion_as(ANOTHER_PROMPT, "", items, style)
        });
        match opened {
            Some(prompt) => Stage::Choosing {
                device,
                prompt,
                rows,
            },
            None => Stage::Ready { device, go: true },
        }
    }

    /// The person chose the device of `row` in that list.
    pub(super) fn device_ask_about(&mut self, row: &str) {
        let Some((_, stage)) = &mut self.devices.asking.ask else {
            return self.editor.echo("Nothing is asked: the agent left");
        };
        let Stage::Choosing { device, rows, .. } = stage else {
            return self.editor.echo("Nothing is asked: device_ask asks");
        };
        let chosen = rows.iter().find(|(of, _)| of == row);
        let device = chosen.map_or(&*device, |(_, device)| device).clone();
        *stage = Stage::Ready { device, go: true };
    }

    /// After each event: puts the question once the person is free, and sees one that closed with no answer
    /// or that no longer shows whole.
    pub(super) fn settle_device_ask(&mut self) {
        let Some((ask, stage)) = &mut self.devices.asking.ask else {
            return;
        };
        match stage {
            Stage::Listing {
                kept: Kept::Sought(since),
                ..
            } if since.elapsed() >= KEPT_WITHIN => self.device_ask_kept(None),
            Stage::Booting {
                buffer, stopped, ..
            } => {
                let (of, stopped) = ((ask.connection, *buffer), *stopped);
                let Some(on) = self.asked_boot(of, stopped) else {
                    return;
                };
                if let Some((ask, Stage::Booting { device, lent, .. })) =
                    self.devices.asking.ask.take()
                {
                    let lent = on.map(|()| self.asked_and_lent(&device, of.1, lent));
                    ask.answer(lent.map_err(str::to_owned));
                }
            }
            Stage::Choosing { device, prompt, .. }
                if !self
                    .editor
                    .prompts()
                    .iter()
                    .any(|open| open.id() == *prompt) =>
            {
                let device = device.clone();
                *stage = Stage::Ready { device, go: true };
                self.put_device_question();
            }
            Stage::Ready { .. } => self.put_device_question(),
            Stage::Asked { prompt, .. } => {
                let prompt = *prompt;
                let why = if !self.editor_asks(prompt) {
                    CLOSED
                } else if (self.editor.prompt()).is_some_and(|open| open.id() == prompt)
                    && (self.editor.prompt_layout()).is_some_and(|layout| layout.label_cut)
                {
                    self.close_question(prompt);
                    TOO_NARROW
                } else {
                    return;
                };
                if let Some((ask, _)) = self.devices.asking.ask.take() {
                    self.request_redraw();
                    ask.answer(Err(why.into()));
                }
            }
            _ => {}
        }
    }

    fn put_device_question(&mut self) {
        if !self.agent_question_may_open() {
            return;
        }
        let Some((ask, stage)) = self.devices.asking.ask.take() else {
            return;
        };
        let Stage::Ready { device, go } = stage else {
            self.devices.asking.ask = Some((ask, stage));
            return;
        };
        let name = one_line(&ask.name);
        let called = question::session(&name);
        let asks = pick::question(
            called.strip_prefix("session ").unwrap_or(&called),
            (&one_line(&device.name), &one_line(&device.system)),
            device.power,
        );
        // Cut, it could hide what a yes lets the agent see.
        if !self.editor.agent_keyed_question_fits(&asks, ANSWERS) {
            self.agent_log("device_ask: not asked, as its question would not show whole");
            // Else only the agent would know, and the person could make room.
            let said = format!(
                "{called} asks for a device, but this window is too small for the whole question"
            );
            self.editor.echo(said);
            return ask.answer(Err(TOO_NARROW.into()));
        }
        let prompt = match self.editor.ask_for_agent_keyed(asks, ANSWER, ANSWERS) {
            Ok(prompt) => prompt,
            Err(why) => return ask.answer(Err(why.to_string())),
        };
        self.editor.name_prompt_agent(prompt, &name);
        // After `d` it names a device that the person chose.
        self.editor.withhold_prompt_label_from_agents(prompt);
        self.note_agent_question(prompt, ask.connection);
        if go {
            // The person is at it: they pressed `d`.
            let _ = self.editor.go_to_waiting_prompt(prompt);
        } else {
            (self.devices.asking.limits).asked(&ask.session, Instant::now());
        }
        self.device_ask_logged(&ask.name, &device, "asked for");
        self.devices.asking.ask = Some((ask, Stage::Asked { device, prompt }));
        self.request_redraw();
    }

    /// `connection` left, or every one with `None`: its ask ends. Its question closes as any an agent
    /// caused.
    pub(super) fn device_asker_gone(&mut self, connection: Option<Connection>) {
        let asking = &mut self.devices.asking.ask;
        asking.take_if(|(ask, _)| connection.is_none_or(|gone| gone == ask.connection));
    }

    /// The person lent the agent of `connection` a device by hand: it may ask again.
    pub(super) fn device_lent_by_hand(&mut self, connection: Connection) {
        let session = (self.hosting.table().by_connection(connection)).map(|of| of.id.clone());
        if let Some(session) = session {
            self.devices.asking.limits.let_ask(&session);
        }
    }

    /// A row of `*Device log*` of an ask of the session `name` for `device`.
    fn device_ask_logged(&mut self, name: &str, device: &Device, what: &str) {
        let (time, name) = (self.agent_log_time(), question::session(&one_line(name)));
        let row = format!("{time}  {name}  {}  {what}", one_line(&device.name));
        self.editor.device_log(&row);
    }
}

/// How the boot of a device that is `state` ended, `stopped` if the person waits for it no more: it is on,
/// or what the person and what the agent are told; `None` while it goes on.
fn boot_ended(state: &State, stopped: bool) -> Option<Result<(), (&'static str, &'static str)>> {
    match state {
        State::On(_) => Some(Ok(())),
        State::Failed(_) => Some(Err(("it did not turn on", NOT_ON))),
        State::TurningOn if stopped => Some(Err(("you stopped waiting for it", STOPPED))),
        State::TurningOn => Some(Err(("it was not on after 180 s", LATE))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{LATE, NOT_ON, STOPPED, State, boot_ended};

    #[test]
    fn a_boot_goes_on_until_the_device_is_on_or_is_waited_for_no_more() {
        for stopped in [false, true] {
            assert_eq!(boot_ended(&State::Booting(Instant::now()), stopped), None);
            assert_eq!(boot_ended(&State::On(None), stopped), Some(Ok(())));
            let failed = boot_ended(&State::Failed("no such runtime".into()), stopped);
            assert_eq!(failed, Some(Err(("it did not turn on", NOT_ON))));
        }
        let told = |stopped| {
            boot_ended(&State::TurningOn, stopped)
                .unwrap()
                .unwrap_err()
                .1
        };
        assert_eq!((told(false), told(true)), (LATE, STOPPED));
    }
}
