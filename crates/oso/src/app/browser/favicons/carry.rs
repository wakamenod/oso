//! The hosts' icons over a restart (ADR 0253, "Icons"): the state's `icons`, so that carried
//! pages, which have no browser until shown, show their hosts' icons at once.
//!
//! Must not depend on: CEF; the hosts' icons in, the state's value out, and back.
//!
//! - Each icon goes brought down to 32 pixels a side, as `browser/icons` keeps it: the state is
//!   one line of at most 1 MiB, so the icons take at most [`MOST_CARRIED`] bytes of it, and no
//!   more than the room the rest leaves. The carried pages' hosts go first, then the others,
//!   the most recently used first; the rest stay behind, and come again with their pages.
//! - Like the rest of the state, they go only over the restart's pair or the dev socket.

use serde_json::Value;

use super::super::super::App;
use super::given_back;
use super::hosts::{Icon, host_key, icon_value, smaller};
use crate::carry::icons::IconEntry;

/// The most bytes of the state the icons take.
const MOST_CARRIED: usize = 512 << 10;
/// What the state's `icons` field takes beside its icons, and more.
const ROOM_KEPT: usize = 64;

impl App {
    /// Adds the hosts' icons to the exported `state`, as many as fit.
    pub(in crate::app) fn carry_icons(&self, state: &mut Value) {
        let icons = &self.browser.saved.icons;
        let carried: Vec<String> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                // The pages `carry_pages` carries.
                .filter(|page| !page.gone && page.agent.is_none() && page.file.is_none())
                .filter_map(|page| icons.source(&host_key(page.carried().0)?))
                .collect()
        };
        let mut seen = std::collections::HashSet::new();
        let hosts = (carried.iter().map(String::as_str))
            .chain(icons.by_recency())
            .filter(|host| seen.insert(*host));
        let room = crate::carry::room(state).saturating_sub(ROOM_KEPT);
        let kept = carried_icons(
            hosts.filter_map(|host| Some((host, icons.icon(host)?))),
            room,
        );
        if let Some(state) = state.as_object_mut() {
            state.insert("icons".to_owned(), Value::Array(kept));
        }
    }

    /// Keeps the icons a restart carried, `icons`, the most recently used first, under the
    /// hosts this instance has none for yet.
    pub(in crate::app) fn take_carried_icons(&mut self, icons: Vec<IconEntry>) {
        for icon in icons.into_iter().rev() {
            let given = given_back(icon.width, icon.height, icon.rgba);
            self.browser.saved.icons.put_back(icon.host, given);
        }
    }
}

/// The values of `icons`, in their order, each brought down, as many as fit in `room` bytes
/// and [`MOST_CARRIED`].
fn carried_icons<'a>(icons: impl Iterator<Item = (&'a str, &'a Icon)>, room: usize) -> Vec<Value> {
    let room = room.min(MOST_CARRIED);
    let mut used = 0;
    let mut kept = Vec::new();
    for (host, icon) in icons {
        let value = icon_value(&smaller(host, icon));
        let size = value.to_string().len() + 1;
        if used + size > room {
            break;
        }
        used += size;
        kept.push(value);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::super::hosts::Icon;
    use super::{MOST_CARRIED, carried_icons};

    fn icon(side: u32) -> Icon {
        Icon {
            width: side,
            height: side,
            pixels: vec![200u8; (side * side * 4) as usize].into(),
        }
    }

    #[test]
    fn the_icons_go_in_order_at_32_pixels_as_many_as_fit() {
        let big = icon(64);
        let hosts: Vec<String> = (0..200).map(|at| format!("h{at}.example")).collect();
        let all = || hosts.iter().map(|host| (host.as_str(), &big));
        let kept = carried_icons(all(), usize::MAX);
        let size: usize = kept.iter().map(|value| value.to_string().len() + 1).sum();
        assert!(
            size <= MOST_CARRIED && kept.len() > 80,
            "{} in {size}",
            kept.len()
        );
        assert_eq!(kept[0]["host"], "h0.example");
        assert_eq!(kept[0]["width"], 32);
        let few = carried_icons(all(), 3 * (size / kept.len()));
        assert_eq!(few.len(), 3);
        assert!(carried_icons(all(), 10).is_empty());
    }
}
