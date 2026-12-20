//! Terminals going over a restart, `oso dev`'s or `oso-restart`'s, in the instance being
//! replaced (ADR 0120, step 11; ADR 0133): the export asks each running terminal's thread to
//! stop reading and say how long its state is, shares the room between them (`carry::shares`),
//! and has each write its state in its share, without its oldest lines if it must;
//! a thread puts each state in base64 for the items, the hand-over gives a second descriptor
//! for each master, to `oso dev`'s supervisor or over `oso-restart`'s pair, and the `exit` that follows lets the
//! terminals go, nothing hung up. A restart that does not come to that has every terminal
//! read again: an exit refused, no request for a while, or a hand-over not followed by its
//! exit.
//!
//! Must not depend on: sockets; the server passes the descriptors. Nothing here reads a
//! terminal's text: its state goes from its thread to the items as bytes.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::rope::Rope;
use oso_term::{Exported, NotExported};
use serde_json::{Value, json};

use crate::app::{App, UserEvent};
use crate::carry::Reply;
use crate::carry::pieces::{self, Item, MAX_CARRIED};
use crate::carry::shares::shares;
use crate::carry::terminals::{self, MAX_TERMINALS, TerminalState};

mod release;

/// How long the terminals' states may take: less than the dev socket waits for a reply.
const EXPORT_TIME: Duration = Duration::from_secs(8);

/// How long exported terminals read nothing with no request about the restart.
const QUIET_TIME: Duration = Duration::from_secs(10);

/// How long handed-over terminals wait for the exit that lets them go.
const EXIT_TIME: Duration = Duration::from_secs(5);

/// What a restart that carries terminals keeps in the instance being replaced.
#[derive(Default)]
pub(in crate::app) struct Going {
    /// An export waiting for its terminals' states.
    exporting: Option<Exporting>,
    /// The terminals the latest export carries, until the restart goes or is over.
    exported: Option<Outgoing>,
}

/// An export whose reply waits for its terminals.
struct Exporting {
    reply: mpsc::Sender<Reply>,
    /// The running terminals it carries, in the state's order.
    carried: Vec<BufferId>,
    /// The terminal library the new instance reads them with.
    library: String,
    /// The bytes the texts leave for the terminals' states, in base64, and the native
    /// sessions' items, before kills.
    room: usize,
    /// The terminals asked how long their states are, and what they answered.
    measuring: Asked<usize>,
    measured: Vec<(BufferId, usize)>,
    /// Each was given its share and asked for its state.
    shared: bool,
    asked: Asked<Exported>,
    done: Vec<(BufferId, Exported)>,
    /// The thread that puts the states in base64, once every one came.
    encoding: Option<mpsc::Receiver<Vec<Item>>>,
    since: Instant,
}

/// What terminals' threads were asked, until each answers.
type Asked<T> = Vec<(BufferId, mpsc::Receiver<Result<T, NotExported>>)>;

/// Moves the answers that came from `asked` to `done`. The first terminal that cannot go, and
/// why, if any.
fn answered<T>(
    asked: &mut Asked<T>,
    done: &mut Vec<(BufferId, T)>,
) -> Option<(BufferId, NotExported)> {
    let mut failed = None;
    asked.retain(|(buffer, answer)| {
        let why = match answer.try_recv() {
            Ok(Ok(answer)) => {
                done.push((*buffer, answer));
                return false;
            }
            Ok(Err(why)) => why,
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => NotExported::Ended,
        };
        failed.get_or_insert((*buffer, why));
        false
    });
    failed
}

/// The bytes the items `state` names take.
fn items_len(state: &Value) -> usize {
    (state["items"].as_array().into_iter().flatten())
        .filter_map(Value::as_u64)
        .map(|len| usize::try_from(len).unwrap_or(usize::MAX))
        .fold(0, usize::saturating_add)
}

/// The room the terminals and the native sessions' items get of `left`, the bytes the texts
/// leave: all of it, or in a dev build what `OSO_DEV_CARRIED_ROOM` says if that is less, so
/// that an end-to-end flow need not fill 64 MiB.
fn terminals_room(left: usize) -> usize {
    #[cfg(feature = "dev")]
    let left = lowered(left, std::env::var("OSO_DEV_CARRIED_ROOM").ok().as_deref());
    left
}

/// `left`, or the bytes `asked` says if those are fewer.
#[cfg(feature = "dev")]
fn lowered(left: usize, asked: Option<&str>) -> usize {
    (asked.and_then(|asked| asked.parse().ok())).map_or(left, |asked: usize| asked.min(left))
}

/// The terminals an export carries, with their masters.
struct Outgoing {
    export: u64,
    terminals: Vec<Carried>,
    /// The last request about the restart.
    touched: Instant,
    /// When the masters went to the supervisor.
    handed: Option<Instant>,
}

