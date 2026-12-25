//! The agent channel (ADR 0085): a control socket in every build, off until the person
//! turns it on, through which an agent runs registered commands by their reach and reads
//! the state oso may show it. The same server serves the sessions' socket, on which only a
//! native session's bridge asks the person's permission for a call, while a native session
//! runs or starts, the channel off or on (ADR 0165, step 2).
//!
//! Must not depend on: `app`, `dispatch` or winit; the caller passes in the function that
//! hands requests to the UI thread.

pub mod diagnostics;
pub mod mcp;
pub mod outline;
pub mod picture;
pub mod png;
pub mod protocol;
pub mod question;
pub mod screen;
pub mod server;
pub mod sight;
pub mod state;
pub mod text;
pub mod wire;

use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;

use oso_platform::control::{CleanupGuard, ControlDir, Socket};

pub use server::{Connection, Event, REFUSED_BY_THE_PERSON, Reply, Request, Say};

/// The running channel, owned by the app. Dropping it stops the channel: its threads end,
/// its connections close and its socket goes.
pub struct Channel {
    dir: ControlDir,
    /// The agent channel's socket, or the sessions' (ADR 0165, step 2).
    socket: Socket,
    /// Where the socket is.
    path: std::path::PathBuf,
    shared: Arc<server::Shared>,
    /// Taken when the channel stops, by the thread that removes the socket.
    cleanup: Option<CleanupGuard>,
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel").finish_non_exhaustive()
    }
}

/// Starts the channel's run `run` on `<pid>-agent.sock`. `send` hands a request to the UI thread
/// and returns false once the UI is gone. Only the person's command, or the configuration file
/// at launch (ADR 0108), calls this, once per channel: the app holds at most one. It checks and
/// binds in the file system, so call it off the UI thread.
pub fn start<S>(run: u64, send: S) -> io::Result<Channel>
where
    S: Fn(Request) -> bool + Clone + Send + 'static,
{
    start_on(Socket::Agent, server::Shared::new(run), send)
}

/// Starts the sessions' socket's run `run` on `<pid>-session.sock` (ADR 0165, step 2): it lets
/// in only the bridges of the sessions oso hosts, and answers only their `permission`, with
/// the agent channel off or on. The app holds at most one, while it hosts a native session.
/// It binds in the file system, so call it off the UI thread.
pub fn start_sessions<S>(run: u64, send: S) -> io::Result<Channel>
where
    S: Fn(Request) -> bool + Clone + Send + 'static,
{
    start_on(Socket::Session, server::Shared::sessions(run), send)
}

fn start_on<S>(socket: Socket, shared: server::Shared, send: S) -> io::Result<Channel>
where
    S: Fn(Request) -> bool + Clone + Send + 'static,
{
    let dir = ControlDir::open()?;
    let listener = dir.listen(socket)?;
    let cleanup = listener.cleanup_guard();
    let path = listener.socket_path();
    let shared = Arc::new(shared);
    server::spawn(listener, Arc::clone(&shared), send)?;
    // Probing other instances' sockets may block, so it runs on its own thread.
    let stale = dir.clone();
    thread::Builder::new()
        .name("oso-agent-cleanup".into())
        .spawn(move || stale.remove_stale())?;
    Ok(Channel {
        dir,
        socket,
        path,
        shared,
        cleanup: Some(cleanup),
    })
}

impl Channel {
    /// Where its socket is, as a session's process is told it (ADR 0341).
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Marks the channel as stopping for `oso-restart`, before it is dropped: a request read
    /// but not handed on is answered that it did not run, so that `oso mcp` holds it for the
    /// instance that takes over (ADR 0281).
    pub fn restarting(&self) {
        self.shared.restarting.store(true, Ordering::Release);
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // The accept loop waits for a connection; this one wakes it to see the stop. It sends
        // nothing, so nothing asks the person. Connecting can wait, so it happens on a thread
        // of its own, which then removes the socket.
        let (dir, socket) = (self.dir.clone(), self.socket);
        let cleanup = self.cleanup.take();
        let spawned = thread::Builder::new()
            .name("oso-agent-stop".into())
            .spawn(move || {
                let _ = dir.connect(socket, Some(std::process::id()));
                // Held to here, so that the socket goes only after the loop woke.
                let _removes_the_socket = cleanup;
            });
        if let Err(e) = spawned {
            log::warn!("agent channel: cannot start the thread that stops it: {e}");
        }
    }
}
