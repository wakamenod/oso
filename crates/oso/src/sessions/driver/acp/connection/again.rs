//! What an earlier oso wrote on a connection, remembered as if this one had (ADR 0341, step 7.4).
//!
//! Must not depend on: threads, files, processes or the UI.

use super::super::ask;
use super::super::ask::AnswerKind;
use super::super::written::Written;
use super::{Connection, PICKED, Request, Sent};

impl Connection {
    /// The oso before wrote `written`, after the lines read so far.
    pub fn wrote(&mut self, written: &Written) {
        match written {
            Written::Open(opening) => {
                self.last = self.last.max(opening.number);
                self.sent.insert(opening.number, Sent::Open);
            }
            Written::Request { number, what, .. } => {
                if *number < PICKED {
                    self.last = self.last.max(*number);
                }
                if *what == Sent::Prompt {
                    self.refused = 0;
                }
                self.sent.insert(*number, *what);
            }
            Written::Answer { id, option } => {
                let Some(request) = self.close(id) else {
                    return;
                };
                if let Request::Ask(asked) = &request {
                    let refused = match option {
                        Some(option) => !allows(&asked.ask, option),
                        // As the turn was cancelled; else nothing else could refuse it.
                        None => self.cancelling.is_none(),
                    };
                    self.refused += usize::from(refused);
                }
            }
            Written::Cancel(session) => {
                if self.prompted() {
                    self.cancelling = Some(session.clone());
                }
            }
            Written::Other => {}
        }
    }

    /// Whether nothing of oso's waits for an answer but what a running session may: its prompt, a set of an
    /// option, or a request of the agent's own.
    pub fn settled(&self) -> bool {
        (self.sent.values()).all(|sent| matches!(sent, Sent::Prompt | Sent::Set | Sent::Other))
    }
}

/// Whether `option` of `ask` lets the call run.
fn allows(ask: &ask::Ask, option: &str) -> bool {
    (ask.answers.read.iter())
        .any(|answer| answer.id == option && answer.kind == AnswerKind::AllowOnce)
}