/// A carried terminal: its buffer, its master, and how often it had read again by then.
struct Carried {
    buffer: BufferId,
    master: crate::carry::fds::Fd,
    resumes: u64,
}

/// What a thread of the restart found.
#[derive(Debug)]
pub(crate) enum CarryEvent {
    /// The terminals' states of the export waiting, in base64.
    Encoded,
    /// A carried terminal's thread started, or it could not be restored.
    Adopted(BufferId, std::io::Result<oso_term::Terminal>),
}

impl App {
    /// `export-state` with terminals: the state, once every running terminal has written
    /// its own, for the new instance reading `library`, and every native session it carries
    /// has paused, if it said `native_pipes` (ADR 0281); those a host runs are let go at the
    /// exit if it said `session_hosts` (ADR 0312, step 5). Only the parent may ask. Returns the
    /// reply if it is ready now.
    pub(in crate::app) fn export_with_terminals(
        &mut self,
        (library, native_pipes, session_hosts): (&str, bool, bool),
        parent: bool,
        reply: mpsc::Sender<Reply>,
    ) -> Option<(mpsc::Sender<Reply>, Reply)> {
        if !parent {
            return Some((reply, Err(NOT_PARENT.into())));
        }
        self.resume_terminals();
        let carried: Vec<BufferId> = self.editor.running_terminals().collect();
        if let Err(why) = self.terminals_may_go(&carried) {
            return Some((reply, Err(why)));
        }
        if let Err(why) = self.natives_for_export(native_pipes, session_hosts) {
            return Some((reply, Err(why)));
        }
        // As `export-state` without terminals saves them: what oso-restart always asks.
        self.save_reviews_for_export();
        // What the texts take but the kills, which fill only what the terminals leave: the
        // state itself is made again once the terminals' states are in.
        let state = match self.export_texts(Some((&carried, MAX_CARRIED))) {
            Ok((state, texts)) => {
                pieces::drop_later(texts);
                state
            }
            Err(why) => return Some((reply, Err(why))),
        };
        let room = terminals_room(MAX_CARRIED.saturating_sub(items_len(&state)));
        let measuring = carried
            .iter()
            .filter_map(|&buffer| {
                let terminal = self.terminals.map.get(buffer)?.terminal.as_ref()?;
                Some((buffer, terminal.measure(library)))
            })
            .collect();
        self.handover.going.exporting = Some(Exporting {
            reply,
            carried,
            library: library.to_owned(),
            room,
            measuring,
            measured: Vec::new(),
            shared: false,
            asked: Vec::new(),
            done: Vec::new(),
            encoding: None,
            since: Instant::now(),
        });
        self.carry_terminals();
        None
    }

    /// Why the running terminals `carried` cannot go, if they cannot: too many, one still
    /// starting, or one whose program reads a password (ADR 0120, Q17; the author's choice).
    pub(in crate::app) fn terminals_may_go(&self, carried: &[BufferId]) -> Result<(), String> {
        if carried.len() > MAX_TERMINALS {
            return Err(format!(
                "cannot hand over more than {MAX_TERMINALS} running terminals"
            ));
        }
        for &buffer in carried {
            let name = self.editor.buffer(buffer).map_or("", |b| b.name());
            let starting = self
                .terminals
                .map
                .get(buffer)
                .is_none_or(|hosted| hosted.terminal.is_none());
            if starting {
                return Err(format!("cannot hand over {name}: it is starting"));
            }
            if self
                .editor
                .buffer(buffer)
                .is_some_and(super::reads_a_password)
            {
                return Err(format!(
                    "cannot hand over {name}: its program reads a password"
                ));
            }
        }
        Ok(())
    }

