//! Buffers: the text of a file, with its display model (ADR 0022, ADR 0040).
//!
//! Must not depend on: `window`, `editor` or `command`, or file I/O; a buffer
//! does not know who shows it or who reads the file.
//!
//! A file buffer starts empty and read-only, and fills in as the loading
//! thread hands over snapshots ([`Buffer::apply_load`]). Buffers with
//! invalid UTF-8, and binary files, stay read-only and can never be saved.
//!
//! Edits are atomic (ADR 0053). They are made on clones of the rope and the
//! display map, both O(1) to clone, and committed by moves that cannot panic.
//! A panic in a command leaves a buffer before the edit or after it. The editor
//! maps cursors between the two steps, since a buffer does not know its windows.

use std::fmt;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::decode::{FileInfo, InvalidBytes};
use crate::display_map::{DisplayMap, DisplaySnapshot, TabWidth};
use crate::editorconfig::Applied;
use crate::indent::{Origins, Settings};
use crate::load::{self, LoadSnapshot, Progress};
use crate::rope::Rope;
use crate::secret;
use crate::selection::OffsetEdit;
pub use crate::undo::ContentId;
use crate::undo::History;

mod agent;
mod baseline;
mod carried;
mod conflicts;
mod crossing;
mod diagnosed;
mod edit;
mod edited;
mod fields;
mod folds;
mod highlighting;
mod internal;
mod mode;
mod names;
mod naming;
mod page;
mod pictures;
mod read_only;
mod recovery;
mod reload;
mod server;
pub(crate) use reload::Noticed;
mod copy_marks;
mod sliced;
mod splice;
mod starts;
mod terminal;
mod trim;
mod view;
pub(crate) use trim::{Reads, TooLong, Trim, TrimRules, as_spans, trailing_whitespace};

pub use crate::secret::{Verdict, WhyWithheld};
pub use agent::ChangedBy;
pub use baseline::{Baseline, DiskState, FileStamp};
pub use carried::FileFacts;
pub use copy_marks::CopyMarks;
#[cfg(test)]
pub(crate) use crossing::SeenGroup;
pub(crate) use crossing::StagedCrossing;
pub(crate) use edit::{Rewrap, StagedEdit};
pub(crate) use edited::{EditedLines, Tracking, join_touching};
pub(crate) use fields::{Fields, differing};
pub(crate) use mode::Reveal;
pub use mode::{ImageFormat, Mode, SqlDialect, SqlDialects};
pub(crate) use names::{base as file_base, distinct as distinct_names};
pub use page::{PageDownloads, PageKeys, PageLine, PageMark, PageSecurity};
pub use pictures::{PictureGrid, PictureStep, PictureTile};
pub use read_only::ReadOnly;
pub use server::ServerMark;
pub(crate) use sliced::{Budget, FOLLOW_WORK, PIECE, SPLICE_WORK};
use splice::normalized;
pub(crate) use starts::Waits;
pub use starts::{Acted, Runs, Start, Starts};

/// Identifies a buffer in its [`Editor`](crate::editor::Editor).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BufferId(pub(crate) u64);

impl BufferId {
    /// The number behind the id, for showing it outside the editor.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// One replacement: the bytes in `range` become `text`.
///
/// `range` is clamped as in [`Rope::replace`]: to the text, to character
/// starts, and a reversed range becomes empty at its start. It has no `Debug`,
/// so that its text cannot reach a log.
#[derive(Clone)]
pub struct Replacement<'a> {
    pub range: Range<usize>,
    pub text: &'a str,
}

/// Why an edit, an undo or a redo did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditError {
    /// The buffer cannot be edited, for this reason.
    ReadOnly(ReadOnly),
    /// No buffer has the id.
    NoSuchBuffer,
    /// The history has nothing more to undo.
    NoUndo,
    /// The history has nothing more to redo.
    NoRedo,
    /// An undo or a redo staged over several turns found the buffer changed under it, and
    /// changed nothing (ADR 0119).
    Abandoned,
}

impl fmt::Display for EditError {
    /// The message Emacs shows, which never quotes the text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ReadOnly(ReadOnly::Field) => "Text is read-only",
            Self::ReadOnly(_) => "Buffer is read-only",
            Self::NoSuchBuffer => "No such buffer",
            Self::NoUndo => "No further undo information",
            Self::NoRedo => "No further redo information",
            Self::Abandoned => "Undo or redo abandoned",
        })
    }
}

impl std::error::Error for EditError {}

