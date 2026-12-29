//! `@cursor`, `@region`, `@diagnostics`, `@stack` and `@variables` in a native session's composer (ADR 0373): what
//! they stand for, worked out before each frame for the row that says it, and at the send, which puts it in.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - `send::names` finds the names, `commands::agent_sessions` reads the editor, and `attaches` has
//!   the words.
//! - A send goes only with what the person was told: every name chosen from the list or shown by a
//!   stop, and each standing for what the row, or the last stop, said. Else it stops once: nothing
//!   is sent, the draft stays, and what would go is said.
//! - The row counts as said only where it has cells of its own, and there names the file and every
//!   place: `…:13-19` alone could be of another file than the person thinks.
//! - A send that stops says why, whatever the reason: [`Stop`] has one always.
//! - A draft is read again only once it changed, and what its names stand for by bounds alone.
//! - A file the list put in as `@PATH` is told as a name is: the row, or a stop, said that the session's
//!   program reads it. Its size is told as last looked at, by the thread that watches open files, and
//!   one that changed stops nothing. One gone, or whose open buffer holds a secret, stops every press.
//! - The message keeps both texts (`queue::Message`): it goes as expanded, once, and comes back as
//!   typed.

use std::path::{Path, PathBuf};

use oso_core::buffer::{Buffer, BufferId, DiskState};
use oso_core::editor::Editor;

use super::{SECRET, TOO_LONG};
use crate::app::App;
use crate::app::draw::attached_room;
use crate::commands::agent_sessions::{NO_SOURCE, Reference, Referred, referred, standing};
use crate::sessions::driver::Driver;
use crate::sessions::native::attaches::{Attaches, Draft, FileNamed, Stands, Unread, attaches};
use crate::sessions::native::queue::{MAX_MESSAGE, Message};
use crate::sessions::native::side;
use crate::sessions::send::{self, Named, Names, To, opens_mention, starts_command};
use crate::sessions::worker::SessionKey;

/// What a composer keeps of the names in its draft.
#[derive(Debug, Default)]
pub(in crate::app::sessions::hosting::native) struct Referring {
    /// The draft as it was last read.
    read: Option<Read>,
    /// What the row, or a send that stopped, last told the person.
    said: Option<Stands>,
    /// The files the row, or a send that stopped, last told of.
    said_files: Vec<PathBuf>,
    /// The row's words.
    row: Option<Attaches>,
}

/// A draft as far as its names go, as `buffer` had it at `revision`.
#[derive(Debug)]
struct Read {
    buffer: BufferId,
    revision: u64,
    names: Names,
    bytes: usize,
    command: bool,
    side: bool,
    /// It is a shell command: neither its names nor its files are references.
    shell: bool,
    refuses: Option<&'static str>,
}

/// What a send's names stood for as the person sent it.
pub(in crate::app::sessions::hosting::native) type Stood = Vec<(Reference, Referred)>;

impl Read {
    fn of(text: &str, id: BufferId, revision: u64) -> Self {
        // A shell command's `@` is its own (ADR 0374).
        let shell = send::shell::command(text).is_some();
        let names = match shell {
            true => Names::default(),
            false => send::names(text),
        };
        let side = side::typed(text).is_some();
        let command = starts_command(text.trim_start().chars()) && !side;
        // What is put after it would be inside.
        let refuses = if command || names.named.is_empty() {
            None
        } else if names.open_fence {
            Some("Close the code block first")
        } else if opens_mention(text.chars()) {
            Some("Close the quoted path first")
        } else {
            None
        };
        Self {
            buffer: id,
            revision,
            names,
            bytes: text.len(),
            command,
            side,
            shell,
            refuses,
        }
    }

    /// Each thing named, once, in the draft's order.
    fn references(&self) -> Vec<Reference> {
        let mut references = Vec::new();
        for named in &self.names.named {
            if !references.contains(&named.reference) {
                references.push(named.reference);
            }
        }
        references
    }

    /// The files the list put in it that the session's program is to read, each once, in its order.
    fn files<'e>(&self, editor: &'e Editor) -> Vec<&'e Path> {
        match self.shell {
            true => Vec::new(),
            false => editor.chosen_files(self.buffer),
        }
    }

    fn draft<'a>(&self, to: To<'a>, files: &'a [FileNamed]) -> Draft<'a> {
        Draft {
            to,
            bytes: self.bytes,
            command: self.command,
            refuses: self.refuses,
            files,
            reads: !self.command && !self.side,
        }
    }
}

