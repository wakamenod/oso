//! The prompt that reads a path, served from the lister's threads, and the files commands asked
//! to visit (ADR 0087).
//!
//! Must not depend on: key presses or how a frame is drawn. Directories are listed on the
//! lister's threads, never here.

use std::ffi::OsString;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use oso_core::complete::{Name, NameKind, WORD_GAP};
use oso_core::editor::Looked;

use super::{App, UserEvent, Waker};
use crate::lister::{Answer, Kind, LeadsTo, Lister, Look};

/// The lister for the app, so that its limits hold for the process, waking the event loop with
/// [`UserEvent::Listed`].
pub(super) fn lister(waker: &Waker) -> Lister {
    let waker = Mutex::new(waker.clone());
    Lister::new(move || {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::Listed)
    })
}

impl App {
    /// Starts what commands asked for files: the directories the prompt that reads a path needs
    /// listed, and the files to visit.
    pub(super) fn serve_files(&mut self) {
        self.serve_files_of(None);
    }

    /// [`Self::serve_files`], a visit of `one_name` loaded as the agent channel loads one: a
    /// file with a second name is refused (ADR 0085), as a review's jump to its source asks.
    pub(super) fn serve_files_of(&mut self, one_name: Option<&std::path::Path>) {
        for directory in self.editor.take_file_requests() {
            // A generation is not needed: listings are kept by directory for the prompt's life.
            self.lister.list(directory, 0);
        }
        for (directory, names) in self.editor.take_file_looks() {
            let names = names.into_iter().map(OsString::from).collect();
            self.lister.look(directory, names, 0);
        }
        for asked in self.editor.take_asked_visits() {
            let checked = one_name.is_some_and(|path| {
                std::path::absolute(path).ok() == std::path::absolute(&asked.path).ok()
            });
            if let Some(buffer) = self.visit_with(asked.path, asked.limit, checked) {
                self.editor.show(buffer);
                // The person's visit goes in the recent files once loaded (ADR 0148).
                if asked.by == oso_core::buffer::Acted::Person {
                    self.await_recent(buffer, asked.from_recent);
                }
            }
            self.request_redraw();
        }
    }

    /// The lister answered: gives the prompt what it found.
    pub(super) fn listed(&mut self) {
        let mut changed = false;
        let now = SystemTime::now();
        for answer in self.lister.take() {
            let (directory, entries, truncated) = match answer {
                Answer::Dired(answer) => {
                    changed |= self.dired_answered(*answer);
                    continue;
                }
                Answer::Listed {
                    directory,
                    entries,
                    truncated,
                    ..
                } => (directory, entries, truncated),
                Answer::Looked {
                    directory,
                    looks,
                    missed,
                    ..
                } => {
                    // A name that could not be looked at is answered as found to be no directory,
                    // with nothing to say of it, so that nothing waits for it (ADR 0114). Its 0
                    // bytes only mean that `C-x C-f` does not ask first: the loader compares the
                    // size of the file it opened with the limit before it reads any of it, so a
                    // file past it still stops there and asks (ADR 0087).
                    let missed = missed
                        .iter()
                        .map(|name| (name.to_string_lossy().into_owned(), Looked::default()));
                    let looks = looks
                        .iter()
                        .map(|look| looked(look, now))
                        .chain(missed)
                        .collect();
                    self.editor.file_looked(&directory, looks);
                    changed = true;
                    continue;
                }
            };
            let names = entries.ok().map(|entries| {
                // A name that is not UTF-8 is left out, as a path made from a lossy copy of it
                // would name another file.
                entries
                    .iter()
                    .filter_map(|entry| Some((entry, entry.name.to_str()?)))
                    .map(|(entry, name)| Name {
                        name: name.to_owned(),
                        kind: match entry.kind {
                            Kind::File => NameKind::File,
                            Kind::Directory => NameKind::Directory,
                            Kind::Link => NameKind::Link,
                            Kind::Other => NameKind::Other,
                        },
                    })
                    .collect::<Arc<[Name]>>()
            });
            self.editor.file_listed(directory, names, truncated);
            changed = true;
        }
        self.serve_files();
        if changed {
            self.request_redraw();
        }
    }

