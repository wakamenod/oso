//! The bytes of the few calls that the helper makes to an Android emulator's interface, which are
//! gRPC's frames around protobuf's messages (ADR 0380, step 3), written and read by hand.
//!
//! Must not depend on: how they get there, or which emulator is spoken to.
//!
//! - What is read may be anything. A length is checked before there is room for it, and a picture
//!   counts only if its pixels are as many as its size says.
//! - A field that this does not know is passed over, as protobuf has it.

use std::io::{self, Read};
use std::ops::Range;

use oso_device::limits::{BYTES_PER_PIXEL, MAX_FRAME, MAX_SIDE};
use oso_device::message::Typed;

use crate::turn::Turn;

/// Bytes a pixel as they come: red, green, blue.
pub(super) const PIXEL: usize = 3;

/// The most bytes of a message with a picture: the pixels of the largest frame oso takes, and what
/// is said beside them.
pub(super) const MAX_PICTURE: usize = MAX_FRAME / BYTES_PER_PIXEL as usize * PIXEL + 1024;

/// The most bytes of a message with one picture to save, as a PNG.
pub(super) const MAX_PNG: usize = 64 << 20;

/// How hard the finger presses. Any number but 0 is a touch.
const PRESSURE: u32 = 1024;

/// What stands before a key's code: the page of keyboards in the tables that USB has.
const KEYBOARDS: u32 = 0x7_0000;
/// The code of the key with ` and ~, and of the left Shift.
const GRAVE: u8 = 53;
const LEFT_SHIFT: u8 = 0xe1;

/// The most bytes of any other message.
pub(super) const MAX_ANSWER: usize = 64 << 10;

/// `message` as gRPC sends it: not compressed, with its length.
pub(super) fn framed(message: &[u8]) -> Vec<u8> {
    let len = u32::try_from(message.len()).unwrap_or(u32::MAX);
    [&[0][..], &len.to_be_bytes(), message].concat()
}

/// Reads the next message from `from` into `into`, over what is there. False at the end.
///
/// # Errors
///
/// If it is compressed, longer than `most` or cut short, or cannot be read.
pub(super) fn next(from: &mut impl Read, into: &mut Vec<u8>, most: usize) -> io::Result<bool> {
    into.clear();
    let mut head = Vec::with_capacity(5);
    from.by_ref().take(5).read_to_end(&mut head)?;
    let len = match head[..] {
        [] => return Ok(false),
        [0, a, b, c, d] => u32::from_be_bytes([a, b, c, d]) as usize,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    if len > most {
        return Err(io::ErrorKind::InvalidData.into());
    }
    into.reserve_exact(len);
    if from.by_ref().take(len as u64).read_to_end(into)? < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(true)
}

/// Asks for pictures that fit in `width` × `height`, red, green and blue.
pub(super) fn pictures((width, height): (u32, u32)) -> Vec<u8> {
    [number(1, 2), number(3, width), number(4, height)].concat()
}

/// The PNG in `message`, the answer to a call for one picture at the screen's own size, which asks for
/// nothing in particular. `None` if there is none.
pub(super) fn png(message: &[u8]) -> Option<&[u8]> {
    let mut png = None;
    let mut fields = Fields(message);
    while let Some((field, value)) = fields.next()? {
        if let (4, Value::Bytes(bytes)) = (field, value) {
            png = Some(bytes);
        }
    }
    png.filter(|png| png.starts_with(b"\x89PNG\r\n\x1a\n"))
}

/// Asks the emulator to shut down, as closing its window does.
pub(super) fn shut_down() -> Vec<u8> {
    number(1, 5)
}

/// The finger is at `x` and `y`, in pixels of the screen as it is not turned, and `down` or not.
pub(super) fn finger((x, y): (u32, u32), down: bool) -> Vec<u8> {
    let pressure = if down { PRESSURE } else { 0 };
    let touch = [number(1, x), number(2, y), number(4, pressure)].concat();
    bytes(2, &bytes(1, &touch))
}

/// The key of this name goes down and up again.
pub(super) fn pressed(name: &str) -> Vec<u8> {
    bytes(1, &[number(2, 2), bytes(4, name.as_bytes())].concat())
}

/// A whole press of `key` as messages, in their order: what is held goes down, the key goes down and up, and
/// what is held comes up.
pub(super) fn typed(key: Typed) -> Vec<Vec<u8>> {
    let event = |goes_up: u32, code: u8| {
        let code = KEYBOARDS | u32::from(code);
        bytes(1, &[number(2, goes_up), number(3, code)].concat())
    };
    if key.code() == GRAVE {
        // Its code does not arrive, and its two signs do by their names. Whatever else is held stays held.
        let shift = key.held().any(|code| code == LEFT_SHIFT);
        let name = pressed(if shift { "~" } else { "`" });
        let held: Vec<u8> = key.held().filter(|code| *code != LEFT_SHIFT).collect();
        let down = held.iter().map(|code| event(0, *code));
        let up = held.iter().rev().map(|code| event(1, *code));
        return down.chain([name]).chain(up).collect();
    }
    let down = key.held().chain([key.code()]).map(|code| event(0, code));
    let up = [key.code()].into_iter().chain(key.held().rev());
    down.chain(up.map(|code| event(1, code))).collect()
}

/// Puts `text` on the device's clipboard.
pub(super) fn clip(text: &str) -> Vec<u8> {
    bytes(1, text.as_bytes())
}

/// The width and height of the screen as it is not turned, which `message` with a [`png`] says.
pub(super) fn screen(message: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = png_size(png(message)?)?;
    let (mut turn, mut fields) = (Turn::None, Fields(message));
    while let Some((field, value)) = fields.next()? {
        if let (1, Value::Bytes(format)) = (field, value) {
            turn = size_of(format)?.1;
        }
    }
    Some(match turn {
        Turn::None | Turn::Half => (width, height),
        Turn::Left | Turn::Right => (height, width),
    })
}

/// Asks for the angles that the device's own sensor has.
pub(super) fn angles_asked() -> Vec<u8> {
    number(1, 1)
}

/// Sets them, in degrees around the three axes. The last is the one through the screen.
pub(super) fn angles_set(angles: [f32; 3]) -> Vec<u8> {
    let floats = angles.map(f32::to_le_bytes).concat();
    [number(1, 1), bytes(3, &bytes(1, &floats))].concat()
}

/// The angles in `message`, the answer to [`angles_asked`].
pub(super) fn angles(message: &[u8]) -> Option<[f32; 3]> {
    values(message)?.try_into().ok()
}

/// The device's first hinge, as the interface numbers what a person can do to it.
const HINGE: u32 = 10;

/// Asks how far that hinge is open.
pub(super) fn hinge_asked() -> Vec<u8> {
    number(1, HINGE)
}

/// Opens it so far, in degrees. 0 is closed.
pub(super) fn hinge_set(angle: f32) -> Vec<u8> {
    [number(1, HINGE), bytes(3, &bytes(1, &angle.to_le_bytes()))].concat()
}

/// The angle in `message`, the answer to [`hinge_asked`].
pub(super) fn hinge(message: &[u8]) -> Option<f32> {
    values(message)?.first().copied()
}

/// The numbers in `message`, an answer about one thing of the device's body.
fn values(message: &[u8]) -> Option<Vec<f32>> {
    let part = |of: &'_ [u8], wanted: u64| {
        let (mut found, mut fields) = (None, Fields(of));
        while let Some((field, value)) = fields.next()? {
            if let (true, Value::Bytes(bytes)) = (field == wanted, value) {
                found = Some(bytes.to_vec());
            }
        }
        found
    };
    let floats = part(&part(message, 3)?, 1)?;
    let (floats, []) = floats.as_chunks::<4>() else {
        return None;
    };
    let values: Vec<f32> = floats.iter().copied().map(f32::from_le_bytes).collect();
    values
        .iter()
        .all(|value| value.is_finite())
        .then_some(values)
}

