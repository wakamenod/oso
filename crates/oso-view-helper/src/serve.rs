//! The helper's life: take the channel, load the decoders, enter the sandbox, open the mapping,
//! then answer requests one at a time until oso closes the channel (ADR 0231).
//!
//! Must not depend on: nothing in this crate is above it; it is the helper's top.
//!
//! - The channel is its descriptor 3 on Unix, a socket its own user holds, and on Windows its
//!   standard input and output, which must be pipes (ADR 0251). Anything else stops it.
//! - On Windows oso has started it in its sandbox already, and entering only checks that it
//!   is there.
//! - Its one argument says its role: none for pictures, in the `pure-computation` sandbox, and
//!   `pdf` for PDFs, in the fonts sandbox (step 5). Each refuses the other's requests and
//!   formats. Any other argument is another build's: it stops as for another protocol.
//! - Only what the role needs is loaded before the sandbox, on data made in the helper: no byte
//!   of a file oso passes is read before the sandbox is entered, and none at all if it cannot be.

use std::fs::File;
use std::process::ExitCode;

use oso_platform::sandbox::{self, Profile};
use oso_platform::shared_map::SharedMapWriter;
use oso_view::channel::Channel;
use oso_view::limits::MAP_LEN;
use oso_view::message::{PROTOCOL_VERSION, Refusal, Reply, Request};

use crate::decode;

/// Exit code: descriptor 3, or on Windows the standard streams, are not the channel.
pub(crate) const NO_CHANNEL: u8 = 2;
/// Exit code: the sandbox could not be entered, so nothing may be decoded.
pub(crate) const NO_SANDBOX: u8 = 3;
/// Exit code: the first message was not a mapping that could be opened.
pub(crate) const NO_MAPPING: u8 = 4;
/// Exit code: the first message speaks another version of the protocol, or the helper was given
/// an argument it does not know: oso and this helper are of different builds.
pub(crate) const WRONG_VERSION: u8 = 5;

/// What this helper answers for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Pictures,
    Pdfs,
}

/// The role its arguments give, if they give one it knows.
fn role() -> Option<Role> {
    let mut args = std::env::args_os().skip(1);
    let role = match args.next() {
        None => Role::Pictures,
        Some(arg) if arg == "pdf" => Role::Pdfs,
        Some(_) => return None,
    };
    args.next().is_none().then_some(role)
}

/// Runs the helper. Its exit code says why it stopped; 0 when oso closed the channel.
pub(crate) fn run() -> ExitCode {
    // First, while this process has one thread: on Unix the descriptor is close-on-exec from
    // here on.
    let Ok(channel) = channel() else {
        return ExitCode::from(NO_CHANNEL);
    };
    let Some(role) = role() else {
        return ExitCode::from(WRONG_VERSION);
    };
    let profile = match role {
        Role::Pictures => {
            decode::warm_up();
            Profile::PureComputation
        }
        Role::Pdfs => {
            pdf_warm_up();
            Profile::Fonts
        }
    };
    if sandbox::enter(profile).is_err() {
        return ExitCode::from(NO_SANDBOX);
    }
    let mut map = match hello(&channel) {
        Ok(map) => map,
        Err(code) => return ExitCode::from(code),
    };
    // What is kept between requests, the animation or the PDF: this process's alone, so a new
    // helper starts clean.
    let mut kept = None;
    let mut open = None;
    while let Ok((request, passed)) = channel.receive_request() {
        let file = File::from(passed);
        let reply = match (role, request) {
            // A second mapping is a peer that does not follow the protocol.
            (_, Request::Hello { .. }) => return ExitCode::from(NO_MAPPING),
            (Role::Pictures, Request::Probe { id }) => decode::probe(id, file, &mut kept),
            (
                Role::Pictures,
                Request::Decode {
                    id,
                    max_width,
                    max_height,
                    frame,
                },
            ) => decode::decode(
                id,
                file,
                (max_width, max_height, frame),
                map.bytes_mut(),
                &mut kept,
            ),
            // A PDF's requests are not the picture role's; each has an id, as only the hello,
            // matched above, has none.
            (Role::Pictures, request) => Reply::Refused {
                id: request.id().unwrap_or(0),
                refusal: Refusal::Unknown,
            },
            (Role::Pdfs, request) => pdf_answer(request, file, map.bytes_mut(), &mut open),
        };
        if channel.send_reply(&reply).is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
fn pdf_warm_up() {
    crate::pdf::warm_up();
}

/// No system but macOS reads PDFs here; nor has it a sandbox, so no request follows.
#[cfg(not(target_os = "macos"))]
const fn pdf_warm_up() {}

#[cfg(target_os = "macos")]
fn pdf_answer(
    request: Request,
    file: File,
    out: &mut [u8],
    open: &mut Option<crate::pdf::Open>,
) -> Reply {
    crate::pdf::answer(request, file.into(), out, open)
}

#[cfg(not(target_os = "macos"))]
fn pdf_answer(request: Request, _file: File, _out: &mut [u8], _open: &mut Option<()>) -> Reply {
    Reply::Refused {
        id: request.id().unwrap_or(0),
        refusal: Refusal::Unknown,
    }
}

/// The channel to oso: the control stream it passed as descriptor 3.
#[cfg(unix)]
fn channel() -> std::io::Result<Channel> {
    oso_platform::control::ControlStream::inherited().map(Channel::new)
}

/// The channel to oso: the pipes it started this process with as its standard input and
/// output.
#[cfg(windows)]
fn channel() -> std::io::Result<Channel> {
    let (reader, writer) = oso_platform::helper_pipe::from_std_streams()?;
    Ok(Channel::new(reader, writer))
}

/// The mapping the first message brings, opened, once [`Reply::Ready`] is sent for it; else
/// the exit code that says why not.
fn hello(channel: &Channel) -> Result<SharedMapWriter, u8> {
    let (request, section) = channel.receive_request().map_err(|_| NO_MAPPING)?;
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
    let map = SharedMapWriter::open(section, len).map_err(|_| NO_MAPPING)?;
    channel.send_reply(&Reply::Ready).map_err(|_| NO_MAPPING)?;
    Ok(map)
}
