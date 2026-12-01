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

    /// `connection` went: its pages close.
    pub(super) fn agent_browser_gone(&mut self, connection: Option<Connection>) {
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.agent_pages_gone(connection);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        let _ = connection;
    }
}
