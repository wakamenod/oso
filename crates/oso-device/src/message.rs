//! What oso and the device helper say to each other (ADR 0357, steps 2 to 7), and its bytes.
//!
//! Must not depend on: `channel` or `client`; plain data.
//!
//! - A message is its length, 4 bytes, then a tag byte and its fields, all little-endian. The
//!   length counts the tag and the fields, and is at most [`MAX_MESSAGE`].
//! - The helper speaks first: [`Told::Hello`], then [`Told::Size`]. oso answers each size with
//!   [`Asked::Memory`], which alone brings a descriptor. All its places are the helper's then.
//! - The helper writes a frame into a place it has and says so with [`Told::Frame`]; the place is
//!   oso's until [`Asked::Free`] gives it back. With none left the helper waits, and the frames
//!   meanwhile are not sent.
//! - When a device turns, its frames have another size, and the helper says it. From then on it
//!   writes nothing, and a [`Asked::Free`] that still comes is of the old memory, until the new
//!   memory comes. It says no other size before that.
//! - oso's touches name a point of the picture as it was sent, turned with the device. The helper
//!   says with [`Told::Hands`] whether the device takes them; before that oso sends none.
//! - A key is a whole press in one message, [`Asked::Key`]. The helper answers each with one
//!   [`Told::Typed`], also one it dropped, so that oso can count those that wait. After
//!   [`Asked::Forget`] it presses none of those that came before and are not begun.
//! - Each [`Asked::Elements`] has a number, the search's, and each word of either side about it
//!   names that. The places come in parts, [`Told::Elements`], until one that is the last. The
//!   helper keeps what it found until [`Asked::Leave`] or another search.
//! - A look of an agent's, [`Asked::Names`], is a search of its own, with numbers of its own, which only
//!   that asks for names. Its answer comes in [`Told::Names`], one thing a message. The person comes
//!   first: a search or a look before a tap ends it, and the helper says so.
//! - Reading takes any bytes: what is not a whole, known message is an error, never a panic.

use crate::limits::{Layout, MAX_WORDS};

mod names;

pub use names::{Kind, MAX_NAME, Name, Named, NamesPart};

/// The most bytes of a message after its length.
pub const MAX_MESSAGE: usize = 256;

/// The version of these messages, which [`Told::Hello`] carries. Raise it with any change to a
/// message's bytes or meaning: an oso and a helper of different builds then part plainly, as
/// after an install that replaced the helper beside a running oso.
pub const PROTOCOL_VERSION: u32 = 5;

/// What the helper tells oso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// The first message: the protocol's version.
    Hello { version: u32 },
    /// The size of the frames to come: after the hello, and when the device turns.
    Size(Layout),
    /// A whole frame is in this place, which is oso's now.
    Frame { place: u8 },
    /// The device is off.
    Off,
    /// There is no such device any more.
    Gone,
    /// What this Xcode has no more, by its name, such as a class.
    Missing(Words),
    /// Why there is no picture.
    Failed(Words),
    /// Whether the device takes touches and presses: once that is known, and when it changes.
    Hands(bool),
    /// It is done with one key more, the oldest: it pressed it, or dropped it.
    Typed,
    /// A part of what the search of this number found.
    Elements { search: u32, part: Part },
    /// Whether the place `at`, counted over all parts of this search, is still there to be pressed;
    /// `None` if the device did not answer.
    Still {
        search: u32,
        at: u16,
        there: Option<bool>,
    },
    /// A part of what the look of this number found, with names.
    Names { look: u32, part: NamesPart },
}

/// A part of the answer to a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// More comes.
    More(Vec<Place>),
    /// The last.
    Last {
        places: Vec<Place>,
        /// The whole screen was searched in the time there was.
        whole: bool,
        /// Something moved, and has no place here.
        moved: bool,
    },
    /// There is no answer, the only part then.
    None(NoElements),
}

/// Why a search gives nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoElements {
    /// This Xcode or macOS has not what it takes.
    Missing,
    /// The device did not answer.
    Silent,
    /// The device still owes the answer to a search before.
    Busy,
}

/// Where something can be pressed: its edges as parts of the picture, as a [`Point`]'s are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
    field: bool,
}

/// The most places in one [`Part`], so that it fits a message.
pub const PART_PLACES: usize = 27;
/// The most places of a search.
pub const MAX_PLACES: usize = 500;
/// The bytes of a place.
const PLACE_LEN: usize = 9;

