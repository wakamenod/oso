//! The session switches' lists (ADR 0121, ADR 0136, as amended): `session-switch`'s every
//! session and `space-session-switch`'s the space in front's, in the order given: the space in
//! front's first, each group by its buffers' order, the one shown last first and the one the
//! tree's selected window shows last, so that `RET` alone shows the session the person was at
//! before. That order moves with the buffer selected, so the lists are made again once another
//! is. Each row begins with the session's mark, as its row in `*Spaces*` does, and reads as
//! `*Spaces*`' tree calls the session, its title where its name is its worktree's, with its
//! name in the annotation then; where two would read alike, with its name after it, then with
//! `name@space` for a name shared with another space's session (ADR 0275), else its buffer's
//! name. Where its space has two or more repositories, the space in front's list names its
//! session's in a column of its own that input matches too, and every space's names it after the
//! space (ADR 0332). The host keeps which session each text stands for, as a title moves on while
//! a prompt still shows the list it opened with.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::collections::HashMap;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;

use super::placing::tree_buffer_of;
use crate::app::App;
use crate::commands::agent_sessions::{SESSIONS_LIST, SPACE_SESSIONS_LIST};
use crate::sessions::identity::qualified;
use crate::sessions::list::{Entry, Key, mark};
use crate::sessions::worker::SessionKey;

/// The most texts [`Named`] keeps: past it, the ones the lists show now alone. oso keeps 256
/// sessions, and each title it had stays until then.
const NAMED_MOST: usize = 1024;

/// The session each text the switches listed stands for: the lists' now, and those of earlier
/// lists while their sessions are kept, so that a prompt opened before a title moved on still
/// shows the session picked.
#[derive(Debug, Default)]
pub(super) struct Named(HashMap<Box<str>, SessionKey>);

impl Named {
    /// Keeps `now`, each text for its session, over what earlier lists said, and forgets what
    /// they said of sessions not `kept`.
    fn keep(&mut self, now: Vec<(Box<str>, SessionKey)>, kept: impl Fn(SessionKey) -> bool) {
        self.0.retain(|_, key| kept(*key));
        if self.0.len() + now.len() > NAMED_MOST {
            self.0.clear();
        }
        self.0.extend(now);
    }

    fn get(&self, text: &str) -> Option<SessionKey> {
        self.0.get(text).copied()
    }
}

/// A session's row in the switches: whether it is the space in front's, whether the tree's
/// selected window shows it, its buffer's place in the buffers' order, and its candidates, of
/// every space's and of the one in front's.
struct Row {
    here: bool,
    selected: bool,
    rank: usize,
    every: Candidate,
    front: Candidate,
}

/// What a session reads as in the switches before two are told apart: as the tree calls it, its
/// name and its buffer's name.
struct Called<'a> {
    label: &'a str,
    name: &'a str,
    buffer: &'a str,
    /// Its space's slug, which tells a name shared with another space's session apart.
    space: Option<&'a str>,
}

