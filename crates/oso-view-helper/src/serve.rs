//! The helper's life: take the channel, load the decoders, enter the sandbox, open the mapping,
//! then answer requests one at a time until oso closes the channel (ADR 0231).
//!
//! Must not depend on: nothing in this crate is above it; it is the helper's top.

use std::process::ExitCode;

use oso_platform::control::ControlStream;
use oso_platform::sandbox;
use oso_platform::shared_map::SharedMapWriter;
use oso_view::channel::Channel;
use oso_view::limits::MAP_LEN;
use oso_view::message::{Reply, Request};

use crate::decode;

/// Exit code: descriptor 3 is not the channel.
pub(crate) const NO_CHANNEL: u8 = 2;
/// Exit code: the sandbox could not be entered, so nothing may be decoded.
pub(crate) const NO_SANDBOX: u8 = 3;
/// Exit code: the first message was not a mapping that could be opened.
pub(crate) const NO_MAPPING: u8 = 4;

/// Runs the helper. Its exit code says why it stopped; 0 when oso closed the channel.
pub(crate) fn run() -> ExitCode {
    // First, while this process has one thread: the descriptor is close-on-exec from here on.
    let Ok(stream) = ControlStream::inherited() else {
        return ExitCode::from(NO_CHANNEL);
    };
    decode::warm_up();
    if sandbox::enter().is_err() {
        return ExitCode::from(NO_SANDBOX);
    }
    let channel = Channel::new(stream);
    let Some(mut map) = hello(&channel) else {
        return ExitCode::from(NO_MAPPING);
    };
    while let Ok((request, fd)) = channel.receive_request() {
        let reply = match request {
            // A second mapping is a peer that does not follow the protocol.
            Request::Hello { .. } => return ExitCode::from(NO_MAPPING),
            Request::Probe { id } => decode::probe(id, fd),
            Request::Decode {
                id,
                max_width,
                max_height,
                frame,
            } => decode::decode(id, fd, (max_width, max_height, frame), map.bytes_mut()),
        };
        if channel.send_reply(&reply).is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

/// The mapping the first message brings, opened, once [`Reply::Ready`] is sent for it.
fn hello(channel: &Channel) -> Option<SharedMapWriter> {
    let (request, fd) = channel.receive_request().ok()?;
    let Request::Hello { map_len } = request else {
        return None;
    };
    let len = usize::try_from(map_len).ok()?;
    if len != MAP_LEN {
        return None;
    }
    let map = SharedMapWriter::open(fd, len).ok()?;
    channel.send_reply(&Reply::Ready).ok()?;
    Some(map)
}
