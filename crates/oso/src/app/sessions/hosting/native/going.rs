//! Native sessions carried running over a restart, in the instance going (ADR 0281, section 2,
//! step 5b): the export pauses each stream, then writes what the new instance cannot read
//! again from the transcript, the hand-over gives copies of its pipes, and the exit lets the
//! process go, killing nothing.
//!
//! Must not depend on: sockets or the restart's order; the export, the hand-over and the exit
//! ask here, from the parent or the pair alone.
//!
//! - **Which.** Each native session whose `claude -p` runs and that was given a message, as
//!   part 4c ends: one given no message is ended by the exit, as before.
//! - **Not carried** while its mode changes, an ask is open, or a session starts: the export
//!   refuses, and the restart stays. Until the restart's holds narrow (step 5b-2), the wait
//!   before it keeps them idle.
//! - **The pause.** Each stream writes what waits, then its readers stop after a whole line,
//!   saying so with what they read past it and the CLI's lines kept; the export waits for
//!   every one, within its time.
//! - **One a host runs** goes with no pipe if the new instance said `session_hosts` (ADR 0312,
//!   step 5): the export keeps what the next oso needs in its host and leaves it out of the
//!   state, and the restart's exit lets the host go, signalling nothing, for the new instance
//!   to attach once this one has gone. Until that exit, the host is this instance's.
//! - **The new instance cannot take them** (it did not say `native_pipes`, or one runs through
//!   its host and it did not say `session_hosts`): under `oso-restart`, the export ends them
//!   first and the state resumes them (part 4c); under `oso dev`'s order, which never says
//!   `session_hosts`, the exit ends them and the state resumes them, as before (section 6,
//!   amended).
//! - **A restart that stays**, at any point, has every paused stream go on where it stopped.

use std::collections::{HashMap, HashSet};

use oso_core::rope::Rope;
use serde_json::{Value, json};

use crate::app::App;
use crate::carry::native_carried::{
    self, CarriedAsk, CarriedSteer, MAX_NATIVE_CARRIED, NativeCarried, Turn,
};
use crate::carry::pieces::Item;
use crate::carry::terminals::CarriedBridge;
use crate::carry::{Passed, Reply, base64};
use crate::sessions::stream::{Kept, Pipes};

use crate::sessions::worker::SessionKey;

/// What the instance going holds of the native sessions the latest export carries running.
#[derive(Debug, Default)]
pub(in crate::app) struct Going {
    /// Those the export pauses, in the state's order.
    pausing: Vec<SessionKey>,
    /// Each one paused: what it read past its last whole line, its lines kept, and its pipes.
    paused: HashMap<SessionKey, Paused>,
    /// Those the export carries, once it was made, in the state's order.
    exported: Vec<SessionKey>,
    /// Those whose pipes were handed over: the exit lets them go.
    handed: HashSet<SessionKey>,
    /// A restart that carries them is starting: what it writes first kills none.
    starting: bool,
    /// Those a host runs that the export leaves to their hosts, in the state's order (ADR
    /// 0312, step 5).
    detaching: Vec<SessionKey>,
    /// The restart's exit was allowed: it lets their hosts go.
    exiting: bool,
}

#[derive(Debug)]
struct Paused {
    rest: Vec<u8>,
    kept: Kept,
    pipes: Option<Pipes>,
}

impl Going {
    /// Whether session `key` is paused or carried by the restart under way, or left to its
    /// host.
    pub(in crate::app) fn holds(&self, key: SessionKey) -> bool {
        self.pausing.contains(&key) || self.detaching.contains(&key)
    }

    /// Whether this instance's end lets session `key`'s host go, for the new instance to
    /// attach: the export left it to its host, and the restart's exit was allowed (ADR 0312,
    /// step 5). A restart that stays forgets both.
    pub(in crate::app) fn detaches(&self, key: SessionKey) -> bool {
        self.exiting && self.detaching.contains(&key)
    }

    /// Whether this instance's end, or what a restart writes as it starts, lets session `key`'s
    /// process go, killing nothing.
    pub(in crate::app) fn lets_go(&self, key: SessionKey) -> bool {
        self.starting || self.handed.contains(&key)
    }
}

