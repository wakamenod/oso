//! The float `claude` opens over the sessions of the directory it would start in (ADR 0333):
//! `+ New session` first, selected, then those sessions not archived, newest first, at most
//! [`SHOWN`], the rest one row, `N older`, which `RET` opens and typing looks past. Each row
//! reads as the name Claude Code gave the session, else its recap, else its name as `*Spaces*`'
//! tree calls it, its age in one column and its name after it. The host keeps which session each
//! row's text stands for, and the sessions `TAB` marked, which `C-k` archives. Claude Code's names
//! are read on `oso-session-titles` as the float opens (`sessions::titles`), kept in memory
//! only, and fill in the rows of the float still open when they come.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use oso_core::complete::{Candidate, Picked};
use oso_core::editor::{CompletionStyle, PickAct, RowAction};
use oso_core::minibuffer::PromptId;
use oso_core::project::same_place;

use crate::app::{App, UserEvent};
use crate::commands::agent_sessions::PICK;
use crate::sessions::hosted::Run;
use crate::sessions::list::{Entry, Key, NEW_MARK, age_of, mark};
use crate::sessions::titles::{self, Found, Order};
use crate::sessions::transcripts::{Cache, MAX_TITLED};
use crate::sessions::worker::SessionKey;

/// The most sessions shown before the rest are one row.
pub(super) const SHOWN: usize = 10;

/// The new session's row's text.
const NEW: &str = "New session";

/// The cells the new session's row's place takes at most.
const PLACE_CELLS: usize = 40;

/// What a row of the float stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    New,
    Older,
    Session(SessionKey),
}

/// The float open, or last opened.
#[derive(Debug, Default)]
pub(in crate::app) struct Picker {
    prompt: Option<PromptId>,
    directory: PathBuf,
    marked: HashSet<SessionKey>,
    /// `N older` was picked: every session shows.
    all: bool,
    rows: HashMap<Box<str>, Pick>,
}

/// The names Claude Code gave the sessions, read from their transcripts, and the read under way.
#[derive(Debug, Default)]
pub(in crate::app) struct Titles {
    known: HashMap<SessionKey, String>,
    /// What earlier reads read, away while one is under way.
    cache: Cache,
    reading: bool,
    /// The float opened again while a read was under way: read once more after it.
    again: bool,
}

/// A session of the directory, as its row shows it.
pub(super) struct Here<'e> {
    pub entry: &'e Entry,
    /// What `*Spaces*`' tree calls it.
    pub label: &'e str,
    /// The name Claude Code gave it, if one was read.
    pub title: Option<&'e str>,
    pub key: SessionKey,
    /// When it last changed, in milliseconds since the epoch.
    pub changed: u64,
}

/// The rows of the float, and what each row's text stands for: `+ New session`, saying `place`,
/// then `here`'s sessions, newest first, those past [`SHOWN`] shown only once something is
/// typed, unless `all`, with `N older` for them until then; `marked` ones marked; their ages
/// as of `now`, in milliseconds since the epoch.
fn rows(
    place: String,
    mut here: Vec<Here<'_>>,
    (all, marked): (bool, &HashSet<SessionKey>),
    now: u64,
) -> (Vec<Candidate>, HashMap<Box<str>, Pick>) {
    here.sort_by_key(|session| std::cmp::Reverse(session.changed));
    let new = Candidate::picked(NEW, "", Picked::fact(place)).with_mark(NEW_MARK);
    let mut rows = vec![new];
    let mut picks = HashMap::from([(Box::from(NEW), Pick::New)]);
    let mut seen = HashSet::from([NEW.to_owned()]);
    for (nth, session) in here.iter().enumerate() {
        let entry = session.entry;
        // Claude Code's name for it, else its recap, else what the tree calls it.
        let recap = Some(entry.recap.trim()).filter(|recap| !recap.is_empty());
        let title = session.title.or(recap).unwrap_or(session.label);
        // Two that read alike are told apart by their names, as the switch's rows are.
        let text = if seen.insert(title.to_owned()) {
            title.to_owned()
        } else {
            format!("{title} ({})", entry.name)
        };
        let ago = Duration::from_millis(now.saturating_sub(session.changed));
        let name = if title == entry.name { "" } else { &entry.name };
        let picked = (Picked::fact(age_of(ago)).whole().in_column()).with_word_giving_way(name);
        let mut row = Candidate::picked(text.as_str(), "", picked)
            .with_mark(mark(entry.state))
            .also_matching(entry.name.as_str());
        if marked.contains(&session.key) {
            row = row.checked();
        }
        if nth >= SHOWN && !all {
            row = row.shown_by_input();
        }
        rows.push(row);
        picks.insert(text.into_boxed_str(), Pick::Session(session.key));
    }
    let older = if all {
        0
    } else {
        here.len().saturating_sub(SHOWN)
    };
    if older > 0 {
        let text = format!("{older} older");
        let row = Candidate::picked(text.as_str(), "", Picked::fact("RET shows them"));
        rows.push(row.hidden_by_input());
        picks.insert(text.into_boxed_str(), Pick::Older);
    }
    (rows, picks)
}

