//! Where something can be pressed on a device's screen, as a search tells it (ADR 0357, step 5), and
//! its bytes.
//!
//! Must not depend on: how it is found, or what is done with it.

use super::{Error, Point, Reader};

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

    pub(super) fn bytes(self) -> [u8; PLACE_LEN] {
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
    pub(super) fn bytes(&self) -> Vec<u8> {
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

impl Reader<'_> {
    /// All that is left, as a part of a search's answer.
    pub(super) fn part(&mut self) -> Result<Part, Error> {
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

    pub(super) fn no_elements(&mut self) -> Result<NoElements, Error> {
        self.one_of([NoElements::Missing, NoElements::Silent, NoElements::Busy])
    }

    /// Where a thing is.
    pub(super) fn edges(&mut self) -> Result<Place, Error> {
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
}