impl App {
    /// Writes what the next instance reads as it starts (`flush_records`), as a restart that
    /// carries the native sessions starts: they run on, for its export to pause them.
    pub(in crate::app) fn flush_records_keeping_natives(&mut self) {
        self.hosting.natives.going.starting = true;
        self.flush_records();
        self.hosting.natives.going.starting = false;
    }

    /// The export asks to carry the native sessions that run: each pauses if `native_pipes`,
    /// the new instance taking them, and each a host runs is left to its host if
    /// `session_hosts`; else, under `oso-restart`, each ends first. Why not, if they cannot go.
    pub(in crate::app) fn natives_for_export(
        &mut self,
        native_pipes: bool,
        session_hosts: bool,
    ) -> Result<(), String> {
        self.resume_paused_natives();
        let mut running: Vec<SessionKey> = self.natives_to_resume().collect();
        // None on opencode with no host is carried (ADR 0341): `oso dev`'s order has the exit end them, and an
        // `oso-restart` ended all it knew of.
        let on_opencode: Vec<SessionKey> = self.opencodes_with_no_host().collect();
        let given = running.iter().find(|key| on_opencode.contains(key));
        if let Some(key) = given.filter(|_| self.restart_carries_natives()) {
            let name = self.native_name(*key);
            return Err(format!("cannot carry {name}: it runs on opencode now"));
        }
        running.retain(|key| !on_opencode.contains(key));
        if running.is_empty() {
            return Ok(());
        }
        let (hosted, carried): (Vec<SessionKey>, Vec<SessionKey>) =
            running.into_iter().partition(|key| {
                (self.hosting.natives.map.get(key))
                    .and_then(|native| native.stream.as_ref())
                    .is_some_and(crate::sessions::stream::Stream::hosted)
            });
        if (!native_pipes && !carried.is_empty()) || (!session_hosts && !hosted.is_empty()) {
            // Under `oso dev`'s order, the exit ends them, and the state resumes them, as
            // before; under `oso-restart`'s, the restart starts again, ending them first.
            return match self.restart_carries_natives() {
                true => Err(crate::app::restart::NATIVES_OLD_WAY.into()),
                false => Ok(()),
            };
        }
        if carried.len() > MAX_NATIVE_CARRIED {
            return Err(format!(
                "cannot carry more than {MAX_NATIVE_CARRIED} running claude sessions"
            ));
        }
        if self.sessions_starting() {
            return Err("cannot carry the claude sessions: one is starting".into());
        }
        for &key in carried.iter().chain(&hosted) {
            self.native_may_go(key)?;
        }
        for &key in &carried {
            let paused = (self.hosting.natives.map.get(&key))
                .and_then(|native| native.stream.as_ref())
                .map(crate::sessions::stream::Stream::pause);
            if !matches!(paused, Some(Ok(()))) {
                self.resume_paused_natives();
                return Err(format!(
                    "cannot carry {}: it has ended",
                    self.native_name(key)
                ));
            }
            self.hosting.natives.going.pausing.push(key);
        }
        // What the new instance takes from each host: the mode, the bridge and the turn as
        // they are now.
        for &key in &hosted {
            self.keep_in_host(key);
        }
        self.hosting.natives.going.detaching = hosted;
        Ok(())
    }

