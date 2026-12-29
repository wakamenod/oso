//! The agent channel's reads (ADR 0085): `state` and `screen` (ADR 0294), with each buffer's language server named
//! (ADR 0138, step 11), and `text` and `diagnostics`, each checked and snapshotted here and
//! answered on a thread of its own.
//!
//! Must not depend on: sockets or threads, which stay behind the channel's requests; the
//! servers are read through the servers' accessors. The judge of files it hands the job
//! touches the file system, on the job's thread only.

use std::path::Path;
use std::sync::mpsc::Sender;

use super::super::App;
use crate::channel::Connection;
use crate::channel::protocol::{DiagnosticsOf, TextOf};
use crate::channel::server::Reply;

impl App {
    /// The channel's `text`: checked here, and the rows copied on a thread of its own. The
    /// selected window's region is that of `connection`'s space while it is away (ADR 0292).
    pub(in crate::app) fn agent_text(
        &mut self,
        connection: Connection,
        of: TextOf,
        reply: Sender<Reply>,
    ) {
        self.agent_log_often("text");
        let selected = matches!(of, TextOf::Region);
        let started = self.of_selected_for(connection, selected, |app| {
            let screen = |id, ask| app.terminal_screen(id, ask);
            crate::channel::text::start(&app.editor, &screen, of)
        });
        match started {
            Ok(job) => job.spawn(reply),
            Err(why) => {
                let _ = reply.send(Err(why));
            }
        }
    }

    /// The agent channel's `state`, with each buffer's language server named.
    pub(in crate::app) fn agent_state(&mut self, buffer_offset: usize) -> Reply {
        self.agent_log_often("state");
        let mut state = crate::channel::state::state(
            &self.editor,
            self.dispatcher.menu_name(),
            buffer_offset,
            (&|id| self.server_name(id), self.xrefs_server()),
        );
        // What a picture's header says, which only the app's views know (ADR 0231).
        self.images.add_to_state(&self.editor, &mut state);
        Ok(state)
    }

    /// The agent channel's `screen`: the frame as text, as an agent may see it (ADR 0294).
    pub(in crate::app) fn agent_screen(&mut self) -> Reply {
        self.agent_log_often("screen");
        let terminal = |id, ask| self.terminal_screen(id, ask);
        Ok(crate::channel::screen::screen(
            &self.editor,
            self.dispatcher.menu_name(),
            &terminal,
        ))
    }

    /// The agent channel's `diagnostics`: checked here and taken from the editor and the
    /// project's servers' reports of files no buffer holds, all shared, and answered on a
    /// thread of its own. With no buffer named, the selected one is that of `connection`'s space
    /// while it is away (ADR 0292).
    pub(in crate::app) fn agent_diagnostics(
        &mut self,
        connection: Connection,
        of: DiagnosticsOf,
        reply: Sender<Reply>,
    ) {
        self.agent_log_often("diagnostics");
        let selected = of.buffer.is_none();
        let started = self.of_selected_for(connection, selected, |app| {
            let files = |root: &Path| app.file_reports(root);
            let secret = crate::loader::file_may_hold_secrets;
            crate::channel::diagnostics::start(&app.editor, &files, secret, of)
        });
        match started {
            Ok(job) => job.spawn(reply),
            Err(why) => {
                let _ = reply.send(Err(why));
            }
        }
    }
}