/// A buffer: text, its display model, and where it came from.
pub struct Buffer {
    name: String,
    path: Option<PathBuf>,
    text: Rope,
    /// Also holds the invalid bytes (ADR 0040).
    display: DisplayMap,
    info: FileInfo,
    /// The file on disk, as this buffer last read or wrote it, once the host has said.
    baseline: Option<Baseline>,
    /// A save found the file changed since then, and nothing has written it since.
    changed_on_disk: bool,
    /// The regular file that save found, which a save the person agrees to may replace.
    save_over: Option<FileStamp>,
    /// The file was found gone, or no longer a file, and nothing has written it since.
    gone_from_disk: bool,
    /// What was last seen of the file unlike the baseline, and what came of it (ADR 0083).
    disk_acted: Option<(DiskState, reload::Noticed)>,
    /// The file could not be read again since it changed, and a new look tries again.
    reload_failed: bool,
    /// The editor keeps this buffer for itself.
    internal: bool,
    /// An internal buffer that takes typing, as a prompt's does (ADR 0072).
    takes_typing: bool,
    /// The only parts that take typing, if only some do: a listing's names while they are
    /// edited (ADR 0134).
    fields: Option<Arc<fields::Fields>>,
    /// An internal buffer highlighted as its mode says: a side of a file a review shows
    /// (ADR 0122).
    highlights_as_mode: bool,
    /// A server's description, whose text and highlights the host draws (ADR 0138).
    described: bool,
    /// Edits keep no undo record, so that no copy of the text stays in one.
    no_history: bool,
    /// Which keys it takes.
    mode: Mode,
    /// How its lines are indented; the tab width is the display map's (ADR 0115).
    indent: Settings,
    /// Where each property of `indent` came from.
    indent_origins: Origins,
    /// What the EditorConfig files read when its file was visited give it, if any applied.
    editorconfig: Option<Box<Applied>>,
    /// Counts the times a mode was set, the same one too (ADR 0111).
    mode_revision: u64,
    /// An emergency copy of its file waits for an answer.
    copy_waits: bool,
    /// The file's own spelling, if something else may have been typed.
    own_spelling: Option<PathBuf>,
    /// The project its file is in, once the host has found it (ADR 0114).
    project: Option<crate::project::ProjectId>,
    /// The directory it stands in when no file, listing or project says one (ADR 0141): the
    /// one it was made in, or the one the host gave it, as Emacs's `default-directory`.
    directory: Option<PathBuf>,
    /// The directory a terminal's program last said it is in (OSC 7), which only a prompt for
    /// a path starts at: no buffer made from it and no process takes it (ADR 0141).
    reported_directory: Option<PathBuf>,
    /// Changes whenever the name or the path does, for what keeps them (ADR 0062, ADR 0087).
    naming: u32,
    /// A copy's text was put in, until its copy has gone.
    recovery: Option<recovery::RecoveryMark>,
    /// A save of this buffer is running.
    saving: bool,
    /// `Some` while the file loads.
    loading: Option<Progress>,
    /// Changes whenever the content does.
    revision: u64,
    /// Whether its long lines wrap in the windows that show it (ADR 0100).
    wraps: bool,
    /// The most cells a row of its wrapped lines holds: a transcript's limit (ADR 0327).
    text_width: Option<usize>,
    /// The display column `next-line` and `previous-line` go to, in cells (ADR 0190).
    goal_column: Option<usize>,
    /// Whether the text may hold secrets (ADR 0044, ADR 0051). Withheld from the moment
    /// a file is visited until the host knows better.
    verdict: Verdict,
    /// A kill that counts as secret was yanked into it (ADR 0074). Nothing that judges the
    /// text clears this: [`Buffer::verdict`] combines the two.
    yanked_secret: bool,
    /// The agent channel may not read it, though it holds no secret (ADR 0121).
    withheld_from_agents: bool,
    /// The agent channel may not change it, as it is the person's to change (ADR 0206).
    kept_from_agent_changes: bool,
    /// The agent channel opened it (ADR 0085).
    opened_by_agent: bool,
    /// Who other than the person changed the text since the host cleared it (ADR 0228).
    changed_by: Option<ChangedBy>,
    /// What an agent's open or save would have started, waiting for the person (ADR 0118).
    waits: Waits,
    /// What the modeline says of the language server that follows it (ADR 0138).
    server: Option<ServerMark>,
    /// A terminal's buffer, which holds no text of its own (ADR 0120).
    terminal: bool,
    /// A web page's buffer, whose text the host writes (ADR 0206).
    page: bool,
    /// A program runs in its terminal, as the host says.
    running: bool,
    /// A job runs in its terminal's foreground, and a hosted session's turn is under way, as
    /// the host says (ADR 0133).
    job: bool,
    turn: bool,
    /// What a restart would do to a native session's process, as the host says.
    native: terminal::Native,
    /// What the modeline says after the mode, as the host sets it: a terminal's title.
    notes: terminal::Notes,
    /// Whether the person let the agent channel read this terminal (ADR 0120, Q16).
    agent_reads: bool,
    /// What a terminal's copy marks in its text (ADR 0203).
    copy_marks: Option<Box<CopyMarks>>,
    /// A native session's transcript's grids of pictures, by their blocks' keys (ADR 0325).
    picture_grids: std::collections::HashMap<u64, PictureGrid>,
    /// Its terminal hosts an agent session, so session mode's keys apply (ADR 0132).
    session: bool,
    /// The directory that session runs in, whose project the buffer is in, once asked.
    session_directory: Option<std::path::PathBuf>,
    /// The agent channel is opening it and has not shown it yet.
    agent_pending: bool,
    /// The state of the content now.
    content: ContentId,
    /// The state the file on disk has.
    saved: ContentId,
    /// The number of the next new content id.
    next_content: u64,
    /// Undo and redo.
    history: History,
    /// Where it was edited since its file was read, read again or saved (ADR 0113).
    edited: EditedLines,
    /// What the syntax worker reported, and the edits since (ADR 0111).
    highlighting: highlighting::Highlighting,
    /// What the server that follows it last reported, mapped through the edits since (ADR 0138).
    diagnosed: Option<crate::diagnostic::Diagnostics>,
    /// The interpreter its first line named once loaded (ADR 0192): see [`Self::interpreter`].
    shebang: Option<&'static str>,
    /// The mode its file's leading bytes say, a picture's or a PDF's, read with the shebang for a
    /// file judged ordinary, which it takes where its name gives Fundamental (ADR 0231).
    leading: Option<Mode>,
    /// The picture `C-c C-c` shows as text, until a mode is set again (ADR 0231, step 4b-2).
    picture_as_text: Option<ImageFormat>,
    /// A diff that `C-x C-q` let take typing, until it is read-only again or its mode changes
    /// (ADR 0334).
    diff_takes_typing: bool,
    /// The conflicts git wrote into its text, and smerge-mode (ADR 0335).
    conflicts: conflicts::Conflicts,
    /// The dialect `sql-set-dialect` chose for it, none included (ADR 0348).
    pub(crate) chosen_dialect: Option<Option<SqlDialect>>,
}