impl App {
    /// Gives the switches their lists, made from `entries`.
    pub(super) fn switch_lists(&mut self, entries: &[Entry]) {
        let selected = tree_buffer_of(&self.editor);
        self.watch.switches_for = selected;
        let rank: HashMap<BufferId, usize> = (self.editor.buffers_by_recency().into_iter())
            .enumerate()
            .map(|(rank, buffer)| (buffer, rank))
            .collect();
        let front = (self.watch.spaces.current())
            .and_then(|at| self.watch.spaces.get(at))
            .map(|space| space.id().clone());
        let none = self.watch.spaces.none_in_front();
        let names = self.watch.list.tree_names(entries);
        let listed: Vec<_> = (entries.iter().zip(&names))
            .filter(|(entry, _)| !entry.archived)
            .filter_map(|(entry, called)| {
                let Key::Hosted(key) = entry.key else {
                    return None;
                };
                let buffer = self.hosting.table().get(key)?.buffer?;
                let buffer_name = self.editor.buffer(buffer)?.name();
                Some((entry, called, key, buffer, buffer_name))
            })
            .collect();
        let called: Vec<Called<'_>> = (listed.iter())
            .map(|(entry, called, key, _, buffer)| Called {
                label: called.label,
                name: &entry.name,
                buffer,
                space: self.watch.space_slug(*key),
            })
            .collect();
        let texts = texts(&called);
        let mut named = Vec::with_capacity(listed.len());
        let mut rows = Vec::with_capacity(listed.len());
        for ((entry, called, key, buffer, buffer_name), text) in listed.iter().zip(texts) {
            // Its name where the text does not say it, and its tag, then its branch and what
            // it says.
            let mut tail = String::new();
            let name = (called.label != entry.name).then_some(entry.name.as_str());
            let parts = (name.into_iter().chain(called.tag))
                .chain(entry.branch.as_deref())
                .chain([entry.said()]);
            for part in parts.filter(|part| !part.is_empty()) {
                tail.push_str(" · ");
                tail.push_str(part);
            }
            let state = entry.state;
            // The space is named only where every space's sessions are listed, with the
            // repository after it where the space has two or more (ADR 0332).
            let every = match called.repository {
                Some(repository) => format!("{state} · {} · {repository}{tail}", entry.space),
                None => format!("{state} · {}{tail}", entry.space),
            };
            rows.push(Row {
                here: (front.is_some() && entry.space_id == front) || (none && entry.no_space),
                selected: Some(*buffer) == selected,
                rank: rank.get(buffer).copied().unwrap_or(usize::MAX),
                // Its buffer's name, typed or from the prompt's history, still picks it.
                every: (Candidate::new(text.as_str(), "", every).with_mark(mark(state)))
                    .also_matching(*buffer_name),
                front: (Candidate::new(text.as_str(), "", format!("{state}{tail}")))
                    .with_mark(mark(state))
                    .with_aside(called.repository.unwrap_or_default())
                    .also_matching(*buffer_name),
            });
            named.push((text.into_boxed_str(), *key));
        }
        let table = self.hosting.table();
        (self.watch.switch_names).keep(named, |key| table.get(key).is_some());
        let (every, here) = ordered(rows);
        self.editor.set_listed(SESSIONS_LIST, every);
        self.editor.set_listed(SPACE_SESSIONS_LIST, here);
    }

    /// Whether the tree's selected window shows another buffer than when the switches' lists
    /// were made, which moves their order.
    pub(super) fn switch_order_moved(&self) -> bool {
        tree_buffer_of(&self.editor) != self.watch.switches_for
    }

    /// The session a switch's answer `text` stands for: a row the switches listed, else a
    /// session buffer's name, as an agent and an earlier answer may give.
    pub(super) fn switched_to(&self, text: &str) -> Option<SessionKey> {
        let listed = self.watch.switch_names.get(text);
        let kept = listed.filter(|key| self.hosting.table().get(*key).is_some());
        kept.or_else(|| self.session_named(text))
    }
}

