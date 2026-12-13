//! Each side's own floating terminals (ADR 0297, Q3): a floating terminal belongs to the side
//! in front when it starts, an open space, spaces off or no space, and stays that side's. A
//! side lists only its own, shown last first, and keeps its own split window. A switch hides
//! the float; the first space takes no space's, as it takes the frame's tree; a space's close
//! or finish makes its own ordinary terminals, ending no shell (Q11).
//!
//! Must not depend on: how a frame is drawn.

use oso_core::buffer::BufferId;

use super::commands_float;
use crate::app::App;
use crate::sessions::spaces::{AreaSide, SpaceId};

/// Why a finish keeps a space's floating terminal: it becomes an ordinary terminal (ADR 0297).
const KEPT: &str = "a shell";

impl App {
    /// The side in front, whose floating terminals the keys show.
    pub(super) fn float_side(&self) -> AreaSide {
        self.watch.spaces().area_side()
    }

    /// The base of the buffer's name of a floating terminal started now (ADR 0297, Q10): the
    /// space in front's display name in it, else none.
    pub(super) fn float_base(&self) -> String {
        let spaces = self.watch.spaces();
        let space = match self.float_side() {
            AreaSide::Space(_) => spaces.current().and_then(|at| spaces.get(at)),
            AreaSide::Plain | AreaSide::NoSpace => None,
        };
        commands_float::base_name(space.map(|space| space.label()))
    }

    /// The first floating terminal's buffer's name on a side whose base is `base`, from 1 up,
    /// that no buffer has: a closed space's, now an ordinary terminal, may have the first.
    pub(super) fn free_float_name(&self, base: &str) -> String {
        let taken = |name: &str| (self.editor.buffers()).any(|(_, buffer)| buffer.name() == name);
        (1_u64..)
            .map(|number| commands_float::buffer_name(base, &number.to_string()))
            .find(|name| !taken(name))
            .unwrap_or_else(|| base.to_owned())
    }

    /// The side in front's floating terminals, in the order they were made.
    pub(super) fn side_floats(&self) -> Vec<BufferId> {
        let side = self.float_side();
        let mut floats = self.terminals.map.floats();
        floats.retain(|id| self.terminals.float_sides.get(id) == Some(&side));
        floats
    }

    /// After each event: once another side is in front, the float hides if it shows a floating
    /// terminal, or its copy, of the side left, and the prompt lists the new side's. From no
    /// space to the first space, that space takes no space's, as it takes the frame's tree.
    pub(in crate::app) fn float_side_changed(&mut self) {
        let spaces = self.watch.spaces();
        if (self.terminals.float_front.as_ref()).is_some_and(|front| spaces.is_area_side(front)) {
            return;
        }
        let side = spaces.area_side();
        let left = self.terminals.float_front.replace(side.clone());
        if left == Some(AreaSide::NoSpace) && matches!(side, AreaSide::Space(_)) {
            self.float_side_taken(&AreaSide::NoSpace, &side);
        }
        if left.is_some() {
            let shown = self.editor.buffer_float();
            let other = shown.is_some_and(|id| {
                (self.terminals.float_sides.get(&id)).is_some_and(|owner| *owner != side)
            });
            if other || self.float_copy_shown().is_some() {
                self.editor.close_buffer_float();
            }
        }
        self.list_floats();
    }

    /// Side `to` takes side `from`'s floating terminals, the one shown last and the split
    /// window.
    fn float_side_taken(&mut self, from: &AreaSide, to: &AreaSide) {
        for owner in self.terminals.float_sides.values_mut() {
            if owner == from {
                *owner = to.clone();
            }
        }
        if let Some(last) = self.terminals.float_last.remove(from) {
            self.terminals.float_last.entry(to.clone()).or_insert(last);
        }
        if let Some(window) = self.terminals.float_window.remove(from) {
            self.terminals
                .float_window
                .entry(to.clone())
                .or_insert(window);
        }
    }

    /// Space `id`'s floating terminals become ordinary terminals as it closes, running as they
    /// were (ADR 0297, Q11): `C-x b` reaches them, and no key of the floating terminals' shows
    /// them any more. Its split window is an ordinary window.
    pub(in crate::app) fn space_floats_closed(&mut self, id: &SpaceId) {
        let side = AreaSide::Space(id.clone());
        let theirs: Vec<BufferId> = (self.terminals.float_sides.iter())
            .filter(|(_, owner)| **owner == side)
            .map(|(buffer, _)| *buffer)
            .collect();
        for buffer in &theirs {
            self.terminals.float_sides.remove(buffer);
            if let Some(hosted) = self.terminals.map.get_mut(*buffer) {
                hosted.float = false;
            }
        }
        self.terminals.float_last.remove(&side);
        self.terminals.float_window.remove(&side);
        if !theirs.is_empty() {
            self.list_floats();
        }
    }

