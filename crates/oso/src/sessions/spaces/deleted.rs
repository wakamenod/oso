//! The spaces deleted (ADR 0275, section 7; step 8a, the author's Q8-3 (a)): each one's id,
//! slug and when, kept in the `spaces` record as lines of their own. A new space is never
//! given a deleted one's slug, as Claude Code keys its memory and transcripts by a directory's
//! path; and a write by an instance that still has the space does not bring it back.
//!
//! Must not depend on: threads, the UI or `app`; these are values and their lines.
//!
//! - A line is `{"deleted": ID, "slug": SLUG, "on": MS}`. A build before step 8a reads no space
//!   in it, leaves it out and logs how many such lines it left; its next write drops them, so
//!   a slug may then be given again.
//! - At most [`MAX_DELETED`] are kept, those deleted last.

use serde_json::{Map, Value, json};

use super::stored::{SpaceId, slug};

/// The most deleted spaces kept: older ones' slugs may be given again.
pub const MAX_DELETED: usize = 128;

/// A space deleted: its id, its slug, and when, in ms since the epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deleted {
    pub id: SpaceId,
    pub slug: String,
    pub on: u64,
}

/// The deleted space a line's object holds, if it is one and whole.
pub(super) fn parse(object: &Map<String, Value>) -> Option<Deleted> {
    let id = SpaceId::parse(object.get("deleted")?.as_str()?)?;
    let name = object.get("slug")?.as_str()?;
    if slug(name) != name {
        return None;
    }
    Some(Deleted {
        id,
        slug: name.to_owned(),
        on: object.get("on")?.as_u64()?,
    })
}

/// Whether a line's object is a deleted space's, whole or not.
pub(super) fn is_deleted(object: &Map<String, Value>) -> bool {
    object.contains_key("deleted")
}

/// `deleted`'s line.
pub(super) fn line(deleted: &Deleted) -> String {
    json!({ "deleted": deleted.id.as_str(), "slug": deleted.slug, "on": deleted.on }).to_string()
}

/// `ours` and `theirs`, one of each id, those deleted last first, at most [`MAX_DELETED`].
pub fn merged(ours: &[Deleted], theirs: &[Deleted]) -> Vec<Deleted> {
    let mut all: Vec<Deleted> = Vec::new();
    for deleted in ours.iter().chain(theirs) {
        if !all.iter().any(|kept| kept.id == deleted.id) {
            all.push(deleted.clone());
        }
    }
    all.sort_by_key(|deleted| std::cmp::Reverse(deleted.on));
    all.truncate(MAX_DELETED);
    all
}
