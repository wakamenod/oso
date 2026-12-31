//! One helper's turn on oso's side (ADR 0357, step 2): its hello, its frames' size and memory, and
//! each frame, copied out and given back.
//!
//! Must not depend on: how a helper is started, or started again; it reads one channel.
//!
//! - oso makes the memory only for a size within the limits, which a [`Layout`] always is.
//! - The helper tells a size as it has a frame of it, so each size has a time for its first frame.
//!   A bound that runs already is kept: sizes one after another do not put a frame off.
//! - Whatever is written holds [`Shared`]'s lock for it, as touches are written from another
//!   thread.
//! - A place goes back as soon as its frame is copied, so an honest helper never writes where oso
//!   reads. A hostile one can, and only makes wrong pixels.
//! - A helper that went is known by what is read, never by a write that fails: what it said last,
//!   with its reason, is still to be read then.
//! - The bytes of the frame before are used again when nobody holds it any more.

use std::io;
use std::os::fd::AsFd;
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use oso_platform::control::ControlStream;
use oso_platform::shared_map::SharedMap;

use super::{End, Frame, Shared, State, Turn, Why};
use crate::channel::Channel;
use crate::limits::Layout;
use crate::message::{PROTOCOL_VERSION, Told};

/// Serves the helper at the other end of `stream`, whose first frame must come by `first`, until
/// it ends or must be ended.
pub(super) fn serve(shared: &Shared, stream: ControlStream, first: Instant) -> Turn {
    match serving(shared, stream, first) {
        Ok(turn) => turn,
        Err(error) => Turn::Again(match error.kind() {
            // The one bound besides a begun message's is the first frame's.
            io::ErrorKind::TimedOut => Why::NoFrame,
            io::ErrorKind::InvalidData => Why::Wrong,
            _ => Why::Died,
        }),
    }
}

fn serving(shared: &Shared, stream: ControlStream, first: Instant) -> io::Result<Turn> {
    let channel = Channel::new(stream)?;
    match channel.told(Some(first))? {
        Told::Hello { version } if version == PROTOCOL_VERSION => {}
        Told::Hello { .. } => return Ok(Turn::Over(End::Mismatch)),
        _ => return Ok(Turn::Again(Why::Wrong)),
    }
    shared.change(|seen| seen.greeted = true);
    shared.tells_size();
    let mut until = Some(first);
    let mut memory: Option<(Layout, SharedMap)> = None;
    let mut spare = Vec::new();
    loop {
        match channel.told(until)? {
            Told::Size(layout) => {
                // The old memory goes first: one device has one.
                drop(memory.take());
                let Ok(map) = SharedMap::create(layout.memory_len()) else {
                    return Ok(Turn::Again(Why::NoMemory));
                };
                let len = u32::try_from(map.len()).map_err(io::Error::other)?;
                {
                    let _writes = shared.writes.lock().unwrap_or_else(PoisonError::into_inner);
                    unless_it_went(channel.give_memory(len, map.as_fd()))?;
                }
                memory = Some((layout, map));
                until.get_or_insert_with(|| Instant::now() + shared.times.first_frame);
            }
            Told::Frame { place } => {
                let Some((layout, map)) = &memory else {
                    return Ok(Turn::Again(Why::Wrong));
                };
                let start = layout.start_of(place);
                if start
                    .and_then(|start| map.copy_out(start, layout.frame_len(), &mut spare))
                    .is_none()
                {
                    return Ok(Turn::Again(Why::Wrong));
                }
                {
                    let _writes = shared.writes.lock().unwrap_or_else(PoisonError::into_inner);
                    unless_it_went(channel.free(place))?;
                }
                spare = publish(shared, *layout, std::mem::take(&mut spare));
                until = None;
            }
            Told::Hands(takes) => shared.change(|seen| seen.hands = Some(takes)),
            // One too many, which no key waits for, is nothing.
            Told::Typed => shared.change(|seen| seen.keys = seen.keys.saturating_sub(1)),
            Told::Elements { search, part } => {
                if shared.found(search, part).is_err() {
                    return Ok(Turn::Again(Why::Wrong));
                }
            }
            Told::Still { search, at, there } => {
                if shared.looked(search, at, there).is_err() {
                    return Ok(Turn::Again(Why::Wrong));
                }
            }
            Told::Names { look, part } => {
                if shared.named(look, part).is_err() {
                    return Ok(Turn::Again(Why::Wrong));
                }
            }
            Told::NameStill { look, at, there } => {
                if shared.name_looked(look, at, there).is_err() {
                    return Ok(Turn::Again(Why::Wrong));
                }
            }
            Told::TextOver { look, how } => {
                if shared.text_over(look, how).is_err() {
                    return Ok(Turn::Again(Why::Wrong));
                }
            }
            Told::Handed { number, on } => shared.was_handed(number, on),
            Told::Off => return Ok(Turn::Over(End::Off)),
            Told::Gone => return Ok(Turn::Over(End::Gone)),
            Told::Missing(name) => return Ok(Turn::Over(End::Missing(name))),
            Told::Failed(why) => return Ok(Turn::Again(Why::Said(why))),
            Told::Hello { .. } => return Ok(Turn::Again(Why::Wrong)),
        }
    }
}

/// How a write to the helper went. That the helper is gone is no error here: the next reads give what it
/// said before, and then the end.
fn unless_it_went(wrote: io::Result<()>) -> io::Result<()> {
    match wrote {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::NotConnected
            ) =>
        {
            Ok(())
        }
        wrote => wrote,
    }
}

/// Makes `pixels` the newest frame, and gives the bytes of the one before to write in again, if
/// nobody holds it.
fn publish(shared: &Shared, layout: Layout, pixels: Vec<u8>) -> Vec<u8> {
    let before = shared.change(|seen| {
        seen.version += 1;
        seen.state = State::Live;
        seen.newest.replace(Arc::new(Frame {
            version: seen.version,
            layout,
            pixels,
        }))
    });
    before
        .and_then(Arc::into_inner)
        .map_or_else(Vec::new, |frame| frame.pixels)
}