/// Whether one of the names `named` in composer `id` was neither chosen nor shown since.
fn untold(editor: &Editor, id: BufferId, named: &[Named]) -> bool {
    (named.iter()).any(|named| !editor.is_chosen(id, &named.range))
}

/// The text of `buffer`, if a send would take it, or why not: it holds a secret, or is too long.
fn sendable(buffer: &Buffer) -> Result<String, &'static str> {
    if buffer.is_secret() {
        return Err(SECRET);
    }
    // Measured before it is copied.
    match buffer.text().len() <= MAX_MESSAGE {
        true => Ok(buffer.text().to_string()),
        false => Err(TOO_LONG),
    }
}

/// Why a send stopped, and where in the composer, if at a name.
#[derive(Debug)]
struct Stop {
    why: String,
    at: Option<(BufferId, usize)>,
    /// It may name what a debugger told, which no agent and no log gets (ADR 0371).
    withheld: bool,
}

impl Stop {
    fn at(why: impl Into<String>, id: BufferId, at: usize) -> Self {
        Self {
            why: why.into(),
            at: Some((id, at)),
            withheld: false,
        }
    }
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self {
            why,
            at: None,
            withheld: false,
        }
    }
}

impl From<&'static str> for Stop {
    fn from(why: &'static str) -> Self {
        why.to_owned().into()
    }
}

/// The composer closed under the send, which its callers looked for first.
const GONE: &str = "The composer is gone: nothing was sent";

impl App {
    /// Works out what the row of each composer that shows says goes with its draft, before a frame.
    pub(in crate::app) fn note_references(&mut self) {
        let keys: Vec<SessionKey> = self.hosting.natives.map.keys().copied().collect();
        for key in keys {
            self.note_references_of(key);
        }
    }

