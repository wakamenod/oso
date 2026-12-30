//! A text an agent types into a field of a device (ADR 0357, step 8), as it goes to the helper, and
//! what came of it, with their bytes.
//!
//! Must not depend on: who types, or how the helper does it.
//!
//! - The text may be a password: printing it for debugging says neither what nor how much it is.

use super::{Error, Reader, Typed};

/// The most keys in one message.
pub const PART_KEYS: usize = 64;
/// The most keys of a text: 500 characters, and Return after them.
pub const MAX_KEYS: usize = 501;

/// Keys to press one after another, at most [`PART_KEYS`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    len: usize,
    /// Those past `len` are nothing, and all the same.
    all: [Typed; PART_KEYS],
}

impl Keys {
    /// `keys`; `None` if they are more than fit.
    pub fn new(keys: &[Typed]) -> Option<Self> {
        let mut all = [Typed {
            code: 0,
            modifiers: 0,
        }; PART_KEYS];
        all.get_mut(..keys.len())?.copy_from_slice(keys);
        Some(Self {
            len: keys.len(),
            all,
        })
    }

    pub fn all(&self) -> &[Typed] {
        &self.all[..self.len]
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        (self.all().iter())
            .flat_map(|key| [key.code, key.modifiers])
            .collect()
    }
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(..)")
    }
}

/// How the typing of a text ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOver {
    /// All of it was typed.
    All,
    /// Not all of it: the focus went elsewhere, the device did not say or take it, or it was stopped.
    Partly,
    /// Nothing was: the field did not get the focus, or the device does not say that it has.
    NoFocus,
    /// Nothing was: the device has no English keyboard the helper could switch to, or does not tell.
    NoEnglish,
}

impl TextOver {
    const ALL: [Self; 4] = [Self::All, Self::Partly, Self::NoFocus, Self::NoEnglish];
}

impl Reader<'_> {
    /// All that is left, as keys.
    pub(super) fn keys(&mut self) -> Result<Keys, Error> {
        let mut keys = Vec::new();
        while !self.0.is_empty() {
            let [code, modifiers] = self.take()?;
            keys.push(Typed::new(code, modifiers).ok_or(Error::Bounds)?);
        }
        Keys::new(&keys).ok_or(Error::Long)
    }

    pub(super) fn text_over(&mut self) -> Result<TextOver, Error> {
        self.one_of(TextOver::ALL)
    }
}
