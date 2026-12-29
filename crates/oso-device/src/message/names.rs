//! What is on a device's screen, with its names, as a look of an agent's asks for it (ADR 0357,
//! step 7), and its bytes.
//!
//! Must not depend on: how it is found, or who may see it.
//!
//! - One element is one message, so that a long name fits.
//! - There is no value of a field here, and no way to say one.
//! - A name may be private: printed for debugging it says nothing of itself.

use super::{Error, NoElements, Place, Reader};

/// The most bytes of a [`Name`].
pub const MAX_NAME: usize = 160;

/// What a thing on the screen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Button,
    Link,
    /// It takes text.
    Field,
    PasswordField,
    Switch,
    Tab,
    Text,
    Picture,
    Other,
}

impl Kind {
    const ALL: [Self; 9] = [
        Self::Button,
        Self::Link,
        Self::Field,
        Self::PasswordField,
        Self::Switch,
        Self::Tab,
        Self::Text,
        Self::Picture,
        Self::Other,
    ];

    /// Whether it takes text.
    pub fn is_field(self) -> bool {
        matches!(self, Self::Field | Self::PasswordField)
    }
}

/// What a screen reader would call a thing: at most [`MAX_NAME`] bytes of outside text.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Name {
    text: String,
    cut: bool,
}

impl Name {
    /// `text` on one line, with a space for each control character, cut at a character's edge.
    pub fn new(text: &str) -> Self {
        let mut name = Self::default();
        let all = text.chars().map(|c| if c.is_control() { ' ' } else { c });
        for c in all.skip_while(|c| c.is_whitespace()) {
            if name.text.len() + c.len_utf8() > MAX_NAME {
                name.cut = true;
                break;
            }
            name.text.push(c);
        }
        name.text.truncate(name.text.trim_end().len());
        name
    }

    /// The text; empty for a thing without a name.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether there was more of it.
    pub fn is_cut(&self) -> bool {
        self.cut
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Name(..)")
    }
}

/// One thing on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub place: Place,
    pub kind: Kind,
    pub name: Name,
    /// Whether a switch is on, where the device says so.
    pub on: Option<bool>,
    /// It is the chosen one, such as a tab.
    pub chosen: bool,
    pub disabled: bool,
}

/// A part of the answer to a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamesPart {
    /// One thing, and more comes.
    One(Named),
    /// That was all.
    Last {
        /// The whole screen was looked at in the time there was.
        whole: bool,
        /// Something moved, and is not among them.
        moved: bool,
    },
    /// There is no answer, the last part then.
    None(NoElements),
    /// The person's own search or tap came first: the last part then.
    Stopped,
}

impl NamesPart {
    pub(super) fn bytes(&self) -> Vec<u8> {
        match self {
            Self::One(named) => {
                let mut bytes = vec![0];
                bytes.extend(named.place.bytes());
                bytes.push(named.kind as u8);
                bytes.push(named.on.map_or(0, |on| 1 + u8::from(on)));
                let marks = [named.chosen, named.disabled, named.name.cut];
                bytes.extend(marks.map(u8::from));
                bytes.extend(named.name.text.bytes());
                bytes
            }
            Self::Last { whole, moved } => vec![1, u8::from(*whole), u8::from(*moved)],
            Self::None(why) => vec![2, *why as u8],
            Self::Stopped => vec![3],
        }
    }
}

impl Reader<'_> {
    /// All that is left, as a part of a look's answer.
    pub(super) fn names(&mut self) -> Result<NamesPart, Error> {
        let [which] = self.take()?;
        Ok(match which {
            0 => NamesPart::One(self.named()?),
            1 => NamesPart::Last {
                whole: self.one_of([false, true])?,
                moved: self.one_of([false, true])?,
            },
            2 => NamesPart::None(self.no_elements()?),
            3 => NamesPart::Stopped,
            _ => return Err(Error::Unknown),
        })
    }

    fn named(&mut self) -> Result<Named, Error> {
        let place = self.edges()?;
        let kind = self.one_of(Kind::ALL)?;
        if place.is_field() != kind.is_field() {
            return Err(Error::Bounds);
        }
        let on = self.one_of([None, Some(false), Some(true)])?;
        let mut mark = || self.one_of([false, true]);
        let (chosen, disabled, cut) = (mark()?, mark()?, mark()?);
        let text = std::str::from_utf8(std::mem::take(&mut self.0)).map_err(|_| Error::Text)?;
        if text.len() > MAX_NAME {
            return Err(Error::Long);
        }
        // What the helper left in is taken out here again.
        let mut name = Name::new(text);
        name.cut = cut;
        Ok(Named {
            place,
            kind,
            name,
            on,
            chosen,
            disabled,
        })
    }
}