impl Buffer {
    /// An empty buffer that visits no file, such as `*scratch*`.
    pub fn new(name: impl Into<String>) -> Self {
        Self::from_text(name, "")
    }

    /// A buffer holding `text`.
    pub fn from_text(name: impl Into<String>, text: &str) -> Self {
        let text = Rope::from(text);
        Self {
            name: name.into(),
            path: None,
            display: DisplayMap::new(&text, TabWidth::default()),
            text,
            info: FileInfo::default(),
            baseline: None,
            changed_on_disk: false,
            save_over: None,
            gone_from_disk: false,
            disk_acted: None,
            reload_failed: false,
            internal: false,
            takes_typing: false,
            fields: None,
            highlights_as_mode: false,
            described: false,
            no_history: false,
            mode: Mode::Fundamental,
            indent: Settings::default(),
            indent_origins: Origins::default(),
            editorconfig: None,
            mode_revision: 0,
            copy_waits: false,
            own_spelling: None,
            project: None,
            directory: None,
            reported_directory: None,
            naming: 0,
            recovery: None,
            saving: false,
            loading: None,
            revision: 0,
            wraps: false,
            text_width: None,
            goal_column: None,
            verdict: Verdict::Ordinary,
            yanked_secret: false,
            withheld_from_agents: false,
            kept_from_agent_changes: false,
            opened_by_agent: false,
            changed_by: None,
            waits: Waits::default(),
            server: None,
            terminal: false,
            page: false,
            running: false,
            job: false,
            turn: false,
            native: terminal::Native::default(),
            notes: terminal::Notes::default(),
            agent_reads: false,
            copy_marks: None,
            picture_grids: std::collections::HashMap::new(),
            session: false,
            session_directory: None,
            agent_pending: false,
            content: ContentId(0),
            saved: ContentId(0),
            next_content: 1,
            history: History::default(),
            edited: EditedLines::default(),
            highlighting: highlighting::Highlighting::default(),
            diagnosed: None,
            shebang: None,
            leading: None,
            picture_as_text: None,
            diff_takes_typing: false,
            conflicts: conflicts::Conflicts::default(),
            chosen_dialect: None,
        }
    }

    /// A buffer holding a file's `bytes`, decoded at once. For small
    /// content; files load in the background instead.
    pub fn from_bytes(name: impl Into<String>, bytes: &[u8]) -> Self {
        let mut buffer = Self::new(name);
        buffer.apply_load(load::decode_all(bytes, TabWidth::default()));
        buffer
    }