    /// The prompt that read a path has closed: what waits for its listings goes.
    pub(super) fn forget_listings(&mut self) {
        // Only once it has closed: a question over it must not drop what it waits for.
        if !self.editor.file_prompt_open() {
            self.lister.forget();
        }
    }
}

/// What a row shows of a name looked at (ADR 0330): a file's age and size, with a lock if no one
/// may write to it; where a link leads; and of a directory nothing but its name.
fn looked(look: &Look, now: SystemTime) -> (String, Looked) {
    let kind = look.mode & 0o170_000;
    let directory = kind == 0o040_000;
    let link = look.target.is_some();
    let file = !directory && !link;
    let mut words = Vec::new();
    if look.leads_to == Some(LeadsTo::Missing) {
        words.push("missing");
    }
    if look.others && !directory {
        words.push("another user's");
    }
    let size = || crate::dispatch::size(usize::try_from(look.len).unwrap_or(usize::MAX));
    let looked = Looked {
        age: (look.modified.filter(|_| file)).map_or_else(String::new, |then| age(now, then)),
        size: if file { size() } else { String::new() },
        leads: (look.target.as_ref()).map_or_else(String::new, |to| to.display().to_string()),
        word: words.join(WORD_GAP),
        locked: kind == 0o100_000 && look.mode & 0o222 == 0,
        bytes: look.len,
        directory: directory || look.leads_to == Some(LeadsTo::Directory),
    };
    (look.name.to_string_lossy().into_owned(), looked)
}

/// How long ago `then` was, as marginalia says it: `now`, `5 min ago`, `3 days ago`.
fn age(now: SystemTime, then: SystemTime) -> String {
    let seconds = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    let (count, unit) = match seconds {
        0..60 => return "now".to_owned(),
        60..3600 => (seconds / 60, "min"),
        3600..86_400 => (seconds / 3600, "hour"),
        86_400..2_592_000 => (seconds / 86_400, "day"),
        2_592_000..31_536_000 => (seconds / 2_592_000, "month"),
        _ => (seconds / 31_536_000, "year"),
    };
    let plural = if count == 1 || unit == "min" { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_a_file_s_age_and_size_a_link_s_end_and_no_more_of_a_directory() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100_000_000);
        let look = |mode, target: Option<&str>, leads_to| Look {
            name: "x".into(),
            mode,
            len: 1536,
            modified: Some(now - Duration::from_secs(7200)),
            others: false,
            target: target.map(Into::into),
            leads_to,
        };
        let said = |look: &Look| looked(look, now).1;
        let file = said(&look(0o100_644, None, None));
        assert_eq!((&*file.age, &*file.size), ("2 hours ago", "1.5k"));
        assert!(!file.locked && !file.directory && file.word.is_empty());
        assert!(
            said(&look(0o100_555, None, None)).locked,
            "no one may write"
        );
        assert!(!said(&look(0o100_464, None, None)).locked, "some may");
        // Where the system has no such bits, nothing says it is locked.
        assert!(!said(&look(0, None, None)).locked);
        let directory = said(&look(0o040_555, None, None));
        let plain = Looked {
            bytes: 1536,
            directory: true,
            ..Looked::default()
        };
        assert_eq!(directory, plain);
        let mut link = look(0o120_555, Some("../gone"), Some(LeadsTo::Missing));
        link.others = true;
        let link = said(&link);
        assert_eq!((&*link.leads, &*link.age, &*link.size), ("../gone", "", ""));
        assert_eq!(link.word, "missing · another user's");
        assert!(!link.locked && !link.directory);
        let leads = said(&look(0o120_755, Some("src"), Some(LeadsTo::Directory)));
        assert!(leads.directory && leads.word.is_empty());
    }

    #[test]
    fn an_age_reads_as_marginalia_says_it() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100_000_000);
        let ago = |seconds| age(now, now - Duration::from_secs(seconds));
        assert_eq!(ago(10), "now");
        assert_eq!(ago(300), "5 min ago");
        assert_eq!(ago(3600), "1 hour ago");
        assert_eq!(ago(3 * 86_400), "3 days ago");
        assert_eq!(
            age(now, now + Duration::from_secs(5)),
            "now",
            "a time ahead"
        );
    }
}