    /// Why native session `key` cannot be carried now, if it cannot: its mode changes. A call
    /// that waits for an answer goes with it, asked again in the new instance.
    fn native_may_go(&self, key: SessionKey) -> Result<(), String> {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return Ok(());
        };
        let name = self.native_name(key);
        if native.mode.changing() {
            return Err(format!("cannot carry {name}: its mode is changing"));
        }
        Ok(())
    }

    /// Native session `key`'s stream paused: kept for the export that asked, with copies of
    /// its pipes; else it goes on.
    pub(in crate::app) fn native_paused(&mut self, key: SessionKey, rest: Vec<u8>, kept: Kept) {
        let stream = (self.hosting.natives.map.get(&key)).and_then(|n| n.stream.as_ref());
        let going = &mut self.hosting.natives.going;
        if !going.pausing.contains(&key) || going.paused.contains_key(&key) {
            if let Some(stream) = stream {
                stream.resume();
            }
            return;
        }
        let pipes = stream.and_then(crate::sessions::stream::Stream::take_pipes);
        going.paused.insert(key, Paused { rest, kept, pipes });
        self.carry_terminals();
    }

    /// The most the items of the native sessions the export paused take ([`Self::natives_to_carry`]),
    /// which the terminals leave them.
    pub(in crate::app) fn natives_len(&self) -> usize {
        (self.hosting.natives.going.paused.iter())
            .map(|(key, paused)| {
                let sending: usize = (self.hosting.natives.map.get(key))
                    .map_or(0, |n| n.rows.sending().map(|s| s.text.len()).sum());
                paused.kept.len() + base64::base64_len(paused.rest.len()) + sending
            })
            .sum()
    }

    /// Whether every stream the export paused has said so.
    pub(in crate::app) fn natives_paused(&self) -> bool {
        let going = &self.hosting.natives.going;
        (going.pausing.iter()).all(|key| going.paused.contains_key(key))
    }

    /// What the export says of the native sessions it carries, once each paused, or why
    /// they cannot go.
    pub(in crate::app) fn natives_to_carry(&mut self) -> Result<Carrying, String> {
        let keys = self.hosting.natives.going.pausing.clone();
        let mut items: Vec<Item> = Vec::new();
        let mut entries = Vec::with_capacity(keys.len());
        for &key in &keys {
            let name = self.native_name(key);
            let mut item = |text: String| {
                items.push(Item(vec![Rope::from(text.as_str())]));
                items.len() - 1
            };
            let paused = self.hosting.natives.going.paused.get(&key);
            if paused.is_none_or(|p| p.pipes.is_none()) {
                return Err(format!(
                    "cannot carry {name}: its pipes cannot be handed over"
                ));
            }
            let kept = paused.map(|p| &p.kept);
            let open = self.native_open_requests(key);
            if !open
                .iter()
                .all(|id| kept.is_some_and(|k| k.ask(id).is_some()))
            {
                return Err(format!(
                    "cannot carry {name}: a request's line was not kept"
                ));
            }
            let carried = (self.native_carried(key, &mut item))
                .ok_or_else(|| format!("cannot carry {name}: it has ended"))?;
            native_carried::entry(&carried)
                .ok_or_else(|| format!("cannot carry {name}: its start cannot be said"))?;
            entries.push(carried);
        }
        self.hosting.natives.going.exported = keys;
        Ok(Carrying { entries, items })
    }

    /// What the state says of native session `key`, carried running, its texts made items by
    /// `item`.
    fn native_carried(
        &mut self,
        key: SessionKey,
        item: &mut impl FnMut(String) -> usize,
    ) -> Option<NativeCarried> {
        let mut resume = self.native_resume_of(key)?;
        let session = self.hosting.table.get(key)?;
        let bridge = super::super::carried::carried_bridge(
            super::super::carried::running_child(&session.run),
            session.bridge_bound,
        );
        let native = self.hosting.natives.map.get(&key)?;
        // The mode the process has now, never the next start's (section 2).
        resume.mode = native.mode.in_force_mode();
        let pid = native.stream.as_ref()?.pid()?;
        let started = oso_platform::process::start_time(pid).ok().flatten()?;
        // A turn under way, or a request that waits for the person.
        let running = native.composing.busy
            || (self.editor.buffer(native.buffer)).is_some_and(|b| b.is_busy());
        let ran = (native.composing.turn_since).filter(|_| running);
        let ran_ms =
            ran.map(|since| u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX));
        let background = self
            .editor
            .background_sessions()
            .any(|b| b == native.buffer);
        let compacting = native.status.compacting.state.under_way();
        let next_request = native.control.as_ref().map_or(1, |c| c.next_request());
        let (mut sent, mut steers) = (Vec::new(), Vec::new());
        for (text, steer) in native.rows.sending_carried() {
            steers.extend(steer.map(|(id, next)| CarriedSteer {
                sent: sent.len(),
                id: id.to_owned(),
                next,
            }));
            sent.push(text.to_owned());
        }
        let shows_todo = native.todo.list.shows();
        let open = self.native_open_requests(key);
        let paused = self.hosting.natives.going.paused.get_mut(&key)?;
        let kept = std::mem::take(&mut paused.kept);
        let rest = std::mem::take(&mut paused.rest);
        let asks = (open.into_iter())
            .filter_map(|request_id| {
                let line = kept.ask(&request_id)?.to_owned();
                Some(CarriedAsk {
                    item: item(line),
                    request_id,
                })
            })
            .collect();
        Some(NativeCarried {
            resume,
            process: CarriedBridge { pid, started },
            bridge,
            turn: Turn {
                running,
                ran_ms,
                compacting,
            },
            init: kept.init.map(&mut *item),
            control: kept.control.map(&mut *item),
            todo: kept.todo.filter(|_| shows_todo).map(&mut *item),
            next_request,
            asks,
            sent: sent.into_iter().map(&mut *item).collect(),
            steers,
            background: u32::from(background),
            rest: (!rest.is_empty()).then(|| item(base64::base64(&rest))),
        })
    }

    /// `hand-over-pipes`: copies of the pipes of the sessions the latest export carries,
    /// entries `first` to `first + count`, three each, put to go with the reply, if the
    /// generation is still this one. Only the parent, or the pair, may ask.
    pub(in crate::app) fn hand_over_pipes(
        &mut self,
        (generation, first, count): (u64, usize, usize),
        passed: &Passed,
    ) -> Reply {
        if !passed.parent {
            return Err(
                "a session's pipes go only to the process that started this instance".into(),
            );
        }
        if let Err(why) = crate::carry::exit_allowed(&self.editor, Some(generation)) {
            self.resume_terminals();
            return Err(why);
        }
        let going = &mut self.hosting.natives.going;
        let keys = (first.checked_add(count))
            .and_then(|end| going.exported.get(first..end))
            .ok_or("no native session is carried running there")?
            .to_vec();
        let mut given = Vec::with_capacity(3 * count);
        for key in &keys {
            let pipes = (going.paused.get(key))
                .and_then(|paused| paused.pipes.as_ref())
                .ok_or("a carried session's pipes are not here")?;
            for pipe in [&pipes.stdin, &pipes.stdout, &pipes.stderr] {
                given.push(pipe_fd(pipe)?);
            }
        }
        passed.passing.put(given);
        going.handed.extend(keys);
        Ok(json!({ "sessions": count }))
    }

    /// Before an `exit` for a restart: refused, and every paused stream goes on, if the export
    /// carried a session whose pipes were not handed over; else the hosts it left are let go
    /// as this instance ends.
    pub(in crate::app) fn natives_may_exit(&mut self) -> Result<(), String> {
        let going = &mut self.hosting.natives.going;
        let left = (going.exported.iter()).find(|key| !going.handed.contains(key));
        let Some(&key) = left else {
            // The hosts the export left go as this instance exits.
            going.exiting = true;
            return Ok(());
        };
        let name = self.native_name(key);
        self.resume_terminals();
        Err(format!(
            "{}: {name} was carried but its pipes were not handed over",
            crate::carry::EXIT_REFUSED
        ))
    }

    /// Has every stream an export paused go on where it stopped, and forgets what the export
    /// carried: a restart that stays.
    pub(in crate::app) fn resume_paused_natives(&mut self) {
        let going = std::mem::take(&mut self.hosting.natives.going);
        for key in going.pausing {
            if let Some(stream) =
                (self.hosting.natives.map.get(&key)).and_then(|n| n.stream.as_ref())
            {
                stream.resume();
            }
        }
    }

    /// The name of native session `key`, as the echo area says it.
    fn native_name(&self, key: SessionKey) -> String {
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        format!("claude: {name}")
    }
}

