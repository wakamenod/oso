//! Which space a session belongs to: one, none as the person chose (ADR 0194, "Sessions started
//! while spaces are off, as amended"), or not said yet, and then it joins one by the rule
//! (`Spaces::join`).
//!
//! Must not depend on: `app`, `dispatch` or threads; the record and the table hold it.

use super::SpaceId;

/// The space of a session, as its record says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Belongs {
    /// Not said yet: it joins a space by the rule.
    #[default]
    NotPlaced,
    /// None, and it joins none.
    NoSpace,
    In(SpaceId),
}

impl Belongs {
    /// What a record's line says: a space it names wins over the mark for none.
    pub fn read(space: Option<SpaceId>, none: bool) -> Self {
        match (space, none) {
            (Some(space), _) => Self::In(space),
            (None, true) => Self::NoSpace,
            (None, false) => Self::NotPlaced,
        }
    }

    pub const fn space(&self) -> Option<&SpaceId> {
        match self {
            Self::In(space) => Some(space),
            Self::NoSpace | Self::NotPlaced => None,
        }
    }

    pub const fn is_none(&self) -> bool {
        matches!(self, Self::NoSpace)
    }

    pub const fn is_placed(&self) -> bool {
        !matches!(self, Self::NotPlaced)
    }
}