    /// An empty, read-only buffer for `path`, which a loading thread is about to fill.
    ///
    /// It is named after the file. Telling apart buffers of files with the same name (Emacs's
    /// uniquify) is left to the editor, which knows the other buffers. Its mode comes from the
    /// file's name (ADR 0111), and a shebang may give one once loaded (ADR 0192).
    pub fn visiting(path: PathBuf) -> Self {
        let name = path.file_name().map_or_else(
            || path.to_string_lossy().into_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        Self {
            mode: Mode::for_path(&path),
            path: Some(path),
            loading: Some(Progress::default()),
            verdict: Verdict::Unjudged,
            ..Self::new(name)
        }
    }

    /// Replaces the content with what has loaded so far. O(1).
    pub fn apply_load(&mut self, snapshot: LoadSnapshot) {
        if snapshot.done {
            self.loaded_conflicts(snapshot.conflicts);
        }
        self.text = snapshot.text;
        self.display = snapshot.display;
        self.info = snapshot.info;
        self.loading = (!snapshot.done).then_some(snapshot.progress);
        self.revision += 1;
        // A report or a job from before a load is dropped, not mapped (ADR 0111, ADR 0138).
        self.highlighting.forget();
        self.diagnosed = None;
        self.content = self.new_content();
        self.saved = self.content;
        self.clear_edited();
        self.history.clear();
        self.read_shebang();
    }

    /// Ends loading with no content, for a file that does not exist yet.
    pub fn finish_empty(&mut self) {
        self.loading = None;
    }

    /// Decides whether the file may hold secrets, from where its path really
    /// leads: each link's target on the way and the canonical path, or `None`
    /// if the path could not be resolved, which dev tooling counts as secret. The
    /// host resolves the path off the UI thread, before any content arrives.
    pub fn judge_secret(&mut self, resolved: Option<&[PathBuf]>) {
        self.verdict = secret::judge(self.path.as_deref(), resolved);
        self.recheck_highlighting();
    }

    /// Decides whether the file may hold secrets when its path could not be resolved.
    /// `seen` holds what the walk passed before it failed, whose names count too.
    pub fn judge_unresolved(&mut self, seen: &[PathBuf]) {
        self.verdict = secret::judge_unresolved(self.path.as_deref(), seen);
        self.recheck_highlighting();
    }

    /// Counts the text as secret from now on, as a kill that counts as secret was yanked
    /// into it, for dev tooling and the emergency save alike. Whatever judges the text later
    /// keeps it so, and a passphrase stays a passphrase. Returns whether a buffer that was
    /// not withheld now is.
    pub(crate) fn treat_as_secret(&mut self) -> bool {
        let was_withheld = self.verdict().is_withheld();
        self.yanked_secret = true;
        self.recheck_highlighting();
        !was_withheld
    }

    /// Whether the text may hold secrets, and why.
    pub fn verdict(&self) -> Verdict {
        match self.verdict {
            // These say more than a yank does, and a passphrase's rules are its own.
            Verdict::SecretName | Verdict::Passphrase | Verdict::EchoOff => self.verdict,
            _ if self.yanked_secret => Verdict::Yanked,
            verdict => verdict,
        }
    }

    /// Whether the file may hold secrets (ADR 0028, ADR 0044). A file's text
    /// must not leave the editor through dev tooling while this is true. An
    /// emergency save asks [`Verdict::may_be_copied`] instead (ADR 0051). What
    /// tells why it refuses asks [`Self::why_withheld`].
    pub fn is_secret(&self) -> bool {
        self.verdict().is_withheld()
    }

    /// A number that changes whenever the content does, so that caches of
    /// it (shaped rows) know when to check it again.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The state of the content now. A safe save reads this with the text it
    /// writes, and gives it to [`Buffer::mark_saved`] when the write is done.
    pub fn content_id(&self) -> ContentId {
        self.content
    }

    /// Records that the file on disk now holds the state `id`. Edits made
    /// since that state leave the buffer modified.
    pub fn mark_saved(&mut self, id: ContentId) {
        self.saved = id;
    }

    /// The file on disk, as this buffer last read or wrote it, once the host has said.
    pub fn baseline(&self) -> Option<&Baseline> {
        self.baseline.as_ref()
    }

    /// Records where the file is and what was there, when it is opened to load. What a
    /// save found changed was measured against the old one, so nothing is saved over now.
    pub fn set_baseline(&mut self, baseline: Baseline) {
        self.baseline = Some(baseline);
        self.save_over = None;
    }

    /// Records the file a save has just put in place.
    pub(crate) fn set_written(&mut self, stamp: FileStamp) {
        if let Some(baseline) = &mut self.baseline {
            baseline.file = Some(stamp);
        }
        self.note_written(stamp);
    }

    /// Whether a save of this buffer is running. Until it ends, the disk may hold
    /// either the old state or the one being written.
    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub(crate) fn set_saving(&mut self, saving: bool) {
        self.saving = saving;
    }

    /// Whether the content differs from the state last saved. Undoing back to
    /// that state makes the buffer unmodified again. If the history no longer
    /// reaches it, the buffer stays modified until it is saved.
    pub fn is_modified(&self) -> bool {
        self.content != self.saved
    }

    /// The buffer's name, such as `main.rs` or `*scratch*`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The file the buffer visits, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The text.
    pub fn text(&self) -> &Rope {
        &self.text
    }

    /// A snapshot of the display model at the buffer's revision, with no hints (ADR 0369). O(1).
    pub fn display(&self) -> DisplaySnapshot {
        self.display.snapshot().at_revision(self.revision)
    }

    /// Whether the text holds bidirectional controls, for the modeline's warning. O(1).
    pub(crate) fn has_bidi_controls(&self) -> bool {
        self.display.snapshot().has_bidi_controls()
    }

    /// The invalid bytes of the file, each shown as `\xNN`.
    pub fn invalid_bytes(&self) -> &InvalidBytes {
        self.display.invalid_bytes()
    }

    /// How many cells apart the tab stops are.
    pub fn tab_width(&self) -> TabWidth {
        self.display.tab_width()
    }

    /// How its lines are indented, with the tab width it is shown with, which is the one
    /// tab width a buffer has (ADR 0115).
    pub fn indent_settings(&self) -> Settings {
        let (size, style) = (self.indent.indent_size(), self.indent.style());
        let width = self.tab_width().get();
        u32::try_from(size)
            .ok()
            .and_then(|size| Settings::new(size, style, width))
            .unwrap_or(self.indent)
    }

    /// Sets how deep a level of its indentation is and what it is made of. Its tab width
    /// stays the one it was loaded with, which the loader builds the display map with, so
    /// that no window's layout goes stale. The editor gives a buffer its setting with where
    /// each property came from (`Editor::set_mode_indents`); this leaves the origins as they
    /// were, for a test or a benchmark.
    pub fn set_indent_settings(&mut self, settings: Settings) {
        self.indent = settings;
    }

    /// Where each property of its indentation setting came from (ADR 0115).
    pub fn indent_origins(&self) -> Origins {
        self.indent_origins
    }

    pub(crate) fn set_indent_origins(&mut self, origins: Origins) {
        self.indent_origins = origins;
    }

    /// What the EditorConfig files read for its file give it, if any applied (ADR 0115).
    pub fn editorconfig(&self) -> Option<&Applied> {
        self.editorconfig.as_deref()
    }

    pub(crate) fn set_editorconfig(&mut self, applied: Option<Applied>) {
        self.editorconfig = applied.map(Box::new);
    }

    /// The BOM and line ending of the file, and whether it is binary.
    pub fn file_info(&self) -> FileInfo {
        self.info
    }

    /// How far the file has loaded, while it loads.
    pub fn loading(&self) -> Option<Progress> {
        self.loading
    }
}

#[cfg(test)]
mod tests {
    use super::splice::{SpliceText, apply};
    use super::*;
    use crate::decode::LineEnding;
    use crate::load::Builder;
    use crate::undo::{Batch, Direction, Opening, Splice};