    /// Takes what the terminals' threads and the base64 thread sent for the export waiting,
    /// and replies once it is all there, or once something fails.
    pub(in crate::app) fn carry_terminals(&mut self) {
        let natives_paused = self.natives_paused();
        let Some(exporting) = self.handover.going.exporting.as_mut() else {
            return;
        };
        let failed = answered(&mut exporting.measuring, &mut exporting.measured)
            .or_else(|| answered(&mut exporting.asked, &mut exporting.done));
        if let Some((buffer, why)) = failed {
            return self.export_failed(not_handed_over(&self.buffer_name(buffer), &why));
        }
        // The native sessions' items are known once they paused, and take their room first.
        if !exporting.measuring.is_empty() || !natives_paused {
            return;
        }
        if !exporting.shared {
            return self.share_the_room();
        }
        if !exporting.asked.is_empty() {
            return;
        }
        if let Some(why) = self.exported_fault() {
            return self.export_failed(why);
        }
        let Some(exporting) = self.handover.going.exporting.as_mut() else {
            return;
        };
        match &exporting.encoding {
            None => self.start_encoding(),
            Some(encoding) => match encoding.try_recv() {
                Ok(items) => self.export_done(items),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.export_failed("cannot hand over the terminals: no thread".into());
                }
            },
        }
    }

    /// Asks each terminal of the export waiting for its state, in its share of the room the
    /// texts and the native sessions leave.
    fn share_the_room(&mut self) {
        let natives = self.natives_len();
        let Some(exporting) = self.handover.going.exporting.as_mut() else {
            return;
        };
        exporting.shared = true;
        let lens: Vec<usize> = exporting.measured.iter().map(|&(_, len)| len).collect();
        let shares = shares(&lens, exporting.room.saturating_sub(natives));
        let mut gone = None;
        for (&(buffer, _), share) in exporting.measured.iter().zip(shares) {
            let hosted = self.terminals.map.get(buffer);
            match hosted.and_then(|hosted| hosted.terminal.as_ref()) {
                Some(terminal) => {
                    let answer = terminal.export(&exporting.library, share);
                    exporting.asked.push((buffer, answer));
                }
                None => gone = Some(buffer),
            }
        }
        if let Some(buffer) = gone {
            let name = self.buffer_name(buffer);
            return self.export_failed(not_handed_over(&name, &NotExported::Ended));
        }
        // With no terminal, nothing else wakes the export.
        if lens.is_empty() {
            self.carry_terminals();
        }
    }

    /// Puts the states of the export waiting in base64 on a thread of its own, in the state's
    /// order, whatever order the threads answered in: the windows name the terminals by their
    /// place.
    fn start_encoding(&mut self) {
        let Some(exporting) = self.handover.going.exporting.as_mut() else {
            return;
        };
        let carried = &exporting.carried;
        exporting
            .done
            .sort_by_key(|(buffer, _)| carried.iter().position(|c| c == buffer));
        let states: Vec<Vec<u8>> = exporting
            .done
            .iter_mut()
            .map(|(_, exported)| std::mem::take(&mut exported.state))
            .collect();
        let (sent, got) = mpsc::channel();
        exporting.encoding = Some(got);
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-export-terminals".into())
            .spawn(move || {
                // Each state goes once it is in base64, so that few copies are held.
                let items = states
                    .into_iter()
                    .map(|state| {
                        let text = terminals::base64(&state);
                        drop(state);
                        Item(vec![Rope::from(text.as_str())])
                    })
                    .collect();
                let _ = sent.send(items);
                waker.send(UserEvent::Carry(CarryEvent::Encoded));
            });
        if spawned.is_err() {
            self.export_failed("cannot hand over the terminals: no thread".into());
        }
    }

    /// What is wrong with the states that came, if anything: a program that started reading a
    /// password.
    fn exported_fault(&self) -> Option<String> {
        let exporting = self.handover.going.exporting.as_ref()?;
        let (buffer, _) = exporting.done.iter().find(|(_, e)| e.echo_off)?;
        Some(format!(
            "cannot hand over {}: its program reads a password",
            self.buffer_name(*buffer)
        ))
    }

    /// Replies to the export waiting with the state and its terminals.
    fn export_done(&mut self, mut items: Vec<Item>) {
        let Some(mut exporting) = self.handover.going.exporting.take() else {
            return;
        };
        let natives = match self.natives_to_carry() {
            Ok(natives) => natives,
            Err(why) => return self.export_given_up(exporting, items, why),
        };
        // The state now, the kills filling what the texts, the terminals and the native
        // sessions leave.
        let taken = items.iter().chain(natives.items()).map(Item::len).sum();
        let (mut state, mut texts) = match self.export_texts(Some((&exporting.carried, taken))) {
            Ok(exported) => exported,
            Err(why) => return self.export_given_up(exporting, items, why),
        };
        // A text may have grown since the room was shared; the new instance would refuse it.
        if items_len(&state).saturating_add(taken) > MAX_CARRIED {
            pieces::drop_later(texts);
            return self.export_given_up(exporting, items, GREW.into());
        }
        let first = state["items"].as_array().map_or(0, Vec::len);
        let done = std::mem::take(&mut exporting.done);
        let mut entries = Vec::with_capacity(done.len());
        let mut carried = Vec::with_capacity(done.len());
        let mut failed = None;
        for (at, (buffer, exported)) in done.into_iter().enumerate() {
            let terminal = self.terminal_state(buffer, &exported, first + at);
            match terminals::entry(&terminal) {
                Ok(entry) => entries.push(entry),
                Err(why) => failed = failed.or(Some(why)),
            }
            let resumes = self
                .terminals
                .map
                .get(buffer)
                .and_then(|hosted| hosted.terminal.as_ref())
                .map_or(0, oso_term::Terminal::resumes);
            carried.push(Carried {
                buffer,
                master: exported.master,
                resumes,
            });
        }
        if let Some(why) = failed {
            pieces::drop_later((texts, carried));
            return self.export_given_up(exporting, items, why);
        }
        // The native sessions' items follow the terminals'.
        natives.add(&mut state, first, &mut items);
        let lengths: Vec<Value> = items.iter().map(|item| json!(item.len())).collect();
        if let Some(all) = state["items"].as_array_mut() {
            all.extend(lengths);
        }
        // With the masters' instance, and those before it, for a bridge that looks for its oso.
        terminals::add(
            &mut state,
            entries,
            std::process::id(),
            &self.handover.follows,
        );
        self.add_natives(&mut state);
        self.add_float_at(&mut state);
        self.add_agent_restarts(&mut state);
        if let Err(why) = crate::carry::fits(&state) {
            pieces::drop_later(texts);
            return self.export_given_up(exporting, items, why);
        }
        let export = texts.number();
        texts.extend_with_terminals(items);
        self.keep_export(texts);
        self.handover.going.exported = Some(Outgoing {
            export,
            terminals: carried,
            touched: Instant::now(),
            handed: None,
        });
        let _ = exporting.reply.send(Ok(state));
    }

    /// What the state says of the carried terminal `buffer`.
    fn terminal_state(&self, buffer: BufferId, exported: &Exported, item: usize) -> TerminalState {
        let session = self.carried_session_state(buffer);
        // A session says its own directory, which its terminal stands in (ADR 0141).
        let directory = (self.editor.buffer(buffer))
            .filter(|_| session.is_none())
            .and_then(|b| b.directory().map(std::path::Path::to_path_buf));
        TerminalState {
            item,
            snapshot: exported.encoding == oso_term::Encoding::Snapshot,
            name: self.buffer_name(buffer),
            rows: exported.size.rows,
            columns: exported.size.columns,
            pid: exported.pid,
            started: exported.started,
            agent_reads: self.editor.buffer(buffer).is_some_and(|b| b.agent_reads()),
            char_mode: self.dispatcher.terminal_input(buffer)
                == crate::terminal::route::Input::Char,
            session,
            shell: Some(
                self.terminals
                    .map
                    .get(buffer)
                    .is_some_and(|hosted| hosted.person_shell),
            ),
            float: (self.terminals.map.get(buffer)).is_some_and(|hosted| hosted.float),
            float_side: self.float_side_key(buffer),
            directory,
            lines_dropped: exported.lines_dropped,
        }
    }

    /// Replies `why` to the export, has its terminals read again, and frees what it held
    /// off this thread.
    fn export_given_up(&mut self, exporting: Exporting, items: Vec<Item>, why: String) {
        let _ = exporting.reply.send(Err(why));
        self.resume_carried(&exporting.carried);
        self.resume_paused_natives();
        pieces::drop_later((exporting, items));
    }

    fn export_failed(&mut self, why: String) {
        if let Some(exporting) = self.handover.going.exporting.take() {
            let _ = exporting.reply.send(Err(why));
            self.resume_carried(&exporting.carried);
            // States of up to 64 MiB are freed off this thread.
            pieces::drop_later(exporting);
        }
        self.resume_terminals();
    }

    fn buffer_name(&self, buffer: BufferId) -> String {
        self.editor
            .buffer(buffer)
            .map(|b| b.name().to_owned())
            .unwrap_or_default()
    }
}