/// The width and height of a PNG, which its first part says.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let side = |at: usize| {
        let side = u32::from_be_bytes(*png.get(at..)?.first_chunk()?);
        (1..=MAX_SIDE).contains(&side).then_some(side)
    };
    (png.get(12..16)? == b"IHDR").then_some(())?;
    Some((side(16)?, side(20)?))
}

/// Whether `status`, what the emulator says of itself, says that its device has started; `None` if
/// it is no such message.
pub(super) fn has_started(status: &[u8]) -> Option<bool> {
    let mut started = false;
    let mut fields = Fields(status);
    while let Some((field, value)) = fields.next()? {
        if let (3, Value::Number(is)) = (field, value) {
            started = is != 0;
        }
    }
    Some(started)
}

/// The width and height of the whole screen, which `status`, what the emulator says of itself, lists with its hardware;
/// `None` if it does not.
pub(super) fn whole_screen(status: &[u8]) -> Option<(u32, u32)> {
    let (mut size, mut fields) = ([None; 2], Fields(status));
    while let Some((field, value)) = fields.next()? {
        let (5, Value::Bytes(entries)) = (field, value) else {
            continue;
        };
        let mut entries = Fields(entries);
        while let Some((_, entry)) = entries.next()? {
            let Value::Bytes(entry) = entry else {
                continue;
            };
            let (mut key, mut said, mut fields) = (&[][..], &[][..], Fields(entry));
            while let Some((field, value)) = fields.next()? {
                match (field, value) {
                    (1, Value::Bytes(name)) => key = name,
                    (2, Value::Bytes(value)) => said = value,
                    _ => {}
                }
            }
            let side = match key {
                b"hw.lcd.width" => 0,
                b"hw.lcd.height" => 1,
                _ => continue,
            };
            let said: u32 = std::str::from_utf8(said).ok()?.parse().ok()?;
            size[side] = Some(said).filter(|side| (1..=MAX_SIDE).contains(side));
        }
    }
    size[0].zip(size[1])
}

/// A picture's size, how the screen is turned to be seen so, and where its pixels are in its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) turn: Turn,
    /// The part of the screen that it shows while the device is folded.
    pub(super) part: Option<Part>,
    pub(super) pixels: Range<usize>,
}

