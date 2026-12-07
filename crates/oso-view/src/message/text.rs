//! A PDF page's text as bytes in the mapping (ADR 0231, step 6): its characters, each with the
//! box it is drawn in, which the helper writes where pixels go, and oso reads after a
//! [`super::Reply::Listed`], checking it again.
//!
//! Must not depend on: `channel`; plain data.
//!
//! - The bytes are a byte that says whether the text was cut at [`MAX_PAGE_TEXT`], the text's
//!   length (4) and the text, UTF-8, then each character's box as four `u16`s: its left, top,
//!   right and bottom, in [`CharBox::UNIT`]ths of the page's width and height as it shows,
//!   from its top left. All little-endian. The list's count is the text's characters.
//! - A character drawn nowhere, such as a line break the text adds, has a box of no width.
//! - Reading takes any bytes: a count past the limit, a text that is not UTF-8 or not of that
//!   many characters, a box whose sides cross, or bytes over or short, is an error, never a
//!   panic.
//! - The text is the file's, so untrusted: `Debug` prints its size alone, so that no log holds
//!   it.

use std::fmt;

use super::Error;
use crate::limits::MAX_PAGE_TEXT;

/// The box a character is drawn in, in [`CharBox::UNIT`]ths of the page's width and height as
/// it shows, from its top left: `left` ≤ `right` and `top` ≤ `bottom`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharBox {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

impl CharBox {
    /// The page's whole width or height.
    pub const UNIT: u16 = u16::MAX;

    /// The box whose sides are `left`, `top`, `right` and `bottom`, as fractions of the page's
    /// width and height: each kept within the page, and none that is not a number at 0.
    pub fn from_fractions(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        let unit = |fraction: f64| {
            // `as` makes NaN 0; within 0 and 1, the product fits.
            (fraction.clamp(0.0, 1.0) * f64::from(Self::UNIT)).round() as u16
        };
        let (left, right) = (unit(left), unit(right));
        let (top, bottom) = (unit(top), unit(bottom));
        Self {
            left: left.min(right),
            top: top.min(bottom),
            right: left.max(right),
            bottom: top.max(bottom),
        }
    }

    /// Whether the character is drawn nowhere.
    pub fn is_empty(&self) -> bool {
        self.left == self.right || self.top == self.bottom
    }
}

/// A page's text, as the PDF draws it, and the box of each of its characters, as many as
/// there are characters; `cut` when the page had more than [`MAX_PAGE_TEXT`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PageText {
    pub text: String,
    pub boxes: Vec<CharBox>,
    pub cut: bool,
}

impl fmt::Debug for PageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageText")
            .field("bytes", &self.text.len())
            .field("boxes", &self.boxes.len())
            .field("cut", &self.cut)
            .finish()
    }
}

/// The bytes before the text.
const HEAD: usize = 5;

/// The bytes of one box.
const BOX: usize = 8;

/// Writes `page`'s text and boxes into `out`, at most [`MAX_PAGE_TEXT`] characters, cut past
/// that; returns the bytes written and the characters they hold, or None if `out` is too
/// short. A character with no box has one of no width.
pub fn write_text(page: &PageText, out: &mut [u8]) -> Option<(u32, u32)> {
    let most = MAX_PAGE_TEXT as usize;
    let (end, count) = match page.text.char_indices().nth(most) {
        Some((end, _)) => (end, most),
        None => (page.text.len(), page.text.chars().count()),
    };
    let text = &page.text[..end];
    let cut = page.cut || end < page.text.len();
    let len = HEAD + text.len() + BOX * count;
    let out = out.get_mut(..len)?;
    let (head, rest) = out.split_at_mut(HEAD);
    let (written, boxes) = rest.split_at_mut(text.len());
    head[0] = u8::from(cut);
    // At most MAX_PAGE_TEXT characters of 4 bytes: it fits in 4.
    head[1..].copy_from_slice(&(text.len() as u32).to_le_bytes());
    written.copy_from_slice(text.as_bytes());
    let none = CharBox::default();
    let each = page.boxes.iter().chain(std::iter::repeat(&none));
    for (bytes, char_box) in boxes.chunks_exact_mut(BOX).zip(each) {
        let sides = [char_box.left, char_box.top, char_box.right, char_box.bottom];
        for (side, value) in bytes.chunks_exact_mut(2).zip(sides) {
            side.copy_from_slice(&value.to_le_bytes());
        }
    }
    // At most HEAD + 12 × MAX_PAGE_TEXT bytes, and MAX_PAGE_TEXT characters.
    Some((len as u32, count as u32))
}

/// The page text of `count` characters in `bytes`, which must hold it exactly.
pub fn read_text(bytes: &[u8], count: u32) -> Result<PageText, Error> {
    if count > MAX_PAGE_TEXT {
        return Err(Error::Bounds);
    }
    let count = count as usize;
    let (head, rest) = bytes.split_first_chunk::<HEAD>().ok_or(Error::Short)?;
    let cut = match head[0] {
        0 => false,
        1 => true,
        _ => return Err(Error::Unknown),
    };
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
    let len = usize::try_from(len).map_err(|_| Error::Bounds)?;
    if len > 4 * count {
        return Err(Error::Bounds);
    }
    let (text, rest) = rest.split_at_checked(len).ok_or(Error::Short)?;
    let text = std::str::from_utf8(text).map_err(|_| Error::Unknown)?;
    if text.chars().count() != count {
        return Err(Error::Bounds);
    }
    match rest.len().cmp(&(BOX * count)) {
        std::cmp::Ordering::Less => return Err(Error::Short),
        std::cmp::Ordering::Greater => return Err(Error::Long),
        std::cmp::Ordering::Equal => {}
    }
    let boxes = rest
        .chunks_exact(BOX)
        .map(|bytes| {
            let side = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let char_box = CharBox {
                left: side(0),
                top: side(2),
                right: side(4),
                bottom: side(6),
            };
            if char_box.left > char_box.right || char_box.top > char_box.bottom {
                return Err(Error::Bounds);
            }
            Ok(char_box)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PageText {
        text: text.to_owned(),
        boxes,
        cut,
    })
}

#[cfg(test)]
mod tests;
