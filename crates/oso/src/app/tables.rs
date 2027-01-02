//! What reads the whole text of a CSV buffer (ADR 0384), on `oso-tables` and from a copy: measuring its columns,
//! once for each way it is read (step 3), and listing its rows in another order or some of them (step 7,
//! [`lister`]).
//!
//! Must not depend on: files or how a frame is drawn; it reads only the copy it is given.

mod lister;

use std::thread;

use oso_core::buffer::{self, Buffer, BufferId, Column, Unmeasured};

use super::{App, UserEvent};
pub(super) use lister::{Answer, Lister};

/// What was measured, and of which text.
#[derive(Debug)]
pub(crate) struct Measured {
    buffer: BufferId,
    text: Unmeasured,
    columns: Vec<Column>,
}

impl App {
    /// Measures the tables that ask for it, each on a thread of its own.
    pub(super) fn measure_tables(&mut self) {
        let ids: Vec<BufferId> = (self.editor.buffers())
            .filter(|(_, buffer)| buffer.shows_table())
            .map(|(id, _)| id)
            .chain(self.editor.table_lists())
            .collect();
        for id in ids {
            let text = self.editor.buffer_mut(id).and_then(Buffer::take_unmeasured);
            let Some(text) = text else {
                continue;
            };
            let waker = self.waker.clone();
            let spawned = thread::Builder::new()
                .name("oso-tables".into())
                .spawn(move || {
                    let columns = buffer::measure(&text);
                    waker.send(UserEvent::TableMeasured(Measured {
                        buffer: id,
                        text,
                        columns,
                    }));
                });
            // Without it the columns have the widths of the lines that were in view.
            if let Err(e) = spawned {
                self.editor.error(format!(
                    "Cannot measure a table: cannot start a thread: {e}"
                ));
            }
        }
    }

    /// Takes the columns of a table, if its buffer is still read in the same way.
    pub(super) fn table_measured(&mut self, measured: Measured) {
        let Measured {
            buffer,
            text,
            columns,
        } = measured;
        let taken = (self.editor.buffer_mut(buffer))
            .is_some_and(|buffer| buffer.take_measured(&text, columns));
        if taken {
            self.request_redraw();
        }
    }

    /// After an event: has the lists made that commands asked for, and stops what is wanted no more.
    pub(super) fn sync_table_lists(&mut self) {
        for (list, ask) in self.editor.take_list_asks() {
            let Some(ask) = ask else {
                self.table_lister.drop_of(list);
                continue;
            };
            let waker = self.waker.clone();
            let asked = (self.table_lister).ask(list, ask, move |answer| {
                waker.send(UserEvent::TableListed(answer));
            });
            if let Err(e) = asked {
                self.editor.stop_listing();
                self.editor
                    .error(format!("Cannot list a table: cannot start a thread: {e}"));
            }
        }
    }

    /// Shows the rows of a list, if they are still wanted.
    pub(super) fn table_listed(&mut self, answer: Answer) {
        if let Some(Answer { list, rows, .. }) = self.table_lister.take(answer) {
            self.editor.rows_listed(list, rows);
            self.request_redraw();
        }
    }
}
