//! A run of a project's that the person hands to a native session (ADR 0361, step 12): it stands in the
//! conversation and waits for their next message as the output of a command from the composer does
//! (ADR 0374, section 4).
//!
//! Must not depend on: key presses, how a frame is drawn, or what is taken of a run; `runs::send` says that.
//!
//! - Nothing is sent. The person's own message takes it along, once its row in the composer said so, and one
//!   that may hold a secret waits for their `+`.
//! - The composer's draft stays as it is.

use super::shell::Handed;
use crate::app::App;
use crate::sessions::native::rows::{Goes, Shelled};
use crate::sessions::send::output::Output;
use crate::sessions::worker::SessionKey;

impl App {
    /// Puts the run that `handed` tells into native session `key`, as `row` shows it and `output` goes, and
    /// shows the session with point in its composer; or says why not.
    pub(in crate::app) fn hand_run_to(
        &mut self,
        key: SessionKey,
        handed: Handed,
        (row, output): (Shelled, &Output),
    ) -> Result<(), &'static str> {
        let native = (self.hosting.natives.map.get_mut(&key)).ok_or("That session is gone")?;
        let shell = &mut native.composing.shell;
        let before: Vec<u64> = shell.numbers_of(handed).collect();
        let stands =
            (shell.outputs_of(&before).map(|it| it.stands())).find(|stands| *stands != Goes::No);
        match stands {
            Some(Goes::Next) => return Err("This run goes with your next message already"),
            Some(_) => return Err("This run waits there already: + on its row sends it"),
            None => {}
        }
        let number = shell.takes_run(row, handed);
        let goes = shell.output_waits(number, output, native.driver);
        shell.shows_goes(number, goes);
        (self.editor).set_session_outputs_held(native.buffer, shell.held());
        self.sync_composer_commands();
        self.show_session(key);
        self.transcript_to_end(key);
        self.composer_go(key, true);
        self.request_redraw();
        Ok(())
    }
}
