//! Where the links that a request names lead, as the rules judge it and as an orchestrator is listed it
//! (ADR 0186, "Links").
//!
//! Must not depend on: the file system; the stream looked them up as the request came.

use std::path::Path;

use serde_json::{Map, Value};

use super::{PersonOnly, inside};
use crate::sessions::driver::event::ask::{Acts, Leads};

/// Why the links of `acts` keep it the person's, if one does: it leads out of the session's directory, or
/// into a reserved part of it, or nobody knows where.
pub(super) fn outside(acts: &Acts) -> Option<PersonOnly> {
    acts.leads.iter().find_map(|(_, leads)| match leads {
        Leads::Unknown => Some(PersonOnly::Unlooked),
        Leads::To(to) | Leads::Nowhere(to) => {
            let below = to.below.as_deref();
            let ours = below.is_some_and(|below| below == "." || inside(below, Path::new("")));
            (!ours).then_some(PersonOnly::LeadsOutside)
        }
    })
}

/// The whole paths the links of `acts` lead to.
pub(super) fn targets(acts: &Acts) -> impl Iterator<Item = &str> {
    acts.leads.iter().filter_map(|(_, leads)| target(leads))
}

fn target(leads: &Leads) -> Option<&str> {
    match leads {
        Leads::To(to) | Leads::Nowhere(to) => Some(&to.path),
        Leads::Unknown => None,
    }
}

/// Adds `leads_to` to what is `listed` of a request that acts on `acts`: each path that leads elsewhere than
/// it says, and where, `null` for one that could not be looked up. Nothing where the input is withheld, or
/// no path does.
pub(super) fn list(listed: &mut Value, acts: Option<&Acts>) {
    let leads = acts.map_or(&[][..], |acts| &acts.leads);
    if listed["input"].is_null() || leads.is_empty() {
        return;
    }
    let to: Map<String, Value> = (leads.iter())
        .map(|(path, leads)| (path.clone(), target(leads).into()))
        .collect();
    listed["leads_to"] = to.into();
}
