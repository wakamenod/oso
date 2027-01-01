//! The outputs that wait for the person's next message across `oso-restart` (ADR 0374): the instance going
//! names each with its command's row, and the new one puts both back into its session.
//!
//! Must not depend on: key presses or how a frame is drawn; how the state writes and reads them is
//! the carry's.
//!
//! - Only one that goes with the next message is carried. One that is held, as it may hold a secret, stays
//!   behind with its row: the restart's question says how many, and so does the new instance.
//! - Its number is a new one, and the new instance has told the person nothing: a send stops until its
//!   row said what goes.
//! - The buffer with all the command wrote is not carried.

use super::Waiting;
use crate::app::App;
use crate::app::sessions::hosting::native::Native;
use crate::carry::native_outputs::CarriedOutput;
use crate::sessions::native::rows::{Goes, How, Kind, Shelled};
use crate::sessions::send::output::named;

/// The row of command `number` of `native`'s, wherever it stands.
fn row_of(native: &Native, number: u64) -> Option<&Shelled> {
    let placed = || {
        (native.rows.rows().iter().rev()).find_map(|row| match &row.kind {
            Kind::Shelled(command) if command.number == number => Some(&**command),
            _ => None,
        })
    };
    native.composing.shell.at_the_end(number).or_else(placed)
}

/// `waiting` as a restart carries it, of `native`, whose session's id is `id`.
fn carried(native: &Native, id: &str, waiting: &Waiting) -> Option<CarriedOutput> {
    let row = row_of(native, waiting.number)?;
    let How::Ended { well, said, millis } = &row.how else {
        return None;
    };
    Some(CarriedOutput {
        id: id.to_owned(),
        command: row.command.clone(),
        run: row.run,
        said: said.clone(),
        well: *well,
        millis: *millis,
        block: waiting.block.clone(),
        lines: row.lines.clone(),
        more: row.more,
    })
}

impl App {
    /// The outputs a restart carries, for a new instance that `takes` them. Any other refuses the
    /// restart while there is one, as it would drop it.
    pub(in crate::app) fn outputs_to_carry(
        &self,
        takes: bool,
    ) -> Result<Vec<CarriedOutput>, String> {
        let natives = &self.hosting.natives;
        let mut outputs = Vec::new();
        for (key, native) in natives.map.iter().chain(natives.aside.iter()) {
            let Some(session) = self.hosting.table.get(*key) else {
                continue;
            };
            let waits =
                (native.composing.shell.outputs.iter()).filter(|it| it.stands == Goes::Next);
            let count = waits.clone().count();
            if count > 0 && !takes {
                let name = (self.editor.buffer(native.buffer)).map_or("", |buffer| buffer.name());
                return Err(format!(
                    "cannot hand over {name}: the new oso does not take the output of {count} shell \
                     command(s) that goes with your next message; send it, or d on its row takes it out"
                ));
            }
            outputs.extend(waits.filter_map(|it| carried(native, session.id.as_str(), it)));
        }
        Ok(outputs)
    }

    /// How many outputs a restart leaves behind, as they may hold a secret.
    pub(in crate::app) fn outputs_held(&self) -> usize {
        let natives = &self.hosting.natives;
        (natives.map.values().chain(natives.aside.values()))
            .map(|native| native.composing.shell.held())
            .sum()
    }

    /// A restart's state carries `outputs`: each goes back now if the record is read, else as it is read.
    pub(in crate::app) fn native_outputs_carried(&mut self, outputs: Vec<CarriedOutput>) {
        self.hosting.natives.resuming.drafts.outputs = outputs;
        self.put_native_drafts_back();
    }

    /// Puts each output a restart's state carries back into its session, with its command's row. One whose
    /// session is not here is lost, which it says.
    pub(in crate::app::sessions::hosting::native) fn put_native_outputs_back(&mut self) {
        let outputs = std::mem::take(&mut self.hosting.natives.resuming.drafts.outputs);
        let mut lost = 0;
        for output in outputs {
            let session = (self.hosting.table.iter())
                .find(|session| session.id.as_str() == output.id && session.native);
            let key = session.map(|session| session.key);
            let native = key.and_then(|key| self.hosting.natives.map.get_mut(&key));
            let Some(native) = native else {
                lost += 1;
                continue;
            };
            let mut row = Shelled::new(0, output.command);
            row.run = output.run;
            row.lines = output.lines;
            row.more = output.more;
            row.goes = Goes::Next;
            row.how = How::Ended {
                well: output.well,
                said: output.said,
                millis: output.millis,
            };
            let name = named(&row.command, row.run);
            let shell = &mut native.composing.shell;
            let number = shell.comes_back(row);
            shell.outputs.push(Waiting {
                number,
                name,
                block: output.block,
                stands: Goes::Next,
            });
        }
        if lost > 0 {
            self.editor.message(format!(
                "oso-restart: the output of {lost} shell command(s) is lost: the session did not come back"
            ));
        }
        self.sync_composer_commands();
    }
}