/// A descriptor of `pipe` to pass: none where descriptors cannot pass, where no new instance
/// asks for one.
fn pipe_fd(pipe: &std::fs::File) -> Result<crate::carry::fds::Fd, String> {
    let failed = |e: std::io::Error| format!("cannot hand over a session's pipes: {e}");
    #[cfg(unix)]
    return pipe
        .try_clone()
        .map(std::os::fd::OwnedFd::from)
        .map_err(failed);
    #[cfg(not(unix))]
    {
        let _ = pipe;
        Err(failed(std::io::ErrorKind::Unsupported.into()))
    }
}

/// What the export says of the native sessions it carries: their entries, whose items count
/// from the first of [`Carrying::items`].
pub(in crate::app) struct Carrying {
    entries: Vec<NativeCarried>,
    items: Vec<Item>,
}

impl Carrying {
    /// The items the entries name.
    pub(in crate::app) fn items(&self) -> &[Item] {
        &self.items
    }

    /// Adds the entries to `state`, after the `items` that follow its texts from `first`, and
    /// their items to `items`.
    pub(in crate::app) fn add(self, state: &mut Value, first: usize, items: &mut Vec<Item>) {
        let base = first + items.len();
        let shift = |item: &mut usize| *item += base;
        let entries = (self.entries.into_iter())
            .filter_map(|mut carried| {
                let fields = [&mut carried.init, &mut carried.control, &mut carried.todo];
                fields.into_iter().flatten().for_each(shift);
                carried.sent.iter_mut().for_each(shift);
                carried.asks.iter_mut().for_each(|ask| shift(&mut ask.item));
                carried.rest.iter_mut().for_each(shift);
                native_carried::entry(&carried)
            })
            .collect();
        native_carried::add(state, entries);
        items.extend(self.items);
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use oso_core::rope::Rope;
    use serde_json::json;

    use super::{Carrying, Going};
    use crate::carry::native_carried::{CarriedAsk, NativeCarried, Turn};
    use crate::carry::natives::NativeResume;
    use crate::carry::pieces::Item;
    use crate::carry::terminals::CarriedBridge;

    /// The exit lets a session's process go only once its pipes were handed over, or while a
    /// restart that carries it starts; after that, as after a stay, the exit kills it.
    #[test]
    fn only_a_session_handed_over_or_a_restart_starting_is_let_go() {
        let mut going = Going::default();
        assert!(!going.lets_go(1));
        going.starting = true;
        assert!(going.lets_go(1) && going.lets_go(2));
        going.starting = false;
        going.handed.insert(1);
        assert!(going.lets_go(1) && !going.lets_go(2));
        // A restart that stays forgets them all.
        let going = std::mem::take(&mut going);
        assert!(going.lets_go(1));
        assert!(!Going::default().lets_go(1));
    }

    /// The exit lets a host go only once the restart's exit was allowed, and only those the
    /// export left to their hosts, which the restart holds meanwhile; a restart that stays
    /// forgets them, so that a later quit ends them (ADR 0312, step 5).
    #[test]
    fn only_the_restarts_exit_lets_the_hosts_left_go() {
        let mut going = Going {
            detaching: vec![1],
            ..Going::default()
        };
        assert!(going.holds(1) && !going.holds(2));
        assert!(!going.detaches(1));
        going.exiting = true;
        assert!(going.detaches(1) && !going.detaches(2));
        // Its host is sent `Detach`; nothing was handed over.
        assert!(!going.lets_go(1));
        let _stayed = std::mem::take(&mut going);
        assert!(!going.detaches(1) && !going.holds(1));
    }

    fn item(text: &str) -> Item {
        Item(vec![Rope::from(text)])
    }

    /// The items of the native sessions an export carries follow the texts' and the
    /// terminals', and each entry names its own (ADR 0281, section 2).
    #[test]
    fn the_carried_sessions_items_follow_the_terminals() {
        let carried = NativeCarried {
            resume: NativeResume {
                id: "0123abcd-0123-4567-89ab-0123456789ab".into(),
                mode: None,
                model: None,
                effort: None,
                remote: None,
                driver: None,
            },
            process: CarriedBridge {
                pid: 4300,
                started: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            },
            bridge: None,
            turn: Turn::default(),
            init: Some(0),
            control: Some(1),
            todo: None,
            next_request: 3,
            asks: vec![CarriedAsk {
                request_id: "q1".into(),
                item: 2,
            }],
            sent: vec![3],
            steers: Vec::new(),
            background: 0,
            rest: Some(4),
        };
        let carrying = Carrying {
            entries: vec![carried],
            items: ["init", "control", "ask", "sent", "rest"].map(item).into(),
        };
        // Three texts, then two terminals' states.
        let mut items = vec![item("terminal 1"), item("terminal 2")];
        let mut state = json!({});
        carrying.add(&mut state, 3, &mut items);
        let entry = &state["native_carried"][0];
        assert_eq!(entry["init"], 5);
        assert_eq!(entry["control"], 6);
        assert_eq!(entry["todo"], json!(null));
        assert_eq!(entry["asks"][0]["item"], 7);
        assert_eq!(entry["sent"], json!([8]));
        assert_eq!(entry["rest"], 9);
        let texts: Vec<String> = (items.iter()).map(|i| i.0[0].to_string()).collect();
        assert_eq!(texts[2..], ["init", "control", "ask", "sent", "rest"]);
    }
}