    fn note_references_of(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (host, referring) = (native.buffer, &mut native.composing.referring);
        (self.editor).set_reads_mentions(host, native.driver == Driver::Claude);
        let buffer = (native.composing.buffer)
            .and_then(|id| self.editor.buffer(id).map(|buffer| (id, buffer)));
        let Some((id, buffer)) = buffer else {
            *referring = Referring::default();
            return self.editor.set_attached(host, false);
        };
        let revision = buffer.revision();
        let read = &mut referring.read;
        if (read.as_ref()).is_none_or(|read| (read.buffer, read.revision) != (id, revision)) {
            // Its first bytes say whether there is any, in most drafts.
            let any = (buffer.text().chunks()).any(|chunk| chunk.contains(['@', '＠']));
            let text = any.then(|| sendable(buffer).ok()).flatten();
            *read = Some(Read::of(&text.unwrap_or_default(), id, revision));
        }
        let none = (read.as_ref())
            .is_none_or(|read| read.names.named.is_empty() && read.files(&self.editor).is_empty());
        if none {
            (referring.said, referring.row) = (None, None);
            referring.said_files.clear();
            return self.editor.set_attached(host, false);
        }
        let carrier = self.editor.dock_carrier(host);
        if carrier.is_none() {
            return;
        }
        self.editor.set_attached(host, true);
        let Some((stands, files, row)) = self.stand_now(key) else {
            return;
        };
        let told = (carrier.and_then(|id| self.editor.frame().attached(id)))
            .zip(row.as_ref())
            .is_some_and(|(cells, row)| row.tells(attached_room(cells)));
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let referring = &mut native.composing.referring;
            referring.row = row;
            if told {
                referring.said = Some(stands);
                referring.said_files = files;
            }
        }
    }

    /// What the names in native session `key`'s draft, as last read, stand for now, the files the list
    /// put in it, and its row's words.
    fn stand_now(&self, key: SessionKey) -> Option<(Stands, Vec<PathBuf>, Option<Attaches>)> {
        let native = self.hosting.natives.map.get(&key)?;
        let read = native.composing.referring.read.as_ref()?;
        let source = self.editor.reference_source();
        let stands = |reference: Reference| {
            let source = source.as_ref().ok_or_else(|| NO_SOURCE.to_owned())?;
            standing(source, reference).map_err(|why| why.to_string())
        };
        let stands: Stands = (read.references().into_iter())
            .map(|reference| (reference, stands(reference)))
            .collect();
        let to = self.composer_to(key, native.driver);
        let files: Vec<FileNamed> = (read.files(&self.editor).into_iter())
            .map(|path| self.file_named(path))
            .collect();
        let row = attaches(&stands, &read.draft(to, &files));
        let files = files.into_iter().map(|file| file.path).collect();
        Some((stands, files, row))
    }

    /// The file at `path`, one a draft names, as it was last seen: nothing here waits for a disk.
    fn file_named(&self, path: &Path) -> FileNamed {
        let size = match self.disk.seen_named(path) {
            _ if self.editor.withholds_file(path) => Err(Unread::Withheld),
            Some(DiskState::Gone) => Err(Unread::Gone),
            Some(DiskState::NotAFile) => Err(Unread::NotAFile),
            Some(DiskState::File(stamp)) => Ok(Some(stamp.len)),
            Some(DiskState::Unknown) | None => Ok(None),
        };
        FileNamed {
            path: path.to_owned(),
            size,
        }
    }

    /// Where native session `key`, on `driver`, runs, or will once it has started: a place is said
    /// from there, or whole if that is not known.
    fn composer_to(&self, key: SessionKey, driver: Driver) -> To<'_> {
        let directory = self.hosting.table.directory(key);
        To {
            directory: directory.unwrap_or(Path::new("")),
            driver,
        }
    }

    /// Whether native session `key`'s draft may go now with what its names stand for, which is given
    /// back: nothing for a draft without names. Else the send stops, and says why, or what would go.
    /// With `held`, a send that waited since then, the names stand for that.
    pub(super) fn names_agreed(&mut self, key: SessionKey, held: Option<Stood>) -> Option<Stood> {
        let agreed = self.names_or_stop(key, held).map_err(|stop| {
            let native = self.hosting.natives.map.get(&key);
            let read = native.and_then(|native| native.composing.referring.read.as_ref());
            let debugged = read.is_some_and(|read| {
                (read.names.named.iter()).any(|named| named.reference.is_debugged())
            });
            Stop {
                withheld: debugged,
                ..stop
            }
        });
        self.or_stopped(agreed)
    }

    /// What `gone` has, or nothing once the person was told why the send stopped.
    fn or_stopped<T>(&mut self, gone: Result<T, Stop>) -> Option<T> {
        match gone {
            Ok(gone) => Some(gone),
            Err(stop) => {
                if let Some((id, at)) = stop.at {
                    self.point_in_composer(id, at);
                }
                if stop.withheld {
                    self.editor.echo_withheld_text(stop.why);
                } else {
                    self.editor.message(stop.why);
                }
                None
            }
        }
    }

    /// [`App::names_agreed`], with why it stops. Each way out has a reason: a press that does
    /// nothing says so.
    fn names_or_stop(&mut self, key: SessionKey, held: Option<Stood>) -> Result<Stood, Stop> {
        let native = self.hosting.natives.map.get_mut(&key).ok_or(GONE)?;
        let id = native.composing.buffer.ok_or(GONE)?;
        let buffer = self.editor.buffer(id).ok_or(GONE)?;
        let text = sendable(buffer)?;
        let read = Read::of(&text, id, buffer.revision());
        let named = read.names.named.clone();
        let (references, command) = (read.references(), read.command);
        let refuses = read.refuses.is_some();
        let no_files = read.files(&self.editor).is_empty();
        native.composing.referring.read = Some(read);
        if named.is_empty() && no_files {
            return Ok(Vec::new());
        }
        let point = self.editor.current().0.selections.primary().cursor;
        let first = named.first().map_or(point, |named| named.range.start);
        let (stands, files, row) = self.stand_now(key).ok_or(GONE)?;
        let row = row.ok_or(GONE)?;
        let untold = untold(&self.editor, id, &named);
        // One the fix brought in is not among those that waited.
        let held = held.filter(|held| {
            let has = |reference| held.iter().any(|(of, _)| *of == reference);
            references.iter().all(|&reference| has(reference))
        });
        if !untold
            && !refuses
            && files.is_empty()
            && let Some(held) = held
        {
            return Ok(held);
        }
        // Names that waited stand for what they did then, so only a file or the draft stops them now.
        let lost = files.iter().any(|path| self.file_named(path).size.is_err());
        if row.warns && (held.is_none() || refuses || lost) {
            // The name that has nothing behind it, or the first.
            let nothing = stands.iter().find(|(_, stands)| stands.is_err());
            let at = nothing
                .and_then(|(of, _)| named.iter().find(|named| named.reference == *of))
                .map_or(first, |named| named.range.start);
            return Err(Stop::at(row.whole(), id, at));
        }
        let native = self.hosting.natives.map.get_mut(&key).ok_or(GONE)?;
        let referring = &mut native.composing.referring;
        let told = |file| referring.said_files.contains(file);
        // Without a name nothing else than the files was to be told.
        let moved = held.is_none() && !named.is_empty() && referring.said.as_ref() != Some(&stands);
        if untold || moved || !files.iter().all(told) {
            referring.said = Some(stands);
            referring.said_files = files;
            let whole = row.whole().to_owned();
            referring.row = Some(row);
            for named in named {
                self.editor.mark_chosen(id, named.range);
            }
            let send = (self.dispatcher).where_is(&self.editor, "native-composer-send");
            return Err(Stop::from(format!("{whole}: {send} sends")));
        }
        if let Some(held) = held {
            return Ok(held);
        }
        if named.is_empty() {
            return Ok(Vec::new());
        }
        let source = self.editor.reference_source().ok_or(NO_SOURCE)?;
        let room = MAX_MESSAGE.saturating_sub(text.len());
        (references.into_iter())
            .map(|of| referred(&source, of, command, room).map(|referred| (of, referred)))
            .collect::<Result<Stood, _>>()
            .map_err(|why| Stop::at(why.to_string(), id, first))
    }

    /// `typed`, the draft of native session `key`, as it goes with what its names `stood` for; or
    /// `None` if that is too long, which it says.
    pub(super) fn put_together(
        &mut self,
        key: SessionKey,
        typed: String,
        stood: &Stood,
    ) -> Option<Message> {
        if stood.is_empty() {
            return Some(typed.into());
        }
        let message = self.together(key, &typed, stood);
        self.or_stopped(message)
    }

    fn together(&self, key: SessionKey, typed: &str, stood: &Stood) -> Result<Message, Stop> {
        let native = self.hosting.natives.map.get(&key).ok_or(GONE)?;
        let read = native.composing.referring.read.as_ref().ok_or(GONE)?;
        let to = self.composer_to(key, native.driver);
        let text = send::expanded(typed, &read.names.named, stood, to, read.command);
        let text = text.map_err(|_| Stop {
            why: "The message is over 64 KiB with what goes with it".to_owned(),
            at: (native.composing.buffer).zip(read.names.named.first().map(|it| it.range.start)),
            withheld: false,
        })?;
        Ok(Message::new(text, typed))
    }

    /// Puts point at `offset` of composer `id`, if it is selected.
    fn point_in_composer(&mut self, id: BufferId, offset: usize) {
        if self.editor.current().0.buffer() == id {
            self.editor.current_mut().0.selections.move_primary(offset);
            self.editor.follow_cursor();
        }
    }
}