/// What the new session's row says of `directory`: its place, and that another runs there if
/// one does, as the question `claude` asks otherwise would (ADR 0121).
fn new_place(directory: &Path, home: Option<&Path>, another: bool) -> String {
    let place = crate::commands::shown_place(directory, home, PLACE_CELLS);
    if another {
        format!("{place} · another runs here")
    } else {
        place
    }
}

/// The label of the float over `directory`'s sessions.
fn label(directory: &Path) -> String {
    let name = directory.file_name().map_or_else(
        || directory.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    format!("Sessions in {name}: ")
}

/// Milliseconds since the epoch, as a session's record keeps when it changed.
fn epoch_millis(now: SystemTime) -> u64 {
    let since = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

impl App {
    /// `claude` with no prefix argument: the float over the sessions of the directory it would start
    /// in, where it has sessions not archived, else a new session there at once.
    pub(in crate::app) fn offer_sessions_here(&mut self) {
        let directory = match self.session_directory_here() {
            Ok(directory) => directory,
            Err(why) => return self.editor.message(why),
        };
        let any = (self.hosting.table().iter())
            .any(|session| !session.archived && same_place(&session.directory, &directory));
        if !any {
            return self.start_session(None, None, Some(directory));
        }
        self.watch.picker = Some(Picker {
            directory,
            ..Picker::default()
        });
        self.open_picker();
        self.read_titles();
    }

    /// Reads the names Claude Code gave the sessions of the picker's directory, newest first,
    /// on a thread of its own, or once more after the read under way.
    fn read_titles(&mut self) {
        let Some(directory) = self.watch.picker.as_ref().map(|p| p.directory.clone()) else {
            return;
        };
        if self.watch.titles.reading {
            self.watch.titles.again = true;
            return;
        }
        let mut here: Vec<_> = (self.hosting.table().iter())
            .filter(|session| !session.archived && same_place(&session.directory, &directory))
            .map(|s| (s.changed, (s.key, s.id.clone(), s.directory.clone())))
            .collect();
        if here.is_empty() {
            return;
        }
        here.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
        let wanted = (here.into_iter().take(MAX_TITLED))
            .map(|(_, s)| s)
            .collect();
        let cache = std::mem::take(&mut self.watch.titles.cache);
        self.watch.titles.reading = true;
        let waker = std::sync::Mutex::new(self.waker.clone());
        let spawned = titles::spawn(Order { cache, wanted }, move |found| {
            waker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .send(UserEvent::SessionTitles(Box::new(found)));
        });
        if let Err(e) = spawned {
            log::warn!("the sessions' names cannot be read: {e}");
            self.watch.titles.reading = false;
        }
    }

    /// The names read: kept, and shown in the float if it is still open.
    pub(in crate::app) fn session_titles_found(&mut self, found: Found) {
        let known = &mut self.watch.titles;
        known.reading = false;
        known.cache = found.cache;
        for (key, title) in found.titles {
            match title {
                Some(title) => known.known.insert(key, title),
                None => known.known.remove(&key),
            };
        }
        if std::mem::take(&mut known.again) {
            self.read_titles();
        }
        let open = self.watch.picker.as_ref().and_then(|p| p.prompt);
        if open.is_some() && open == self.editor.prompt().map(oso_core::minibuffer::Prompt::id) {
            self.picker_refresh();
        }
    }

    /// Opens the float over the sessions of the picker's directory, as they are now.
    fn open_picker(&mut self) {
        let Some(directory) = self.watch.picker.as_ref().map(|p| p.directory.clone()) else {
            return;
        };
        let items = self.picker_rows();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let label = label(&directory);
        let editor = &mut self.editor;
        let opened = self.dispatcher.read_for_host(editor, PICK, |editor| {
            let prompt = editor.open_completion_as(label, PICK, items, style)?;
            editor.keep_out_of_history(prompt);
            Ok(prompt)
        });
        if opened.is_none() {
            self.watch.picker = None;
            return self
                .editor
                .message("A prompt is open; the sessions here were not offered");
        }
        if let Some(picker) = &mut self.watch.picker {
            picker.prompt = opened;
        }
        self.request_redraw();
    }

    /// The float's rows as the sessions are now, keeping what each stands for.
    fn picker_rows(&mut self) -> Arc<[Candidate]> {
        let Some(picker) = self.watch.picker.as_ref() else {
            return Arc::from([]);
        };
        let directory = picker.directory.clone();
        let entries = self.session_entries(Instant::now());
        let names = self.watch.list.tree_names(&entries);
        let table = self.hosting.table();
        let known = &self.watch.titles.known;
        let here: Vec<Here<'_>> = (entries.iter().zip(&names))
            .filter(|(entry, _)| !entry.archived)
            .filter_map(|(entry, called)| {
                let Key::Hosted(key) = entry.key else {
                    return None;
                };
                let session = table.get(key)?;
                same_place(&session.directory, &directory).then_some(Here {
                    entry,
                    label: called.label,
                    title: known.get(&key).map(String::as_str),
                    key,
                    changed: session.changed,
                })
            })
            .collect();
        let another = table.runs_in(&directory);
        let place = new_place(&directory, self.editor.home(), another);
        let now = epoch_millis(SystemTime::now());
        let picker = self.watch.picker.as_ref().expect("looked at above");
        let (rows, picks) = rows(place, here, (picker.all, &picker.marked), now);
        if let Some(picker) = &mut self.watch.picker {
            picker.rows = picks;
        }
        rows.into()
    }

    /// Carries out what a key of the float asks.
    pub(in crate::app) fn on_pick(&mut self, act: PickAct) {
        match act {
            PickAct::Offer => self.offer_sessions_here(),
            PickAct::Take(text) => self.picked(&text),
            PickAct::Mark => self.picker_mark(),
            PickAct::Archive => self.picker_archive(),
        }
    }

    /// The row `text`, picked with `RET`: a new session, every session, or the one it stands for.
    fn picked(&mut self, text: &str) {
        let Some(picker) = self.watch.picker.as_mut() else {
            return self
                .editor
                .message("No sessions were offered: C-c a c offers them");
        };
        let Some(pick) = picker.rows.get(text).copied() else {
            return self.editor.message("No such session here");
        };
        match pick {
            Pick::New => {
                let directory = std::mem::take(&mut picker.directory);
                self.watch.picker = None;
                self.start_session_picked(directory);
            }
            Pick::Older => {
                picker.all = true;
                self.open_picker();
            }
            Pick::Session(key) => {
                self.watch.picker = None;
                let stopped = (self.hosting.table().get(key))
                    .is_some_and(|session| matches!(session.run, Run::Stopped));
                self.show_session(key);
                if stopped {
                    self.on_session(key, RowAction::Resume);
                }
            }
        }
    }

    /// The float's selected row, while its prompt is the one open.
    fn picker_selected(&self) -> Option<Pick> {
        let picker = self.watch.picker.as_ref()?;
        let prompt = self.editor.prompt()?;
        (Some(prompt.id()) == picker.prompt).then_some(())?;
        let text = prompt.candidates()?.selected_candidate()?.text();
        picker.rows.get(text).copied()
    }

    /// Gives the float its rows again, as marks or the sessions changed.
    fn picker_refresh(&mut self) {
        let rows = self.picker_rows();
        if let Some(prompt) = self.watch.picker.as_ref().and_then(|p| p.prompt) {
            self.editor.give_rows(prompt, rows, false);
        }
        self.request_redraw();
    }

    /// `TAB`: marks the selected session, or unmarks it, and selects the next row.
    fn picker_mark(&mut self) {
        let Some(Pick::Session(key)) = self.picker_selected() else {
            return self.editor.message("Only a session's row is marked");
        };
        if let Some(picker) = &mut self.watch.picker
            && !picker.marked.remove(&key)
        {
            picker.marked.insert(key);
        }
        self.picker_refresh();
        // The last row has none after it, and stays selected.
        let _ = self.editor.move_completion(1);
    }

    /// `C-k`: archives the marked sessions, else the selected one, and the float stays, without
    /// them.
    fn picker_archive(&mut self) {
        let marked: Vec<SessionKey> = (self.watch.picker.as_ref())
            .map(|picker| picker.marked.iter().copied().collect())
            .unwrap_or_default();
        let keys = if marked.is_empty() {
            match self.picker_selected() {
                Some(Pick::Session(key)) => vec![key],
                _ => return self.editor.message("Only a session's row is archived"),
            }
        } else {
            marked
        };
        let mut names = Vec::new();
        for key in keys {
            let Some(session) = self.hosting.table().get(key).filter(|s| !s.archived) else {
                continue;
            };
            names.push(session.name.clone());
            self.on_session(key, RowAction::Archive);
        }
        if let Some(picker) = &mut self.watch.picker {
            picker.marked.clear();
        }
        let said = match names.as_slice() {
            [] => return self.picker_refresh(),
            [one] => format!("Archived {one}"),
            many => format!("Archived {} sessions", many.len()),
        };
        self.editor
            .message(format!("{said}; *Spaces*' Archived brings them back"));
        self.picker_refresh();
    }
}

#[cfg(test)]
#[path = "picker_tests.rs"]
mod tests;