    #[test]
    fn ids_and_reasons_read_the_same_outside_the_editor() {
        assert_eq!(BufferId(7).get(), 7);
        assert_eq!(ReadOnly::Loading.as_str(), "loading");
        assert_eq!(ReadOnly::InvalidUtf8.as_str(), "invalid-utf8");
        assert_eq!(ReadOnly::Binary.as_str(), "binary");
        assert_eq!(ReadOnly::Internal.as_str(), "internal");
        assert_eq!(ReadOnly::Terminal.as_str(), "terminal");
    }

    #[test]
    fn every_load_changes_the_revision_and_the_file_info() {
        let mut buffer = Buffer::visiting(PathBuf::from("/tmp/a.txt"));
        let start = buffer.revision();
        let mut builder = Builder::new(None, TabWidth::default());
        builder.push(b"a\r\n");
        buffer.apply_load(builder.snapshot());
        let first = buffer.revision();
        assert_ne!(first, start);
        buffer.apply_load(builder.snapshot());
        assert_ne!(buffer.revision(), first);
        assert_eq!(buffer.file_info().line_ending, LineEnding::Crlf);
    }

    #[test]
    fn a_loading_buffer_is_read_only_until_done() {
        let mut buffer = Buffer::visiting(PathBuf::from("/tmp/a.txt"));
        assert_eq!(buffer.read_only(), Some(ReadOnly::Loading));
        assert_eq!(buffer.name(), "a.txt");
        let mut builder = Builder::new(Some(6), TabWidth::default());
        builder.push(b"abc");
        buffer.apply_load(builder.snapshot());
        assert_eq!(buffer.text().to_string(), "abc");
        assert_eq!(
            buffer.loading(),
            Some(Progress {
                read: 3,
                total: Some(6)
            })
        );
        builder.push(b"def");
        builder.finish();
        buffer.apply_load(builder.snapshot());
        assert_eq!(buffer.read_only(), None);
        assert_eq!(buffer.loading(), None);
        assert_eq!(buffer.display().row_cells(0), 6);
    }

    #[test]
    fn invalid_and_binary_files_stay_read_only() {
        let buffer = Buffer::from_bytes("bad", b"a\xff");
        assert_eq!(buffer.read_only(), Some(ReadOnly::InvalidUtf8));
        assert_eq!(buffer.invalid_bytes().len(), 1);
        let binary = Buffer::from_bytes("bin", b"a\0\xff");
        assert_eq!(binary.read_only(), Some(ReadOnly::Binary));
        assert_eq!(Buffer::from_bytes("ok", b"ok").read_only(), None);
    }