impl Place {
    /// The place between these edges, `field` if it takes text; `None` if it has no width or height.
    pub fn new(from: Point, to: Point, field: bool) -> Option<Self> {
        (from.x < to.x && from.y < to.y).then_some(Self {
            left: from.x,
            top: from.y,
            right: to.x,
            bottom: to.y,
            field,
        })
    }

    /// Its left upper corner.
    pub fn corner(self) -> Point {
        Point {
            x: self.left,
            y: self.top,
        }
    }

    /// Its right lower corner.
    pub fn far_corner(self) -> Point {
        Point {
            x: self.right,
            y: self.bottom,
        }
    }

    /// Its middle, where it is pressed.
    pub fn middle(self) -> Point {
        Point {
            x: self.left.midpoint(self.right),
            y: self.top.midpoint(self.bottom),
        }
    }

    /// Whether it takes text.
    pub fn is_field(self) -> bool {
        self.field
    }

    fn bytes(self) -> [u8; PLACE_LEN] {
        let mut bytes = [0; PLACE_LEN];
        let sides = [self.left, self.top, self.right, self.bottom];
        for (to, side) in bytes.chunks_exact_mut(2).zip(sides) {
            to.copy_from_slice(&side.to_le_bytes());
        }
        bytes[PLACE_LEN - 1] = u8::from(self.field);
        bytes
    }
}

impl Part {
    /// Its bytes: which part it is, what it says, and its places, of which no more than
    /// [`PART_PLACES`] are written.
    fn bytes(&self) -> Vec<u8> {
        let (mut bytes, places): (_, &[Place]) = match self {
            Self::More(places) => (vec![0], places),
            Self::Last {
                places,
                whole,
                moved,
            } => (vec![1, u8::from(*whole), u8::from(*moved)], places),
            Self::None(why) => (vec![2, *why as u8], &[]),
        };
        let places = places.iter().take(PART_PLACES);
        bytes.extend(places.flat_map(|place| place.bytes()));
        bytes
    }
}

/// What a finger does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finger {
    Down,
    /// It is down, and goes to another point.
    Moves,
    Up,
}

/// A point of the picture: how far it is from the left and from the top, where 0 is one edge and
/// [`u16::MAX`] the other. Any two numbers are a point of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

/// A button of the device's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Home,
    /// It turns the screen off, and on again.
    Lock,
}

/// What is held down with a key, as bits: a [`Typed`]'s modifiers.
pub const CONTROL: u8 = 1;
pub const SHIFT: u8 = 2;
pub const OPTION: u8 = 4;
pub const COMMAND: u8 = 8;

/// A whole press of a key, with what is held down with it. It may be a letter of a password, so
/// printing it for debugging says nothing of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Typed {
    code: u8,
    modifiers: u8,
}

impl Typed {
    /// The key of this code, as the HID usage tables number a US keyboard's keys, with these
    /// modifiers; `None` if oso knows no such key.
    pub fn new(code: u8, modifiers: u8) -> Option<Self> {
        // The letters, digits and signs without the one that no US keyboard has and without caps
        // lock, F1 to F12, Insert to the arrows, and F13 to F24.
        let known = matches!(code, 4..=49 | 51..=56 | 58..=69 | 73..=82 | 104..=115)
            && modifiers <= CONTROL | SHIFT | OPTION | COMMAND;
        known.then_some(Self { code, modifiers })
    }

    /// Its code.
    pub fn code(self) -> u8 {
        self.code
    }

    /// The codes of what is held down with it, in the order they go down.
    pub fn held(self) -> impl DoubleEndedIterator<Item = u8> {
        [
            (CONTROL, 0xe0),
            (SHIFT, 0xe1),
            (OPTION, 0xe2),
            (COMMAND, 0xe3),
        ]
        .into_iter()
        .filter_map(move |(bit, code)| (self.modifiers & bit != 0).then_some(code))
    }
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Typed(..)")
    }
}

/// What oso asks of the helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The memory for the frames of the size just told, of `len` bytes. It brings the one
    /// descriptor.
    Memory { len: u32 },
    /// The frame in this place is copied: the place is the helper's again.
    Free { place: u8 },
    /// The one finger there is does this, here.
    Touch { finger: Finger, at: Point },
    /// This button is pressed, and let go again.
    Press(Button),
    /// This key is pressed, and let go again.
    Key(Typed),
    /// The keys are oso's again: of those asked for before, the ones not begun are dropped.
    Forget,
    /// Where something can be pressed, in a search of this number. One before it is over.
    Elements { search: u32 },
    /// Whether the place `at` of this search is still there to be pressed.
    Still { search: u32, at: u16 },
    /// This search is over, whether it has an answer or not.
    Leave { search: u32 },
    /// What is on the screen, with names, in a look of this number. One before it is over.
    Names { look: u32 },
    /// This look is over, whether it has an answer or not.
    LeaveNames { look: u32 },
}

