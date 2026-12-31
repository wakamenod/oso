//! Which issue space each hosted session is in (ADR 0136, step 1a): the one its record names,
//! else the one it joins by `Spaces::join`, kept in its record; and which space's tree the
//! frame shows first.
//!
//! Must not depend on: how a frame is drawn, key presses, or the worker's thread.

use std::collections::HashMap;
use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::place;
use crate::app::App;
use crate::app::sessions::spaces::scratch;
use crate::channel::Connection;
use crate::sessions::hosted::Hosted;
use crate::sessions::spaces::belongs::Belongs;
use crate::sessions::spaces::first::first_session;
use crate::sessions::spaces::{AreaSide, Own};
use crate::sessions::worker::{Job, SessionKey, SpaceJob};

/// How many ids for new spaces one ask brings.
const IDS_ASKED: usize = 8;

impl App {
    /// Each hosted session's space: the one its record names, else the one it joins (ADR
    /// 0136), kept in its record. The frame's tree is the first space's, or after a restart
    /// that kept it, the space of the session it shows.
    pub(super) fn place_sessions(&mut self) {
        if !self.watch.spaces.recalled() {
            return;
        }
        let now = crate::sessions::spaces::stored::now_ms();
        let keeps = self.watch.spaces.keeps_joins();
        let mut joined = false;
        // The repository git listed each one's place under is looked up only when no space
        // holds the place already.
        let unplaced: Vec<(SessionKey, PathBuf, Option<PathBuf>)> = self
            .hosting
            .table()
            .iter()
            .filter(|session| !session.space.is_none() && self.space_of_session(session).is_none())
            .map(|session| {
                let place = place(session);
                let repo = match self.watch.spaces.holding(place) {
                    Some(_) => None,
                    None => self.listed_repository_of(place),
                };
                (session.key, place.to_path_buf(), repo)
            })
            .collect();
        for (key, place, repo) in unplaced {
            let Some(at) = self.watch.spaces.join(&place, repo.as_deref(), now) else {
                continue;
            };
            let Some(id) = self.watch.spaces.get(at).map(|space| space.id().clone()) else {
                continue;
            };
            if !keeps {
                self.watch.joined.insert(key, id);
            } else if let Some(session) = self.hosting.table.get_mut(key) {
                session.space = Belongs::In(id);
                joined = true;
            }
        }
        if joined {
            self.hosting.unsaved = true;
        }
        self.save_sessions();
        if self.watch.spaces.current().is_none() && !self.watch.spaces.plain_in_front() {
            let first = tree_buffer_of(&self.editor)
                .and_then(|buffer| self.hosting.table().by_buffer(buffer))
                .and_then(|session| self.space_of_session(session))
                .or_else(|| {
                    let mut sessions = self.hosting.table().iter();
                    sessions.find_map(|session| self.space_of_session(session))
                });
            if self.shows_one_in_no_space() {
                self.watch.spaces.starts_with_none();
            } else if let Some(at) = first {
                // Refused while a prompt is open: placed again at the sessions' next change.
                let _ = self.watch.spaces.adopt_own(&mut self.editor, at);
            }
        }
        if self.watch.spaces.wants_ids()
            && let Some(worker) = &self.sessions
        {
            worker.send(Job::Space(SpaceJob::Ids(IDS_ASKED)));
        }
        // The name of the space of each session in one, worked out once a change of the table.
        let placed: HashMap<SessionKey, String> = self
            .hosting
            .table()
            .iter()
            .filter_map(|session| {
                let space = self.watch.spaces.get(self.space_of_session(session)?)?;
                Some((session.key, space.name().to_owned()))
            })
            .collect();
        self.watch.placed = placed;
    }

