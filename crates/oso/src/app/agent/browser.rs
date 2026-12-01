//! The agent channel's browser methods on the UI thread (ADR 0206, "The agent", B6a): what
//! changes the agent's pages, `browser_open` and `browser_close`, waits while the person is in
//! the middle of something, as `run` does; what reads them answers as `text` does. A build
//! without the browser refuses them all.
//!
//! Must not depend on: CEF or the pages; the browser's part of the app holds them.

use std::sync::mpsc::Sender;

use crate::app::App;
use crate::channel::protocol::browser::Call;
use crate::channel::{Connection, Reply};

impl App {
    /// A browser method of `connection`'s, answered on `reply`, now or once its page answers.
    pub(super) fn agent_browser(
        &mut self,
        connection: Connection,
        call: Call,
        reply: Sender<Reply>,
    ) {
        let method = call.method();
        if call.changes() {
            if let Some(why) = self.agent_waits() {
                self.agent_log_often(why);
                let _ = reply.send(Err(why.into()));
                return;
            }
            self.agent_log(method);
        } else {
            self.agent_log_often(method);
        }
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.browser_for_agent(connection, call, reply);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (connection, call);
            let _ = reply.send(Err("this oso is built without the browser".into()));
        }
    }

    /// The connections let in, each with the name the person knows it by: `session NAME` for
    /// a session oso hosts, else what the system names its process, as `"claude" (pid 123)`
    /// (B6c). A name is a process's or a session's text, for the caller to clean.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn agents_named(&self) -> Vec<(String, Connection)> {
        let mut named = Vec::new();
        for &connection in &self.agent.connected {
            let process = (self.agent.outside.get(&connection))
                .and_then(|outsider| outsider.peer.process.as_ref());
            let name = match (self.hosting.table.by_connection(connection), process) {
                (Some(session), _) => format!("session {}", session.name),
                (None, Some(process)) => match process.name() {
                    Some(name) => format!("\"{name}\" (pid {})", process.pid()),
                    None => format!("an unnamed process (pid {})", process.pid()),
                },
                (None, None) => format!("agent {}", connection.number),
            };
            named.push((name, connection));
        }
        named
    }

    /// `connection` went: its pages close.
    pub(super) fn agent_browser_gone(&mut self, connection: Option<Connection>) {
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.agent_pages_gone(connection);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        let _ = connection;
    }
}