    #[test]
    fn a_missing_file_ends_as_an_empty_editable_buffer() {
        let mut buffer = Buffer::visiting(PathBuf::from("/tmp/new.txt"));
        buffer.finish_empty();
        assert_eq!(buffer.read_only(), None);
        assert!(buffer.text().is_empty());
        assert_eq!(buffer.path(), Some(Path::new("/tmp/new.txt")));
    }

    #[test]
    fn a_visited_file_is_secret_until_its_path_is_resolved() {
        let plain = PathBuf::from("/tmp/notes.txt");
        let key = PathBuf::from("/home/me/.ssh/id_rsa");
        let mut buffer = Buffer::visiting(plain.clone());
        assert!(buffer.is_secret(), "fails closed while unknown");
        buffer.judge_secret(Some(std::slice::from_ref(&plain)));
        assert!(!buffer.is_secret());
        buffer.judge_secret(Some(&[key.clone(), plain.clone()]));
        assert!(buffer.is_secret(), "a link through a secret");
        buffer.judge_secret(None);
        assert!(buffer.is_secret(), "a path that cannot be resolved");

        let mut named = Buffer::visiting(PathBuf::from("/tmp/.env"));
        named.judge_secret(Some(&[plain]));
        assert!(named.is_secret(), "named like a secret, whatever it is");
    }

    fn edit(range: Range<usize>, text: &str) -> Replacement<'_> {
        Replacement { range, text }
    }

