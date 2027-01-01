//! Measuring the columns of a CSV buffer (ADR 0384, step 3): its whole text is read on `oso-tables`, from a
//! copy, once for each way it is read.
//!
//! Must not depend on: files or how a frame is drawn; it reads only the copy it is given.

use std::thread;

use oso_core::buffer::{self, Buffer, BufferId, Column, Unmeasured};

use super::{App, UserEvent};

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
}