/// Why an export whose texts grew past what a restart carries is refused.
const GREW: &str = "cannot hand over: the unsaved text grew past the 64 MiB a restart carries; \
                    save some of it";

/// Why the terminal `name` cannot be handed over.
fn not_handed_over(name: &str, why: &NotExported) -> String {
    match why {
        NotExported::TooLarge => format!(
            "cannot hand over {name}: the unsaved text leaves its screen too little of the \
             64 MiB a restart carries; save some of it"
        ),
        NotExported::Ended => format!("cannot hand over {name}: it ended"),
        NotExported::Failed(error) => format!("cannot hand over {name}: {error}"),
    }
}

/// Why a client that is not this instance's parent gets no terminals: their states and
/// masters go only to `oso dev` (ADR 0120, step 11; the author's choice).
pub(in crate::app) const NOT_PARENT: &str =
    "terminals go only to the process that started this instance, oso dev";

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::lowered;

    #[test]
    fn the_dev_room_only_lowers_what_is_left() {
        assert_eq!(lowered(100, None), 100);
        assert_eq!(lowered(100, Some("40")), 40);
        assert_eq!(lowered(100, Some("101")), 100);
        assert_eq!(lowered(100, Some("-1")), 100);
        assert_eq!(lowered(100, Some("all")), 100);
    }
}