    /// `edits` normalized against `text`, as `(start, len, text)`.
    fn batch(text: &str, edits: &[Replacement<'_>]) -> Vec<(usize, usize, String)> {
        normalized(&Rope::from(text), edits)
            .into_iter()
            .map(|splice| (splice.start, splice.len, splice.text.into_owned()))
            .collect()
    }

    fn one(start: usize, len: usize, text: &str) -> (usize, usize, String) {
        (start, len, text.to_owned())
    }

    #[test]
    fn edits_are_sorted_and_clamped() {
        assert_eq!(
            batch("abcdef", &[edit(4..5, "x"), edit(1..2, "y")]),
            [one(1, 1, "y"), one(4, 1, "x")]
        );
        assert_eq!(batch("abc", &[edit(2..99, "x")]), [one(2, 1, "x")], "past");
        assert_eq!(batch("abc", &[edit(99..99, "x")]), [one(3, 0, "x")]);
        assert_eq!(
            batch("abc", &[edit(usize::MAX..usize::MAX, "x")]),
            [one(3, 0, "x")]
        );
        assert_eq!(batch("abc", &[edit(0..usize::MAX, "x")]), [one(0, 3, "x")]);
        #[expect(clippy::reversed_empty_ranges, reason = "what the test is about")]
        let reversed = edit(2..1, "x");
        assert_eq!(batch("abc", &[reversed]), [one(2, 0, "x")], "reversed");
        #[expect(clippy::reversed_empty_ranges, reason = "what the test is about")]
        let reversed = edit(usize::MAX..0, "x");
        assert_eq!(batch("abc", &[reversed]), [one(3, 0, "x")], "reversed");
        // Inside 日, which takes bytes 1..4.
        assert_eq!(batch("a日b", &[edit(2..3, "x")]), [one(1, 0, "x")]);
        assert_eq!(batch("a日b", &[edit(2..4, "x")]), [one(1, 3, "x")]);
    }

    #[test]
    fn empty_edits_are_dropped() {
        assert_eq!(batch("abc", &[edit(1..1, "")]), []);
        assert_eq!(batch("abc", &[edit(2..2, ""), edit(9..9, "")]), []);
        assert_eq!(batch("abc", &[]), []);
        // Empty once clamped: `2..3` inside 日.
        assert_eq!(batch("a日b", &[edit(2..3, "")]), []);
    }

    #[test]
    fn overlapping_edits_become_their_union_with_their_texts_in_order() {
        assert_eq!(
            batch("abcdefgh", &[edit(4..7, "2"), edit(1..5, "1")]),
            [one(1, 6, "12")],
            "partly"
        );
        assert_eq!(
            batch("abcdefgh", &[edit(1..7, "1"), edit(3..4, "2")]),
            [one(1, 6, "12")],
            "one inside the other"
        );
        assert_eq!(
            batch("abcdefgh", &[edit(1..7, "1"), edit(3..3, "2")]),
            [one(1, 6, "12")],
            "an insertion inside"
        );
        assert_eq!(
            batch(
                "abcdefgh",
                &[edit(1..3, "a"), edit(2..5, "b"), edit(4..6, "c")]
            ),
            [one(1, 5, "abc")],
            "a chain"
        );
        assert_eq!(
            batch("abcdefgh", &[edit(2..2, "x"), edit(2..2, "y")]),
            [one(2, 0, "xy")],
            "insertions at one offset, in the order given"
        );
    }

    #[test]
    fn edits_that_only_touch_stay_apart() {
        assert_eq!(
            batch("abcdefgh", &[edit(3..5, "2"), edit(1..3, "1")]),
            [one(1, 2, "1"), one(3, 2, "2")],
            "end to start"
        );
        assert_eq!(
            batch("abcdefgh", &[edit(1..3, "1"), edit(3..3, "2")]),
            [one(1, 2, "1"), one(3, 0, "2")],
            "an insertion where a range ends"
        );
        assert_eq!(
            batch("abcdefgh", &[edit(3..5, "2"), edit(3..3, "1")]),
            [one(3, 0, "1"), one(3, 2, "2")],
            "an insertion where a range starts goes first"
        );
    }

    /// Applies `edits` to a rope, checks the display map, and returns the
    /// text and the batch that undoes them.
    fn applied(text: &str, edits: &[Replacement<'_>]) -> (String, Batch) {
        let mut rope = Rope::from(text);
        let mut display = DisplayMap::new(&rope, TabWidth::default());
        let undo = apply(&normalized(&rope, edits), &mut rope, &mut display);
        let fresh = DisplayMap::new(&rope, TabWidth::default()).snapshot();
        assert_eq!(display.snapshot().max_point(), fresh.max_point());
        rope.check_invariants();
        (rope.to_string(), undo)
    }

    #[test]
    fn a_batch_reports_what_undoes_it_in_the_offsets_after_it() {
        let (text, undo) = applied("abcdefgh", &[edit(5..7, "XXX"), edit(1..3, "")]);
        assert_eq!(text, "adeXXXh");
        let undo: Vec<_> = undo
            .iter()
            .map(|s| (s.start, s.len, s.text.as_ref().unwrap().to_string()))
            .collect();
        assert_eq!(undo, [one(1, 0, "bc"), one(3, 3, "fg")]);
    }

    #[test]
    fn undoing_a_batch_gives_back_the_text_and_the_batch() {
        let start = "日本語\r\ne\u{301}\tz";
        let forward = [edit(0..3, "x"), edit(9..11, "👍"), edit(14..14, "\u{301}")];
        let (after, undo) = applied(start, &forward);
        let mut rope = Rope::from(after.as_str());
        let mut display = DisplayMap::new(&rope, TabWidth::default());
        let redo = apply(&undo, &mut rope, &mut display);
        assert_eq!(rope.to_string(), start);
        let again = apply(&redo, &mut rope, &mut display);
        assert_eq!(rope.to_string(), after);
        assert_eq!(again.len(), undo.len());
    }

    #[test]
    fn staging_leaves_the_buffer_as_it_was_until_the_commit() {
        let mut buffer = Buffer::from_text("t", "abc");
        let (revision, content) = (buffer.revision(), buffer.content_id());
        let staged = buffer.stage_edits(&[edit(1..1, "x")]).unwrap().unwrap();
        assert_eq!(buffer.text().to_string(), "abc");
        assert_eq!(buffer.revision(), revision);
        assert_eq!(buffer.content_id(), content);
        assert_eq!(buffer.undo_lens(), (0, 0));
        assert_eq!(staged.display().max_point().column, 4);
        assert_eq!(staged.steps().len(), 1);
        drop(staged);
        assert_eq!(buffer.display().max_point().column, 3);

        let staged = buffer.stage_edits(&[edit(1..1, "x")]).unwrap().unwrap();
        buffer.commit_edit(staged, Opening::New(None), None);
        assert_eq!(buffer.text().to_string(), "axbc");
        assert_eq!(buffer.display().max_point().column, 4);
        assert_eq!(buffer.revision(), revision + 1);
        assert_ne!(buffer.content_id(), content);
        assert!(buffer.is_modified());
        assert_eq!(buffer.undo_lens(), (1, 0));
    }

    /// Text that panics when it is put in a rope, after `good` replacements.
    struct PanicsAfter<'a> {
        good: &'a std::cell::Cell<usize>,
    }

    impl SpliceText for PanicsAfter<'_> {
        fn byte_len(&self) -> usize {
            1
        }

        fn replace_in(&self, rope: &mut Rope, range: Range<usize>) -> crate::rope::RopeEdit {
            let good = self.good.get();
            assert!(good > 0, "a bug part way through a batch");
            self.good.set(good - 1);
            rope.replace(range, "x")
        }
    }