impl crate::app::sessions::NativeSessions {
    /// What the row of the composer of the session whose transcript is `host` says goes with its
    /// draft, if anything does.
    pub(in crate::app) fn attaches(&self, host: BufferId) -> Option<&Attaches> {
        let native = self.map.values().find(|native| native.buffer == host)?;
        native.composing.referring.row.as_ref()
    }

    /// These sessions, each with a name in its draft that has nothing behind it, for the reason `why`.
    #[cfg(test)]
    pub(in crate::app) fn stopped(mut self, why: &str) -> Self {
        let draft = Draft {
            to: To {
                directory: Path::new(""),
                driver: Driver::Claude,
            },
            bytes: 0,
            command: false,
            refuses: None,
            files: &[],
            reads: true,
        };
        for native in self.map.values_mut() {
            let stands: Stands = vec![(Reference::Region, Err(why.to_owned()))];
            native.composing.referring.row = attaches(&stands, &draft);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Mode, Replacement};
    use oso_core::editor::{ReferenceFiles, WalkEnd};

    use super::*;
    use crate::commands::agent_sessions::put_file;

    /// The names of composer `id` as a press reads them, and whether one would stop it.
    fn press(editor: &Editor, id: BufferId) -> (usize, bool) {
        let text = sendable(editor.buffer(id).unwrap()).unwrap();
        let read = Read::of(&text, id, 0);
        let named = &read.names.named;
        (named.len(), untold(editor, id, named))
    }

    /// Letters typed straight after a chosen name make it another word, which goes as text; without
    /// them it is the name chosen again, and one typed anew is not.
    #[test]
    fn a_chosen_name_typed_on_is_text_and_is_the_name_again_without_what_was_typed() {
        for more in ["x", "/x", ".rs", "@", "-old"] {
            let mut editor = Editor::default();
            let id = editor.add_buffer(Buffer::from_text("*compose: x*", "why @cursor"));
            editor.mark_chosen(id, 4..11);
            let mut edit = |range, text| {
                let edit = Replacement { range, text };
                editor.apply_edits(id, &[edit]).unwrap();
                press(&editor, id)
            };
            assert_eq!(edit(11..11, more), (0, false), "{more}: text");
            assert_eq!(edit(11..11 + more.len(), ""), (1, false), "{more}: gone");
        }
        let mut editor = Editor::default();
        let id = editor.add_buffer(Buffer::from_text("*compose: x*", "why @cursor"));
        editor.mark_chosen(id, 4..11);
        for (range, text) in [(10..11, "x"), (10..11, "r")] {
            editor
                .apply_edits(id, &[Replacement { range, text }])
                .unwrap();
        }
        assert_eq!(press(&editor, id), (1, true), "typed anew: it stops once");
    }

    /// A `!` put before a chosen file makes the draft a shell command, whose `@` is its own (ADR 0374).
    #[test]
    fn a_shell_command_reads_no_file() {
        let mut editor = Editor::default();
        let mut buffer = Buffer::from_text("*compose: x*", "cat ");
        buffer.set_mode(Mode::Composer);
        let id = editor.add_buffer(buffer);
        editor.show(id);
        editor.current_mut().0.selections.move_primary(4);
        let list = ReferenceFiles {
            root: "/work".into(),
            directory: "/work".into(),
            mentions: true,
            put: put_file,
        };
        (editor.open_reference_list(vec![], false, Some(list))).unwrap();
        let walk = editor.take_walk_request().unwrap().generation;
        editor.files_walked(walk, vec!["a.rs".into()], Some(WalkEnd { cut: false }));
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        let files = |editor: &Editor| {
            let text = sendable(editor.buffer(id).unwrap()).unwrap();
            Read::of(&text, id, 0).files(editor).len()
        };
        assert_eq!(files(&editor), 1);
        let mut edit = |range, text| {
            let edit = Replacement { range, text };
            editor.apply_edits(id, &[edit]).unwrap();
            files(&editor)
        };
        assert_eq!(edit(0..0, "!"), 0);
        assert_eq!(edit(0..0, " "), 1, "a blank before it sends it as text");
    }

    #[test]
    fn a_draft_no_send_takes_says_why() {
        let long = |len: usize| Buffer::from_text("*compose: x*", &"a".repeat(len));
        assert_eq!(sendable(&long(MAX_MESSAGE)).unwrap().len(), MAX_MESSAGE);
        assert_eq!(sendable(&long(MAX_MESSAGE + 1)), Err(TOO_LONG));
    }

    #[test]
    fn a_command_takes_places_a_side_question_all_and_an_open_fence_nothing() {
        let read = |text: &str| {
            let editor = Editor::default();
            let read = Read::of(text, editor.window().buffer(), 0);
            (read.command, read.refuses.is_some())
        };
        assert_eq!(read("/review @cursor"), (true, false));
        assert_eq!(read("/btw why @cursor"), (false, false));
        assert_eq!(read("why @cursor"), (false, false));
        assert_eq!(read("@cursor\n```\nlet"), (false, true));
        assert_eq!(read("@cursor @\"a b"), (false, true));
        assert_eq!(read("no name\n```"), (false, false));
    }
}
