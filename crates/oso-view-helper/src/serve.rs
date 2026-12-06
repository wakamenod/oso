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
use oso_view::message::{PROTOCOL_VERSION, Reply, Request};

use crate::decode;

/// Exit code: descriptor 3 is not the channel.
pub(crate) const NO_CHANNEL: u8 = 2;
/// Exit code: the sandbox could not be entered, so nothing may be decoded.
pub(crate) const NO_SANDBOX: u8 = 3;
/// Exit code: the first message was not a mapping that could be opened.
pub(crate) const NO_MAPPING: u8 = 4;
/// Exit code: the first message speaks another version of the protocol: oso and this helper
/// are of different builds.
pub(crate) const WRONG_VERSION: u8 = 5;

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
    let mut map = match hello(&channel) {
        Ok(map) => map,
        Err(code) => return ExitCode::from(code),
    };
    // The animation kept between requests: this process's alone, so a new helper starts clean.
    let mut kept = None;
    while let Ok((request, fd)) = channel.receive_request() {
        let reply = match request {
            // A second mapping is a peer that does not follow the protocol.
            Request::Hello { .. } => return ExitCode::from(NO_MAPPING),
            Request::Probe { id } => decode::probe(id, fd, &mut kept),
            Request::Decode {
                id,
                max_width,
                max_height,
                frame,
            } => decode::decode(
                id,
                fd,
                (max_width, max_height, frame),
                map.bytes_mut(),
                &mut kept,
            ),
        };
        if channel.send_reply(&reply).is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

/// The mapping the first message brings, opened, once [`Reply::Ready`] is sent for it; else
/// the exit code that says why not.
fn hello(channel: &Channel) -> Result<SharedMapWriter, u8> {
    let (request, fd) = channel.receive_request().map_err(|_| NO_MAPPING)?;
    let Request::Hello { version, map_len } = request else {
        return Err(NO_MAPPING);
    };
    if version != PROTOCOL_VERSION {
        return Err(WRONG_VERSION);
    }
    let len = usize::try_from(map_len).map_err(|_| NO_MAPPING)?;
    if len != MAP_LEN {
        return Err(NO_MAPPING);
    }
    let map = SharedMapWriter::open(fd, len).map_err(|_| NO_MAPPING)?;
    channel.send_reply(&Reply::Ready).map_err(|_| NO_MAPPING)?;
    Ok(map)
}