    /// Space `at`, about to be entered for the first time, shows its last session and its last
    /// file buffer side by side (ADR 0136, as amended). Each that is no longer the space's is
    /// found again: of its sessions not archived, the one whose buffer was shown last; of the
    /// buffers of files in its places, the one shown last. As the buffers' order is carried
    /// over a restart, so is what each space showed last. With neither, `*scratch*` alone, so
    /// that the space left keeps its own tree.
    pub(super) fn fill_first_entry(&mut self, at: usize) {
        let spaces = &self.watch.spaces;
        let Some(space) = spaces.get(at).filter(|_| spaces.is_first_entry(at)) else {
            return;
        };
        let (last_session, last_file) = (space.last_session, space.last_file);
        let order = self.editor.buffers_by_recency();
        let rank: HashMap<BufferId, usize> = (order.iter().enumerate())
            .map(|(rank, buffer)| (*buffer, rank))
            .collect();
        let table = self.hosting.table();
        let theirs: Vec<BufferId> = table
            .iter()
            .filter(|session| !session.archived && self.space_of_session(session) == Some(at))
            .filter_map(|session| session.buffer.filter(|b| self.editor.buffer(*b).is_some()))
            .collect();
        let session = last_session.filter(|b| theirs.contains(b)).or_else(|| {
            let ranked = theirs
                .iter()
                .map(|&b| (*rank.get(&b).unwrap_or(&usize::MAX), b));
            first_session(ranked)
        });
        let is_file = |buffer: BufferId| {
            self.editor.buffer(buffer).is_some() && table.by_buffer(buffer).is_none()
        };
        let file = last_file.filter(|&b| is_file(b)).or_else(|| {
            let places = spaces.places();
            order.iter().copied().find(|&buffer| {
                is_file(buffer)
                    && (self.editor.buffer(buffer))
                        .and_then(oso_core::buffer::Buffer::path)
                        .is_some_and(|path| places.of(path) == Some(at))
            })
        });
        let file = match (session, file) {
            (None, None) => Some(scratch(&mut self.editor)),
            (_, file) => file,
        };
        self.watch.spaces.set_first_shown(at, session, file);
    }

    /// After a restart's windows are in: the space of the session the frame's tree shows is in
    /// front, in place of the one the tree was given as the record was read, before them. Not once
    /// a space was entered, nor where the tree shows no session (ADR 0136). None is, where that
    /// session is in no space (ADR 0194).
    pub(in crate::app) fn front_space_is_shown(&mut self) {
        if self.shows_one_in_no_space() {
            if self.watch.spaces.starts_with_none() {
                self.sessions_touched();
            }
            return;
        }
        let shown = tree_buffer_of(&self.editor)
            .and_then(|buffer| self.hosting.table().by_buffer(buffer))
            .and_then(|session| self.space_of_session(session));
        if let Some(at) = shown
            && self.watch.spaces.adopt_instead(at)
        {
            self.sessions_touched();
        }
    }

    /// Whether the frame's tree shows a session in no space.
    fn shows_one_in_no_space(&self) -> bool {
        tree_buffer_of(&self.editor)
            .and_then(|buffer| self.hosting.table().by_buffer(buffer))
            .is_some_and(|session| session.space.is_none())
    }

    /// The side `connection`'s page or file goes to instead of the side in front, and whose it is:
    /// its hosted session's space, while it is open and not in front, as no space is while spaces
    /// are off (ADR 0253, ADR 0292); for a session in no space the plain side, while spaces are on
    /// and its windows are not in front (ADR 0194).
    pub(in crate::app) fn session_space_away(
        &self,
        connection: Connection,
    ) -> Option<(AreaSide, Own)> {
        self.session_away(self.hosting.table().by_connection(connection)?)
    }

    /// The same of `session`, whether an agent of it is connected or not.
    pub(in crate::app) fn session_away(&self, session: &Hosted) -> Option<(AreaSide, Own)> {
        let own = if session.space.is_none() {
            Own::Plain
        } else {
            Own::Space(self.space_of_session(session)?)
        };
        Some((self.watch.spaces.away_side(own)?, own))
    }

    /// What the echo area adds of a page or a file that went to a space while spaces are off: the
    /// keys that turn them on, as bound now. Nothing while they are on.
    pub(in crate::app) fn way_to_spaces(&self) -> String {
        if !self.watch.spaces.is_off() {
            return String::new();
        }
        let keys = self.dispatcher.where_is(&self.editor, "spaces-mode");
        format!("; {keys} turns spaces on")
    }

    /// The space hosted session `session` is in: the one its record names, else the one it
    /// joined in this instance only.
    pub(in crate::app) fn space_of_session(&self, session: &Hosted) -> Option<usize> {
        if session.space.is_none() {
            return None;
        }
        let spaces = &self.watch.spaces;
        (session.space.space())
            .and_then(|id| spaces.find(id))
            .or_else(|| {
                self.watch
                    .joined
                    .get(&session.key)
                    .and_then(|id| spaces.find(id))
            })
    }
}

/// The buffer of the frame's tree's selected window, else of the one selected last, as the side
/// window is; of a selected docked window's host.
pub(super) fn tree_buffer_of(editor: &Editor) -> Option<BufferId> {
    (editor.window_by_id(editor.tree_window())).map(oso_core::window::Window::buffer)
}