/// A part of the screen as it is not turned, in its own pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) at: (u32, u32),
    pub(super) size: (u32, u32),
}

/// The picture in `message`, if there is a whole one.
pub(super) fn picture(message: &[u8]) -> Option<Picture> {
    let (mut size, mut turn, mut part, mut pixels) = ((0, 0), Turn::None, None, 0..0);
    let mut fields = Fields(message);
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (1, Value::Bytes(format)) => (size, turn, part) = size_of(format)?,
            (4, Value::Bytes(bytes)) => {
                let end = message.len() - fields.0.len();
                pixels = end - bytes.len()..end;
            }
            _ => {}
        }
    }
    let side = |side: u64| {
        let side = u32::try_from(side).ok();
        side.filter(|side| (1..=MAX_SIDE).contains(side))
            .map(|side| side as usize)
    };
    let (width, height) = (side(size.0)?, side(size.1)?);
    (pixels.len() == width * height * PIXEL).then_some(Picture {
        width,
        height,
        turn,
        part,
        pixels,
    })
}

/// Whether the one picture in `message`, the answer to a call for it, is of a folded device.
pub(super) fn is_folded(message: &[u8]) -> bool {
    let mut fields = Fields(message);
    while let Some(Some((field, value))) = fields.next() {
        if let (1, Value::Bytes(format)) = (field, value) {
            return size_of(format).is_some_and(|(_, _, part)| part.is_some());
        }
    }
    false
}

/// The part of the screen that a folded device shows, if `folded` names one.
fn part_of(folded: &[u8]) -> Option<Part> {
    let (mut numbers, mut fields) = ([0; 4], Fields(folded));
    while let Some((field, value)) = fields.next()? {
        if let (field @ 1..=4, Value::Number(number)) = (field, value) {
            numbers[usize::try_from(field).ok()? - 1] = u32::try_from(number)
                .ok()
                .filter(|&number| number <= MAX_SIDE)?;
        }
    }
    let [width, height, x, y] = numbers;
    (width > 0 && height > 0).then_some(Part {
        at: (x, y),
        size: (width, height),
    })
}

/// The width and height that a picture's format names, how the screen is turned, and the part of it that a folded
/// device shows.
fn size_of(format: &[u8]) -> Option<((u64, u64), Turn, Option<Part>)> {
    let (mut size, mut turn, mut part) = ((0, 0), Turn::None, None);
    let mut fields = Fields(format);
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (2, Value::Bytes(rotation)) => turn = turn_of(rotation)?,
            (3, Value::Number(width)) => size.0 = width,
            (4, Value::Number(height)) => size.1 = height,
            (7, Value::Bytes(folded)) => part = part_of(folded),
            _ => {}
        }
    }
    Some((size, turn, part))
}

/// How the screen was turned for a picture whose format has this `rotation`, as a trial showed it.
fn turn_of(rotation: &[u8]) -> Option<Turn> {
    let (mut turn, mut fields) = (Turn::None, Fields(rotation));
    while let Some((field, value)) = fields.next()? {
        if let (1, Value::Number(number)) = (field, value) {
            turn = match number {
                1 => Turn::Left,
                2 => Turn::Half,
                3 => Turn::Right,
                _ => Turn::None,
            };
        }
    }
    Some(turn)
}

/// The field `field` with this number, or nothing for 0, which goes without saying.
fn number(field: u8, value: u32) -> Vec<u8> {
    if value == 0 {
        return Vec::new();
    }
    let mut bytes = vec![field << 3];
    varint(value, &mut bytes);
    bytes
}

/// The field `field` with these bytes.
fn bytes(field: u8, value: &[u8]) -> Vec<u8> {
    let mut bytes = vec![field << 3 | 2];
    varint(u32::try_from(value.len()).unwrap_or(u32::MAX), &mut bytes);
    bytes.extend(value);
    bytes
}

fn varint(value: u32, into: &mut Vec<u8>) {
    let mut left = value;
    while left > 0x7f {
        into.push(left.to_le_bytes()[0] | 0x80);
        left >>= 7;
    }
    into.push(left.to_le_bytes()[0]);
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// Of a kind that nothing here is of.
    Other,
}

/// A message's fields, one after another.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    /// The next one: `Some(None)` at the end, `None` if the bytes are no message.
    #[expect(clippy::option_option, reason = "`?` passes on what is no message")]
    fn next(&mut self) -> Option<Option<(u64, Value<'a>)>> {
        if self.0.is_empty() {
            return Some(None);
        }
        let tag = self.varint()?;
        let value = match tag & 7 {
            0 => Value::Number(self.varint()?),
            1 => self.take(8).map(|_| Value::Other)?,
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                Value::Bytes(self.take(len)?)
            }
            5 => self.take(4).map(|_| Value::Other)?,
            _ => return None,
        };
        Some(Some((tag >> 3, value)))
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let byte = *self.take(1)?.first()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }
}

#[cfg(test)]
pub(super) mod tests;