    #[test]
    fn a_panic_part_way_through_a_batch_changes_nothing() {
        let buffer = Buffer::from_text("t", "abcdef");
        let good = std::cell::Cell::new(1);
        let splices: Vec<_> = [1, 3, 5]
            .map(|start| Splice {
                start,
                len: 1,
                text: PanicsAfter { good: &good },
            })
            .into_iter()
            .collect();
        let staged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            buffer.stage_splices(&splices)
        }));
        assert!(staged.is_err());
        assert_eq!(good.get(), 0, "the panic came after one replacement");
        assert_eq!(buffer.text().to_string(), "abcdef");
        assert_eq!(buffer.display().max_point().column, 6);
        assert_eq!(buffer.revision(), 0);
        assert!(!buffer.is_modified());
        assert_eq!(buffer.undo_lens(), (0, 0));
    }

    #[test]
    fn empty_edits_stage_nothing() {
        let buffer = Buffer::from_text("t", "abc");
        assert!(buffer.stage_edits(&[edit(1..1, "")]).unwrap().is_none());
        assert!(buffer.stage_edits(&[]).unwrap().is_none());
    }

    #[test]
    fn read_only_buffers_refuse_edits_for_their_reason() {
        let bad = Buffer::from_bytes("bad", b"a\xff");
        let refused = |buffer: &Buffer| buffer.stage_edits(&[edit(0..0, "x")]).err();
        assert_eq!(
            refused(&bad),
            Some(EditError::ReadOnly(ReadOnly::InvalidUtf8))
        );
        assert_eq!(
            refused(&Buffer::from_bytes("bin", b"a\0")),
            Some(EditError::ReadOnly(ReadOnly::Binary))
        );
        assert_eq!(
            refused(&Buffer::visiting(PathBuf::from("/tmp/a"))),
            Some(EditError::ReadOnly(ReadOnly::Loading))
        );
        assert_eq!(
            bad.stage_crossing(Direction::Undo).err(),
            Some(EditError::ReadOnly(ReadOnly::InvalidUtf8))
        );
    }

    #[test]
    fn a_load_is_a_new_saved_state_with_no_history() {
        let mut buffer = Buffer::from_text("t", "abc");
        let staged = buffer.stage_edits(&[edit(0..0, "x")]).unwrap().unwrap();
        buffer.commit_edit(staged, Opening::New(None), None);
        assert!(buffer.is_modified());
        let before = buffer.content_id();
        let mut builder = Builder::new(None, TabWidth::default());
        builder.push(b"new");
        builder.finish();
        buffer.apply_load(builder.snapshot());
        assert!(!buffer.is_modified());
        assert_ne!(buffer.content_id(), before);
        assert_eq!(buffer.undo_lens(), (0, 0));
    }

    #[test]
    fn saving_marks_the_state_that_was_written() {
        let mut buffer = Buffer::from_text("t", "abc");
        assert!(!buffer.is_modified());
        let staged = buffer.stage_edits(&[edit(0..0, "x")]).unwrap().unwrap();
        buffer.commit_edit(staged, Opening::New(None), None);
        let written = buffer.content_id();
        // An edit while the save runs.
        let staged = buffer.stage_edits(&[edit(0..0, "y")]).unwrap().unwrap();
        buffer.commit_edit(staged, Opening::New(None), None);
        buffer.mark_saved(written);
        assert!(buffer.is_modified(), "the edit since is not on disk");
        buffer.mark_saved(buffer.content_id());
        assert!(!buffer.is_modified());
    }

    #[test]
    fn errors_read_as_emacs_says_them() {
        let read_only = EditError::ReadOnly(ReadOnly::Loading);
        assert_eq!(read_only.to_string(), "Buffer is read-only");
        assert_eq!(EditError::NoSuchBuffer.to_string(), "No such buffer");
        assert_eq!(EditError::NoUndo.to_string(), "No further undo information");
        assert_eq!(EditError::NoRedo.to_string(), "No further redo information");
    }

    #[test]
    fn a_verdict_tells_an_unresolved_path_from_a_secret_name() {
        let mut plain = Buffer::visiting(PathBuf::from("/tmp/notes.txt"));
        assert_eq!(plain.verdict(), Verdict::Unjudged);
        plain.judge_secret(None);
        assert_eq!(plain.verdict(), Verdict::Unresolved);
        assert!(plain.is_secret(), "dev tooling still withholds it");
        assert!(plain.verdict().may_be_copied());
        plain.judge_unresolved(&[PathBuf::from("/h/.aws/config")]);
        assert_eq!(plain.verdict(), Verdict::SecretName, "seen on the way");

        let mut named = Buffer::visiting(PathBuf::from("/tmp/.env"));
        named.judge_secret(None);
        assert_eq!(named.verdict(), Verdict::SecretName);
        assert!(!named.verdict().may_be_copied());

        let mut scratch = Buffer::new("*scratch*");
        scratch.judge_unresolved(&[]);
        assert_eq!(scratch.verdict(), Verdict::Ordinary);
    }

    #[test]
    fn a_buffer_without_a_file_is_not_secret() {
        let mut buffer = Buffer::new("*scratch*");
        assert!(!buffer.is_secret());
        buffer.judge_secret(None);
        assert!(!buffer.is_secret());
    }
}