/// Words of the helper's: at most [`MAX_WORDS`] bytes, with no control character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words(String);

impl Words {
    /// `text` without its control characters, cut at a character's edge.
    pub fn new(text: &str) -> Self {
        let mut words = String::new();
        for c in text.chars().filter(|c| !c.is_control()) {
            if words.len() + c.len_utf8() > MAX_WORDS {
                break;
            }
            words.push(c);
        }
        Self(words)
    }

    /// The words.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why bytes are not a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Shorter than its length says, or than its tag needs.
    Short,
    /// Longer than its tag needs, or than [`MAX_MESSAGE`].
    Long,
    /// A tag that no message has.
    Unknown,
    /// A size or a place past the limits.
    Bounds,
    /// Words that are not UTF-8.
    Text,
}

impl Told {
    /// Its bytes, with their length first.
    pub fn encode(&self) -> Vec<u8> {
        let (tag, fields) = match self {
            Self::Hello { version } => (1, version.to_le_bytes().to_vec()),
            Self::Size(layout) => {
                let sides = [layout.width(), layout.height(), layout.stride()];
                (2, sides.into_iter().flat_map(u32::to_le_bytes).collect())
            }
            Self::Frame { place } => (3, vec![*place]),
            Self::Off => (4, Vec::new()),
            Self::Gone => (5, Vec::new()),
            Self::Missing(words) => (6, words.0.clone().into_bytes()),
            Self::Failed(words) => (7, words.0.clone().into_bytes()),
            Self::Hands(takes) => (8, vec![u8::from(*takes)]),
            Self::Typed => (9, Vec::new()),
            Self::Elements { search, part } => {
                (10, [&search.to_le_bytes()[..], &part.bytes()].concat())
            }
            Self::Still { search, at, there } => {
                let there = there.map_or(2, u8::from);
                let head = [&search.to_le_bytes()[..], &at.to_le_bytes(), &[there]];
                (11, head.concat())
            }
            Self::Names { look, part } => (12, [&look.to_le_bytes()[..], &part.bytes()].concat()),
        };
        framed(tag, &fields)
    }

    /// The message in `body`, the bytes after the length.
    ///
    /// # Errors
    ///
    /// If it is no whole message, or its size or place is past the limits.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let (tag, mut read) = Reader::new(body)?;
        let told = match tag {
            1 => Self::Hello {
                version: read.u32()?,
            },
            2 => {
                let (width, height, stride) = (read.u32()?, read.u32()?, read.u32()?);
                Self::Size(Layout::new(width, height, stride).ok_or(Error::Bounds)?)
            }
            3 => Self::Frame {
                place: read.place()?,
            },
            4 => Self::Off,
            5 => Self::Gone,
            6 => Self::Missing(read.words()?),
            7 => Self::Failed(read.words()?),
            8 => Self::Hands(read.one_of([false, true])?),
            9 => Self::Typed,
            10 => Self::Elements {
                search: read.u32()?,
                part: read.part()?,
            },
            11 => Self::Still {
                search: read.u32()?,
                at: read.take().map(u16::from_le_bytes)?,
                there: read.one_of([Some(false), Some(true), None])?,
            },
            12 => Self::Names {
                look: read.u32()?,
                part: read.names()?,
            },
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(told)
    }
}

impl Asked {
    /// Its bytes, with their length first.
    pub fn encode(self) -> Vec<u8> {
        match self {
            Self::Memory { len } => framed(1, &len.to_le_bytes()),
            Self::Free { place } => framed(2, &[place]),
            Self::Touch { finger, at } => {
                let ([left, right], [top, bottom]) = (at.x.to_le_bytes(), at.y.to_le_bytes());
                framed(3, &[finger as u8, left, right, top, bottom])
            }
            Self::Press(button) => framed(4, &[button as u8]),
            Self::Key(Typed { code, modifiers }) => framed(5, &[code, modifiers]),
            Self::Forget => framed(6, &[]),
            Self::Elements { search } => framed(7, &search.to_le_bytes()),
            Self::Still { search, at } => {
                framed(8, &[&search.to_le_bytes()[..], &at.to_le_bytes()].concat())
            }
            Self::Leave { search } => framed(9, &search.to_le_bytes()),
            Self::Names { look } => framed(10, &look.to_le_bytes()),
            Self::LeaveNames { look } => framed(11, &look.to_le_bytes()),
        }
    }