    /// Space `at`'s floating terminals as a finish's plan lists them, kept (ADR 0297, Q11):
    /// each buffer's name and why.
    pub(in crate::app) fn space_floats_kept(&self, at: usize) -> Vec<(String, String)> {
        let Some(space) = self.watch.spaces().get(at) else {
            return Vec::new();
        };
        let side = AreaSide::Space(space.id().clone());
        (self.terminals.map.floats().into_iter())
            .filter(|id| self.terminals.float_sides.get(id) == Some(&side))
            .filter_map(|id| self.editor.buffer(id))
            .map(|buffer| (buffer.name().to_owned(), KEPT.to_owned()))
            .collect()
    }

    /// Keeps each side's floating terminal shown last a restart carried, by the side's key and
    /// the buffer's name, until the carried floating terminals' sides are known.
    pub(in crate::app) fn float_last_carried(&mut self, lasts: &[(String, String)]) {
        self.terminals.float_lasts_carried = lasts.to_vec();
    }

    /// After each event, while a restart carried floating terminals whose side is not known
    /// yet: each belongs to the side its state names once the spaces say it is open, or to the
    /// side in front for a state from before. One whose space is closed, deleted, unknown once
    /// the spaces are read, or not a side becomes an ordinary terminal; one waits while the
    /// spaces are not read yet.
    pub(in crate::app) fn resolve_carried_floats(&mut self) {
        if self.terminals.float_carried.is_empty() {
            return;
        }
        let front = self.float_side();
        let spaces = self.watch.spaces();
        let mut known = Vec::new();
        for (buffer, key) in &self.terminals.float_carried {
            let side = match key.as_deref().map(AreaSide::parse) {
                None => Some(front.clone()),
                Some(Some(AreaSide::Space(id))) => match spaces.find(&id) {
                    Some(at) if spaces.get(at).is_some_and(|space| space.is_open()) => {
                        Some(AreaSide::Space(id))
                    }
                    // The spaces may not be read yet.
                    None if !spaces.recalled() => continue,
                    _ => None,
                },
                Some(Some(side)) => Some(side),
                Some(None) => None,
            };
            known.push((*buffer, side));
        }
        for (buffer, side) in known {
            self.terminals.float_carried.remove(&buffer);
            match side {
                Some(side) => {
                    self.terminals.float_sides.insert(buffer, side);
                }
                None => {
                    log::info!("restart: a floating terminal's side is not open: an ordinary one");
                    if let Some(hosted) = self.terminals.map.get_mut(buffer) {
                        hosted.float = false;
                    }
                }
            }
        }
        self.carried_lasts_known(&front);
        self.list_floats();
    }

    /// Each side's floating terminal shown last, once its side is known.
    fn carried_lasts_known(&mut self, front: &AreaSide) {
        let lasts = std::mem::take(&mut self.terminals.float_lasts_carried);
        let floats = self.terminals.map.floats();
        for (key, name) in lasts {
            // A state that named one name gave no side: the side in front's.
            let side = match key.as_str() {
                "" => Some(front.clone()),
                key => AreaSide::parse(key),
            };
            let Some(side) = side else {
                continue;
            };
            let carried = floats.iter().copied().find(|id| {
                self.terminals.float_sides.get(id) == Some(&side)
                    && (self.editor.buffer(*id)).is_some_and(|buffer| buffer.name() == name)
            });
            match carried {
                Some(id) => {
                    self.terminals.float_last.entry(side).or_insert(id);
                }
                // Its side may be known later.
                None if !self.terminals.float_carried.is_empty() => {
                    self.terminals.float_lasts_carried.push((key, name));
                }
                None => {}
            }
        }
    }

    /// Each side's floating terminal shown last, by the side's key and the buffer's name, as
    /// the restart's state carries them.
    pub(in crate::app) fn float_lasts(&self) -> Vec<(String, String)> {
        let mut lasts: Vec<(String, String)> = (self.terminals.float_last.iter())
            .filter(|(_, id)| self.terminals.map.is_float(**id))
            .filter_map(|(side, id)| {
                let buffer = self.editor.buffer(*id)?;
                Some((side.key().to_owned(), buffer.name().to_owned()))
            })
            .collect();
        lasts.sort();
        lasts
    }

    /// The side's key of the floating terminal `buffer`, as the restart's state carries it.
    pub(in crate::app) fn float_side_key(&self, buffer: BufferId) -> Option<String> {
        match self.terminals.float_sides.get(&buffer) {
            Some(side) => Some(side.key().to_owned()),
            // Carried, its side not known yet: as the state before said.
            None => self.terminals.float_carried.get(&buffer).cloned().flatten(),
        }
    }
}
