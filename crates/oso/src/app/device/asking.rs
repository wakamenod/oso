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
//! - Until step 4 a device that is off is not turned on, and until step 5 a session whose place is not in
//!   front is refused.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, DeviceAnswer, DeviceLent};
use oso_core::minibuffer::PromptId;
use serde_json::json;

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
const AWAY: &str = "Your session is not in front of the person, and oso cannot show a device there yet: ask again once it is";
const OFF: &str = "That simulator is off, and oso cannot turn it on for you yet: ask the person to open it with M-x device-open";
const NO_ROOM: &str = "There is no room for the device's window: ask the person to make some";
const WENT: &str = "The device went off or was lent before the person answered: ask again";
/// What the agent is told of a loan.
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
    /// The simulators are listed, to find the one it names.
    Listing(Option<String>),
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
        if self.session_space_away(connection).is_some() {
            return Err(AWAY.into());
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
        self.devices.asking.ask = Some((ask, Stage::Listing(wanted)));
        Ok(())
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
            Stage::Listing(_) | Stage::Agreed { .. } if !came => {
                return ask.answer(Err(NO_LIST.into()));
            }
            Stage::Listing(wanted) => {
                let shown = self.simulator_in_pane().map(|shown| shown.id);
                match pick(wanted.as_deref(), &self.free_simulators(), shown.as_deref()) {
                    Ok(device) if device.power != Power::On => {
                        return ask.answer(Err(OFF.into()));
                    }
                    Ok(device) => Stage::Ready { device, go: false },
                    Err(why) => return ask.answer(Err(why.into())),
                }
            }
            Stage::Agreed { device, lent } => {
                let done = self.lend_asked(&ask, &device, lent);
                if let Err(why) = &done {
                    self.device_ask_logged(&ask.name, &device, &format!("not lent: {why}"));
                    let said = format!("Nothing was lent to {}: {why}", one_line(&ask.name));
                    self.editor.echo(said);
                }
                return ask.answer(done);
            }
            stage => stage,
        };
        self.devices.asking.ask = Some((ask, stage));
    }

    /// Shows `device` and lends it for `lent`, if all is as it was asked: what the agent is told.
    fn lend_asked(&mut self, ask: &Ask, device: &Device, lent: DeviceLent) -> Reply {
        let free = self.free_simulators();
        let Some(device) = (free.iter())
            .find(|now| now.id == device.id && now.power == Power::On)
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
        if self.session_space_away(ask.connection).is_some() {
            return Err(AWAY.into());
        }
        self.open_device(&device).map_err(|_| NO_ROOM.to_owned())?;
        let buffer = (self.devices.of_id(&device.id))
            .filter(|shown| matches!(shown.state, State::On(_)))
            .map(|shown| shown.buffer)
            .ok_or(WENT)?;
        self.make_device_loan(
            buffer,
            &device,
            (question::session(&one_line(&ask.name)), ask.connection),
            lent,
        );
        Ok(json!({
            "device": one_line(&device.name),
            "system": one_line(&device.system),
            "udid": device.id.text(),
            "lent": match lent { DeviceLent::Look => "look", DeviceLent::Act => "act" },
            "turned_on": false,
            "shown": self.device_seen(buffer).0,
            "note": LENT,
        }))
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

    /// Opens the list of the simulators that are free and on, in place of the question about `device`.
    fn choose_another_device(&mut self, device: Device) -> Stage {
        let mut free = self.free_simulators();
        free.retain(|device| device.power == Power::On);
        let rows: Vec<(String, Device)> =
            super::choose::rows(&free).into_iter().zip(free).collect();
        let items: Arc<[Candidate]> = (rows.iter())
            .map(|(row, device)| {
                Candidate::new(row.as_str(), "", format!("{}, on", device.system).as_str())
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
        let Some((_, stage)) = &mut self.devices.asking.ask else {
            return;
        };
        match stage {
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
            &one_line(&device.name),
            &one_line(&device.system),
        );
        // Cut, it could hide what a yes lets the agent see.
        if !self.editor.agent_keyed_question_fits(&asks, ANSWERS) {
            self.agent_log("device_ask: not asked, as its question would not show whole");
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
