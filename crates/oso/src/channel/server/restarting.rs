//! A request caught as the channel stops for `oso-restart` (ADR 0281, section 5): one read but
//! not yet handed to the UI did not run, and is answered so, rather than having its connection
//! cut with no word. `oso mcp` holds it for the instance that takes over.
//!
//! Must not depend on: editor state.
//!
//! - Only a stop for a restart answers; any other stop closes the connection as before.
//! - A request already handed to the UI gets no answer when the stop cuts its wait: it may
//!   have run, which `oso mcp` tells its agent.
//! - A request still on its way when the reader saw the stop gets no answer either, and reads
//!   as one that may have run.

use std::io::Write;
use std::sync::atomic::Ordering;

use oso_platform::control::ControlStream;

use super::super::protocol;
use super::super::wire::{RESTARTING, failure};
use super::Shared;

/// Answers `text`, a request read but not handed on, that it did not run, if the channel
/// stops for a restart. What fails to be written is the client's: it reads the end.
pub(super) fn answer(text: &str, writer: &mut ControlStream, shared: &Shared) {
    if !shared.restarting.load(Ordering::Acquire) {
        return;
    }
    let id = match protocol::parse(text) {
        Ok(request) => request.id,
        Err(bad) => bad.id,
    };
    let _ = writeln!(writer, "{}", failure(&id, RESTARTING));
}