    /// The message in `body`, the bytes after the length.
    ///
    /// # Errors
    ///
    /// If it is no whole message, or its place, finger, button or key is none there is.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let (tag, mut read) = Reader::new(body)?;
        let asked = match tag {
            1 => Self::Memory { len: read.u32()? },
            2 => Self::Free {
                place: read.place()?,
            },
            3 => Self::Touch {
                finger: read.one_of([Finger::Down, Finger::Moves, Finger::Up])?,
                at: Point {
                    x: read.take().map(u16::from_le_bytes)?,
                    y: read.take().map(u16::from_le_bytes)?,
                },
            },
            4 => Self::Press(read.one_of([Button::Home, Button::Lock])?),
            5 => {
                let [code, modifiers] = read.take()?;
                Self::Key(Typed::new(code, modifiers).ok_or(Error::Bounds)?)
            }
            6 => Self::Forget,
            7 => Self::Elements {
                search: read.u32()?,
            },
            8 => Self::Still {
                search: read.u32()?,
                at: read.take().map(u16::from_le_bytes)?,
            },
            9 => Self::Leave {
                search: read.u32()?,
            },
            10 => Self::Names { look: read.u32()? },
            11 => Self::LeaveNames { look: read.u32()? },
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(asked)
    }
}

/// The length of the message whose first 4 bytes are `head`, if it may be read.
///
/// # Errors
///
/// If the length is 0 or past [`MAX_MESSAGE`].
pub fn body_len(head: [u8; 4]) -> Result<usize, Error> {
    match usize::try_from(u32::from_le_bytes(head)) {
        Ok(0) => Err(Error::Short),
        Ok(len) if len <= MAX_MESSAGE => Ok(len),
        _ => Err(Error::Long),
    }
}

/// A message's bytes: its length, its tag and its fields, which are at most [`MAX_WORDS`].
fn framed(tag: u8, fields: &[u8]) -> Vec<u8> {
    let len = u32::try_from(1 + fields.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(5 + fields.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.push(tag);
    out.extend_from_slice(fields);
    out
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// `body`'s tag, and a reader of what follows it.
    fn new(body: &'a [u8]) -> Result<(u8, Self), Error> {
        if body.len() > MAX_MESSAGE {
            return Err(Error::Long);
        }
        let (&tag, fields) = body.split_first().ok_or(Error::Short)?;
        Ok((tag, Self(fields)))
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Short)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }

    fn place(&mut self) -> Result<u8, Error> {
        let [place] = self.take()?;
        if place < crate::limits::PLACES {
            Ok(place)
        } else {
            Err(Error::Bounds)
        }
    }

    /// The one of `all` whose number is the next byte.
    fn one_of<T: Copy, const N: usize>(&mut self, all: [T; N]) -> Result<T, Error> {
        let [at] = self.take()?;
        all.get(usize::from(at)).copied().ok_or(Error::Bounds)
    }

    /// All that is left, as a part of a search's answer.
    fn part(&mut self) -> Result<Part, Error> {
        let [which] = self.take()?;
        Ok(match which {
            0 => Part::More(self.places()?),
            1 => {
                let (whole, moved) = (self.one_of([false, true])?, self.one_of([false, true])?);
                Part::Last {
                    places: self.places()?,
                    whole,
                    moved,
                }
            }
            2 => Part::None(self.no_elements()?),
            _ => return Err(Error::Unknown),
        })
    }

    fn no_elements(&mut self) -> Result<NoElements, Error> {
        self.one_of([NoElements::Missing, NoElements::Silent, NoElements::Busy])
    }

    /// Where a thing is.
    fn edges(&mut self) -> Result<Place, Error> {
        let mut side = || self.take().map(u16::from_le_bytes);
        let (left, top, right, bottom) = (side()?, side()?, side()?, side()?);
        let (from, to) = (
            Point { x: left, y: top },
            Point {
                x: right,
                y: bottom,
            },
        );
        Place::new(from, to, self.one_of([false, true])?).ok_or(Error::Bounds)
    }

    fn places(&mut self) -> Result<Vec<Place>, Error> {
        let mut places = Vec::new();
        while !self.0.is_empty() {
            places.push(self.edges()?);
        }
        if places.len() > PART_PLACES {
            return Err(Error::Long);
        }
        Ok(places)
    }

    /// All that is left, as words.
    fn words(&mut self) -> Result<Words, Error> {
        let text = std::str::from_utf8(std::mem::take(&mut self.0)).map_err(|_| Error::Text)?;
        Ok(Words::new(text))
    }

    fn end(&self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Long)
        }
    }
}

#[cfg(test)]
mod tests;