/// The text each of `called` reads as: as the tree calls it; where two would read alike, with
/// its name after it; and where they still would, its buffer's name.
fn texts(called: &[Called<'_>]) -> Vec<String> {
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for one in called {
        *labels.entry(one.label).or_default() += 1;
    }
    let texts: Vec<String> = (called.iter())
        .map(|one| match labels[one.label] {
            1 => one.label.to_owned(),
            _ => format!("{} ({})", one.label, one.name),
        })
        .collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for text in &texts {
        *seen.entry(text).or_default() += 1;
    }
    let alike: Vec<bool> = texts.iter().map(|text| seen[text.as_str()] > 1).collect();
    // Two alike still: a name shared with another space's session says its space, `name@space`
    // (ADR 0275); else the buffer's name, which no other buffer has.
    (texts.iter().zip(alike).zip(called))
        .map(|((text, alike), one)| match (alike, one.space) {
            (false, _) => text.clone(),
            (true, Some(space)) if one.label == one.name => qualified(one.name, space),
            (true, Some(space)) => format!("{} ({})", one.label, qualified(one.name, space)),
            (true, None) => one.buffer.to_owned(),
        })
        .collect()
}

/// The lists of `rows`: every space's, the space in front's first; and the space in front's
/// alone. Each group by the buffers' order, the selected window's last.
fn ordered(mut rows: Vec<Row>) -> (Arc<[Candidate]>, Arc<[Candidate]>) {
    rows.sort_by_key(|row| (!row.here, row.selected, row.rank));
    let mut every = Vec::with_capacity(rows.len());
    let mut here = Vec::new();
    for row in rows {
        if row.here {
            here.push(row.front);
        }
        every.push(row.every);
    }
    (every.into(), here.into())
}

#[cfg(test)]
mod tests {
    use oso_core::complete::Candidate;

    use super::{Called, Named, Row, ordered, texts};
    use crate::sessions::worker::SessionKey;

    fn row(name: &str, here: bool, selected: bool, rank: usize) -> Row {
        Row {
            here,
            selected,
            rank,
            every: Candidate::new(name, "", ""),
            front: Candidate::new(name, "", ""),
        }
    }

    fn names(list: &[Candidate]) -> Vec<&str> {
        list.iter().map(Candidate::text).collect()
    }

    #[test]
    fn the_space_in_front_comes_first_the_one_shown_last_first_the_selected_one_last() {
        let (every, here) = ordered(vec![
            row("away-old", false, false, 9),
            row("here-selected", true, true, 0),
            row("away-new", false, false, 1),
            row("here-old", true, false, 7),
            row("here-new", true, false, 2),
            row("no-place", true, false, usize::MAX),
        ]);
        assert_eq!(
            names(&every),
            [
                "here-new",
                "here-old",
                "no-place",
                "here-selected",
                "away-new",
                "away-old"
            ]
        );
        assert_eq!(
            names(&here),
            ["here-new", "here-old", "no-place", "here-selected"]
        );
    }

    #[test]
    fn with_no_space_in_front_every_session_is_listed_and_none_here() {
        let (every, here) = ordered(vec![row("b", false, false, 3), row("a", false, false, 1)]);
        assert_eq!(names(&every), ["a", "b"]);
        assert!(here.is_empty());
    }

    fn called<'a>(label: &'a str, name: &'a str, buffer: &'a str) -> Called<'a> {
        Called {
            label,
            name,
            buffer,
            space: None,
        }
    }

    #[test]
    fn a_row_reads_as_the_tree_calls_it_and_two_alike_say_their_names() {
        let texts = texts(&[
            called("Fix the login redirect", "fix-login", "*claude: fix-login*"),
            called("Claude Code", "cef-probe", "*claude: cef-probe*"),
            called("Claude Code", "lsp-2", "*claude: lsp-2*"),
            called("oso-2", "oso-2", "*claude: oso-2*"),
        ]);
        assert_eq!(
            texts,
            [
                "Fix the login redirect",
                "Claude Code (cef-probe)",
                "Claude Code (lsp-2)",
                "oso-2"
            ]
        );
    }

    #[test]
    fn rows_that_still_read_alike_with_their_names_read_as_their_buffers() {
        // A title that reads as another session's with its name.
        let texts = texts(&[
            called("a (b)", "a-dir", "*claude: a-dir*"),
            called("a", "b", "*claude: b*"),
            called("a", "c", "*claude: c*"),
        ]);
        assert_eq!(texts, ["*claude: a-dir*", "*claude: b*", "a (c)"]);
    }

    #[test]
    fn a_name_shared_with_another_space_s_session_says_its_space() {
        let in_space = |label, name, buffer, space| Called {
            space: Some(space),
            ..called(label, name, buffer)
        };
        let texts = texts(&[
            in_space("api", "api", "*claude: api*", "fix-login"),
            in_space("api", "api", "*claude: api@billing*", "billing"),
            in_space("Claude Code", "web", "*claude: web*", "fix-login"),
            in_space("Claude Code", "web", "*claude: web@billing*", "billing"),
        ]);
        assert_eq!(
            texts,
            [
                "api@fix-login",
                "api@billing",
                "Claude Code (web@fix-login)",
                "Claude Code (web@billing)"
            ]
        );
    }

    #[test]
    fn a_text_an_earlier_list_gave_still_stands_for_its_session_while_it_is_kept() {
        let (one, two): (SessionKey, SessionKey) = (1, 2);
        let mut named = Named::default();
        named.keep(vec![("Old title".into(), one)], |_| true);
        named.keep(vec![("New title".into(), one), ("b".into(), two)], |_| true);
        assert_eq!(named.get("Old title"), Some(one));
        assert_eq!(named.get("New title"), Some(one));
        // A text another session reads as now stands for that one.
        named.keep(vec![("Old title".into(), two)], |_| true);
        assert_eq!(named.get("Old title"), Some(two));
        // A session no longer kept is forgotten with every text it had.
        named.keep(Vec::new(), |key| key != one);
        assert_eq!(named.get("New title"), None);
        assert_eq!(named.get("b"), Some(two));
    }
}
