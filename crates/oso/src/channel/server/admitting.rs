//! Letting a connection in (ADR 0085, ADR 0121): a hosted session's bridge by its claim, any
//! other by the person's answer, both through the UI thread.
//!
//! Must not depend on: editor state; it only waits on channels.

use std::sync::mpsc;
use std::time::Instant;

use oso_platform::control::{ControlStream, Peer, PeerProcess};
use serde_json::Value;

use super::held::{self, Waited};
use super::limits::Waiting;
use super::{Connection, Event, Line, REFUSED_BY_THE_PERSON, REPLY_TIMEOUT, Request, Shared};

/// Whether the UI thread finds the connection of `peer` to be the bridge of the hosted session
/// `session` it claims, within [`REPLY_TIMEOUT`]. If so, the UI counts it as let in.
pub(super) fn claimed<S>(peer: &Peer, session: String, connection: Connection, send: &S) -> bool
where
    S: Fn(Request) -> bool,
{
    let (reply, replied) = mpsc::channel();
    let claims = Request {
        connection,
        event: Event::Claims {
            peer: peer.clone(),
            session,
            parent_started: parent_started(peer),
            started: started(peer),
            above: above(peer),
        },
        reply: Some(reply),
    };
    send(claims)
        && matches!(
            replied.recv_timeout(REPLY_TIMEOUT),
            Ok(Ok(Value::Bool(true)))
        )
}

/// When `peer`'s parent started, as the system says, if it does.
pub(super) fn parent_started(peer: &Peer) -> Option<std::time::SystemTime> {
    start_of(peer.parent.as_ref()?)
}

/// When `peer` started, as the system says, if it does.
pub(super) fn started(peer: &Peer) -> Option<std::time::SystemTime> {
    start_of(peer.process.as_ref()?)
}

/// The parent of `peer`'s parent, and when it started, as the system says, if it does.
pub(super) fn above(peer: &Peer) -> Option<(PeerProcess, Option<std::time::SystemTime>)> {
    let above = peer.grandparent()?;
    let started = start_of(&above);
    Some((above, started))
}

fn start_of(process: &PeerProcess) -> Option<std::time::SystemTime> {
    oso_platform::process::start_time(process.pid())
        .ok()
        .flatten()
}

/// How asking the person ended, when it did not let the connection in.
pub(super) enum Asked {
    Refused(String),
    Gone,
}

/// Asks the person, through the UI thread, whether this connection may drive the editor, if
/// it may take the turn to ask now, and waits as long as they take. However it ends, it gives
/// the turn back first, holding new connections off only after the person's `n`; then, if the
/// client went or the channel stopped, it tells the UI, so that the question closes.
pub(super) fn ask<S>(
    peer: &Peer,
    connection: Connection,
    (lines, writer, shared): (&mpsc::Receiver<Line>, &mut ControlStream, &Shared),
    send: &S,
) -> Result<(), Asked>
where
    S: Fn(Request) -> bool,
{
    let waiting =
        Waiting::take(shared, Instant::now()).map_err(|why| Asked::Refused(why.into()))?;
    let (reply, replied) = mpsc::channel();
    let asks = Request {
        connection,
        event: Event::Asks {
            peer: peer.clone(),
            parent_started: parent_started(peer),
        },
        reply: Some(reply),
    };
    if !send(asks) {
        waiting.answered(false);
        return Err(Asked::Refused("the editor is shutting down".into()));
    }
    let waited = held::watching(&replied, None, held::PERSON, (lines, writer, shared));
    // The turn is given back before the UI is told the client went, so that an agent that
    // connects once the question closed is not told another one waits. Only the person's own
    // `n` holds others off: a client that goes, or a channel that stops, is no refusal.
    let refused = matches!(&waited, Waited::Replied(Ok(Err(why))) if why == REFUSED_BY_THE_PERSON);
    waiting.answered(refused);
    match waited {
        Waited::Replied(Ok(Ok(_))) => Ok(()),
        Waited::Replied(Ok(Err(why))) => Err(Asked::Refused(why)),
        Waited::Replied(Err(why)) => Err(Asked::Refused(why.into())),
        Waited::Gone => {
            send(Request {
                connection,
                event: Event::Gone,
                reply: None,
            });
            Err(Asked::Gone)
        }
    }
}

// The system says when a process started only on these.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use oso_platform::control::{Peer, PeerProcess};

    /// A claim carries when the peer itself started, apart from its parent's: a session's
    /// bridge slot is kept for the process by it.
    #[test]
    fn a_claim_carries_the_peers_own_start() {
        let own = std::process::id();
        let peer = Peer {
            process: Some(PeerProcess::new(own, Some("oso"))),
            parent: None,
            runs_this_program: true,
        };
        let started = super::started(&peer);
        assert!(started.is_some());
        assert_eq!(
            started,
            oso_platform::process::start_time(own).ok().flatten()
        );
        assert_eq!(super::parent_started(&peer), None, "no parent named");
    }

    /// The parent's parent is named only while the parent between runs: once it ended, its child
    /// has another, and its ID may be a later process's (ADR 0341).
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_grandparent_is_named_while_the_parent_between_runs() {
        use std::io::{BufRead as _, BufReader};

        use oso_platform::control::PeerProcess;
        use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

        // It starts `cat`, which reads this test's pipe, says its ID and stays.
        let script = "exec 3<&0; cat <&3 >/dev/null & echo $!; wait";
        let mut shell = spawn(&Spawn {
            executable: &Executable::from_path("sh", None).unwrap(),
            args: &["-c".into(), script.into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let mut said = String::new();
        BufReader::new(shell.stdout.take().unwrap())
            .read_line(&mut said)
            .unwrap();
        let peer = |parent| Peer {
            process: Some(PeerProcess::new(said.trim().parse().unwrap(), None)),
            parent: Some(PeerProcess::new(parent, None)),
            runs_this_program: false,
        };
        let own = std::process::id();
        let above = |parent| peer(parent).grandparent().map(|above| above.pid());
        assert_eq!(above(shell.id()), Some(own));
        assert_eq!(above(own), None, "not its parent");
        assert_eq!(Peer::default().grandparent(), None);
        shell.kill().unwrap();
        shell.wait().unwrap();
        assert_eq!(above(shell.id()), None, "the parent between ended");
        // `cat` ends as its input does.
        drop(shell.stdin.take());
    }

    /// A claim carries the parent's own parent with its start, for a driver whose bridge stands
    /// one process deeper (ADR 0341).
    #[test]
    fn a_claim_carries_the_parents_parent_and_its_start() {
        let (ours, _theirs) = oso_platform::control::ControlStream::pair().unwrap();
        let peer = ours.peer();
        let (above, started) = super::above(&peer).expect("this test runner has a parent");
        assert_eq!(Some(&above), peer.grandparent().as_ref());
        let read = oso_platform::process::start_time(above.pid());
        assert_eq!(started, read.ok().flatten());
        assert!(super::above(&Peer::default()).is_none());
    }
}
