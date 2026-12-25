//! What a command reads before it runs: its argument spec, which documents it and tells the
//! dispatcher and `run-command` what to read or accept (ADR 0034, ADR 0072, ADR 0076, ADR 0088).
//!
//! Must not depend on: `keymap`.

use super::Prefix;

/// One of the candidates the host keeps in `list`, in the host's order, read in a prompt that says
/// `prompt` and kept in the history `history`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub list: &'static str,
    pub prompt: &'static str,
    pub history: &'static str,
}

/// Which arguments a command takes. It documents the command
/// (`describe-function`) and tells `run-command` what to accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgSpec {
    /// No arguments. A prefix argument, if given, is ignored, as in Emacs.
    None,
    /// A numeric prefix argument, read with [`Args::count`](super::Args::count): a repeat count
    /// that defaults to 1 and may be negative to reverse the direction.
    Count,
    /// A whole number, read in a prompt that says `prompt` before the command runs, and
    /// kept in the history named `history` (ADR 0072). A numeric prefix argument stands
    /// for it, with no prompt. The command reads it with [`Ctx::answer`](super::Ctx::answer).
    Number {
        prompt: &'static str,
        history: &'static str,
    },
    /// A line, and a column after `:`, as `consult-goto-line` reads them (`12`, `12:3`), read
    /// in a prompt that says `prompt` and kept in the history named `history`, while the window
    /// behind it shows the place typed (ADR 0233). A numeric prefix argument stands for the
    /// line, with no prompt. The command reads it with [`Ctx::answer`](super::Ctx::answer).
    Line {
        prompt: &'static str,
        history: &'static str,
    },
    /// Text, read in a prompt that says `prompt` and kept in the history named `history`
    /// (ADR 0085). The agent channel gives it with the command, with no prompt. The command
    /// reads it with [`Ctx::answer`](super::Ctx::answer).
    Text {
        prompt: &'static str,
        history: &'static str,
    },
    /// Nothing with no prefix argument: the command runs at once with no answer. With one,
    /// such as `C-u`, a directory is read first, as [`ArgSpec::File`] reads a path, in a prompt
    /// that says `directory` and kept in the history `directory_history`, then text as
    /// [`ArgSpec::Text`] reads it, in a prompt that says `prompt` and kept in the history
    /// `history` (ADR 0121). An empty answer to either stands for the command's own default.
    /// Only keys give them: the agent channel runs such a command with neither. The command
    /// reads both with [`Ctx::directory_and_text`](super::Ctx::directory_and_text).
    ///
    /// While the host keeps candidates in the list `choice` names, one of them is read before the
    /// directory (ADR 0341), which the command reads with [`Ctx::choice`](super::Ctx::choice).
    DirectoryAndTextOnPrefix {
        choice: Option<Choice>,
        directory: &'static str,
        directory_history: &'static str,
        prompt: &'static str,
        history: &'static str,
    },
    /// A branch of the current project, read in a prompt that says `prompt` and completes over
    /// the project's local branches, which the host lists off the UI thread before the prompt
    /// opens; a name that is none of them is taken as typed, a new branch. With a prefix
    /// argument, a base is read after it, in a prompt that says `base_prompt`, completing over
    /// the same branches and taking any revision. Both are kept in the history `history`. Only
    /// keys give them: the agent channel runs such a command with neither. The command reads
    /// them with [`Ctx::branch_and_base`](super::Ctx::branch_and_base).
    BranchAndBaseOnPrefix {
        prompt: &'static str,
        base_prompt: &'static str,
        history: &'static str,
    },
    /// Text as [`ArgSpec::Text`] reads it, but only with a prefix argument, such as `C-u`; with
    /// none, the command runs at once with no answer. The agent channel gives the text with the
    /// command, or nothing. The command reads it with [`Ctx::answer`](super::Ctx::answer), and
    /// the prefix with its arguments.
    TextOnPrefix {
        prompt: &'static str,
        history: &'static str,
    },
    /// A passphrase, read in a prompt that says `prompt` and shows one `*` per character.
    /// It enters no history, and its buffer may hold secrets. The command reads it with
    /// [`Ctx::answer`](super::Ctx::answer), and must not keep it.
    Passphrase { prompt: &'static str },
    /// A date, read in a prompt that says `prompt`, with a month's calendar under its answer,
    /// that gives `YYYY-MM-DD` and enters no history (ADR 0193). Nothing typed gives today,
    /// the host's local day as the prompt opens. Only keys give it: the agent channel never
    /// runs such a command. The command reads the date with [`Ctx::answer`](super::Ctx::answer).
    Date { prompt: &'static str },
    /// A command's name, read in a prompt that says `prompt` and completes over the
    /// registry, kept in the history named `history` (ADR 0076). The dispatcher runs that
    /// command in its place, with its prefix argument, as `M-x` does.
    Command {
        prompt: &'static str,
        history: &'static str,
    },
    /// A command's name, read as [`ArgSpec::Command`] reads one but not run: the prompt says
    /// `prompt`, completes over every command the host does not hide and takes only one of
    /// them, kept in the history named `history`, as `describe-function` reads it (ADR 0290).
    /// The agent channel gives the name as text. The command reads it with
    /// [`Ctx::answer`](super::Ctx::answer).
    CommandName {
        prompt: &'static str,
        history: &'static str,
    },
    /// A theme's name, read in a prompt that says `prompt` and completes over the themes the
    /// host draws with, kept in the history named `history` (ADR 0089). The command reads it
    /// with [`Ctx::answer`](super::Ctx::answer).
    Theme {
        prompt: &'static str,
        history: &'static str,
    },
    /// One of a list the host keeps, read in a prompt that says `prompt` and completes over
    /// the candidates the host last gave for `list` with
    /// [`Editor::set_listed`](crate::editor::Editor::set_listed), kept in the history named
    /// `history` (ADR 0121): agent sessions, and their spaces. Their annotations are searched
    /// as completion searches any, so a word of one filters by it. The command reads the
    /// candidate's text with [`Ctx::answer`](super::Ctx::answer).
    Listed {
        list: &'static str,
        prompt: &'static str,
        history: &'static str,
    },
    /// A project, read in a prompt that says `Switch to project:` and lists the rows the host
    /// keeps for `list`, the current buffer's project last, and those a scan finds as they come
    /// (ADR 0197), kept in the history named `history`. Only a listed row is taken. The command
    /// reads the row's text, the root from the home directory as `~/`, with
    /// [`Ctx::answer`](super::Ctx::answer).
    Project {
        list: &'static str,
        history: &'static str,
    },
    /// One of a list the host keeps, read as [`ArgSpec::Listed`] reads it, but only with a
    /// prefix argument, such as `C-u`; with none, the command runs at once with no answer
    /// (ADR 0122, step 12): `C-u C-c C-c` in a review's message picks its session. Only keys
    /// give it: the agent channel runs such a command with none. The command reads the
    /// candidate's text with [`Ctx::answer`](super::Ctx::answer).
    ListedOnPrefix {
        list: &'static str,
        prompt: &'static str,
        history: &'static str,
    },
    /// One of a list the host keeps, read as [`ArgSpec::Listed`] reads it; then, unless the
    /// selected window shows a region, a line of text in a prompt that says `note_prompt`, kept
    /// in the history named `note_history` (ADR 0121): a session to send to, and a note when
    /// there is no region to send. Only keys give them: the agent channel never runs such a
    /// command. The command reads both with
    /// [`Ctx::listed_and_note`](super::Ctx::listed_and_note).
    ListedAndNoteUnlessRegion {
        list: &'static str,
        prompt: &'static str,
        history: &'static str,
        note_prompt: &'static str,
        note_history: &'static str,
    },
    /// A buffer's name, read in a prompt that says `prompt` and completes over the buffers,
    /// most recent first, kept in the history named `history` (ADR 0088). The command reads
    /// the name with [`Ctx::answer`](super::Ctx::answer).
    Buffer {
        prompt: &'static str,
        history: &'static str,
        purpose: BufferPurpose,
    },
    /// A recent file, read in a prompt that says `prompt` and completes over the recent files,
    /// the most recent first and the current buffer's last, kept in the history named
    /// `history` (ADR 0148). Only a listed file is taken. The command reads the row with
    /// [`Ctx::answer`](super::Ctx::answer), which
    /// [`Editor::recent_file_named`](crate::editor::Editor::recent_file_named) names the file of.
    RecentFile {
        prompt: &'static str,
        history: &'static str,
    },
    /// A path, read in a prompt that says `prompt` and completes by segments over listed
    /// directories, starting at the buffer's directory, kept in the history named `history`
    /// (ADR 0087). The command reads the whole path with [`Ctx::answer`](super::Ctx::answer).
    File {
        prompt: &'static str,
        history: &'static str,
    },
    /// A directory's path, read as [`ArgSpec::File`] reads a path, in a prompt that lists only
    /// directories and links and gives a directory on `RET`, as `C-u` reads a project's
    /// (ADR 0114, ADR 0134). The command reads the path with [`Ctx::answer`](super::Ctx::answer).
    Directory {
        prompt: &'static str,
        history: &'static str,
    },
    /// A path to copy or move a directory listing's rows to, read as [`ArgSpec::File`] reads a
    /// path, starting at the directory of the next window's listing, or with `C-u` this one's
    /// (`Editor::listing_target`, ADR 0134). The command reads the path with
    /// [`Ctx::answer`](super::Ctx::answer).
    Target {
        prompt: &'static str,
        history: &'static str,
    },
    /// A file of the current buffer's project, read in a prompt that completes over the
    /// project's files as paths from its root, listed as they are walked, and kept in the
    /// history named `history`, one for each project (ADR 0114). Its label names the project,
    /// so it has no prompt of its own. With `C-u`, a directory is read first, as for `File`, and
    /// stands for the project. The command reads the whole path with
    /// [`Ctx::answer`](super::Ctx::answer).
    ProjectFile { history: &'static str },
    /// A line of a file of the current buffer's project, read in a prompt whose input is
    /// searched for in the project's files, line by line, the rows coming as they are found,
    /// and kept in the history named `history` (ADR 0114). Its label names the project. With
    /// `C-u`, a directory is read first, as for `ProjectFile`. The command reads the file's
    /// whole path with [`Ctx::answer`](super::Ctx::answer) and the line with
    /// [`Editor::take_search_hit`](crate::editor::Editor::take_search_hit).
    ProjectSearch { history: &'static str },
    /// A line of the buffer the selected window shows, read in a prompt whose input is searched
    /// for in its lines, as `ProjectSearch` searches a project's, the rows coming as they are
    /// found from the cursor's line on, and kept in the history named `history` (ADR 0154).
    /// Only keys give it: the agent channel never runs such a command. The command goes to the
    /// line with [`Editor::go_to_line_hit`](crate::editor::Editor::go_to_line_hit).
    BufferLines { history: &'static str },
    /// A message of Claude Code's past conversations, read in a prompt whose input is searched
    /// for in them, the rows coming as they are found, and kept in the history named `history`
    /// (ADR 0145). It searches every conversation; with `C-u`, it starts in the space in
    /// front's, else the project's. The command reads the conversation with
    /// [`Editor::take_conversation_hit`](crate::editor::Editor::take_conversation_hit).
    ConversationSearch { history: &'static str },
    /// A menu's name, read in a prompt that says `prompt` and completes over every menu, kept in
    /// the history named `history` (ADR 0117). The dispatcher opens the menu named in place of
    /// running the command, as it runs the command `Command` names, since the open menus are
    /// its own.
    Menu {
        prompt: &'static str,
        history: &'static str,
    },
    /// A mark of the selected window's, read in a prompt that says `prompt` and completes over
    /// the primary cursor's mark and its ring, with the buffer around the selected one beside
    /// it, and no history (ADR 0088). The command reads the row with
    /// [`Ctx::answer`](super::Ctx::answer).
    Mark { prompt: &'static str },
    /// A defun of the current buffer, read in a prompt that says `prompt` and completes over
    /// its defuns as the worker found them, or as their lines tell where it found none, with
    /// the buffer around the selected one beside it, and no history (ADR 0190, step 7). The
    /// command reads the row with [`Ctx::answer`](super::Ctx::answer).
    Definitions { prompt: &'static str },
    /// A diagnostic of the current buffer's project, read in a prompt that says `prompt` and
    /// the project's name, over the rows the host builds from what its servers reported, with
    /// the preview of each row's place, and no history (ADR 0138). The command takes the row
    /// with [`Editor::take_diagnostic_hit`](crate::editor::Editor::take_diagnostic_hit).
    Diagnostics { prompt: &'static str },
    /// A place of a language server's answer, read in the list the host opens once an answer
    /// has several, with the preview of each row's place, and no history (ADR 0138, step 8b):
    /// never from keys or by name. The command takes the row with
    /// [`Editor::take_xref_hit`](crate::editor::Editor::take_xref_hit).
    Xref,
    /// A language server's code action, read in the list the host opens once an answer comes,
    /// and no history (ADR 0138, step 13): never from keys or by name. The command takes it with
    /// [`Editor::take_code_action_hit`](crate::editor::Editor::take_code_action_hit).
    CodeAction,
    /// The new name of a rename, read in a prompt that says what is renamed, which the host
    /// opens once the server checked the place, with the old name on `M-n`, and kept in the
    /// history named `history` (ADR 0138, step 14): never from keys or by name. The command
    /// reads it with [`Ctx::answer`](super::Ctx::answer).
    NewName { history: &'static str },
    /// The key that ran it, read with [`Ctx::input`](super::Ctx::input) or [`Ctx::key_char`](super::Ctx::key_char), and a numeric
    /// prefix argument as with `Count`. `M-x` does not list it, as no key runs it there
    /// (ADR 0076).
    Key,
    /// A numeric prefix argument, and with none or only `C-u`, what the OS clipboard
    /// holds, read with [`Ctx::clipboard`](super::Ctx::clipboard). The dispatcher reads the clipboard first, off
    /// the UI thread, and runs the command once it has the answer, as `yank` needs
    /// (ADR 0074).
    CountAndClipboard,
    /// A numeric prefix argument as with `Count`, and a character, read in a prompt that says
    /// `prompt`, which ends as soon as one is typed, as Emacs's `read-char-from-minibuffer`
    /// does, and keeps no history (ADR 0190). The agent channel gives the character as text,
    /// with no count. The command reads it with [`Ctx::char_answer`](super::Ctx::char_answer).
    CountAndChar { prompt: &'static str },
    /// An entry of the kill ring, read in a prompt that says `prompt` and completes over the
    /// ring, newest first, with the selected entry's text beside it, after the dispatcher has
    /// read the clipboard, as for `CountAndClipboard`, so that another app's newest copy is
    /// in the ring (ADR 0091). The command yanks it with
    /// [`Editor::yank_picked`](crate::editor::Editor::yank_picked).
    KillEntry { prompt: &'static str },
    /// A message the person sent from a native session's composer, read in a prompt that says
    /// `prompt` and completes over those the host gave, newest first, with the selected one's
    /// text beside it, and no history (ADR 0165). Only a composer reads it. The host takes it
    /// with [`Editor::take_past_prompt`](crate::editor::Editor::take_past_prompt).
    PastPrompt { prompt: &'static str },
    /// A string to replace and its replacement, read in two prompts kept in one history, a
    /// regexp's if `regexp`, before query-replace begins (ADR 0113). An empty first answer
    /// takes the last pair, with no second prompt. The command reads both with
    /// [`Ctx::replace_pair`](super::Ctx::replace_pair).
    Replace { regexp: bool },
    /// The replacement of isearch's string, read in one prompt, which ends the search; a
    /// regexp's if `regexp` or the search is one (ADR 0082). With no string yet, both strings
    /// are read, as for `Replace`. The command begins with
    /// [`Editor::replace_begin_searched`](crate::editor::Editor::replace_begin_searched).
    ReplaceSearched { regexp: bool },
}

/// What a buffer is read for, which decides the order and what the prompt takes (ADR 0088).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferPurpose {
    /// To show: the current buffer last, and a name that matches none makes a buffer.
    Switch,
    /// To kill: the current buffer first, and only a listed one.
    Kill,
}

impl ArgSpec {
    /// Whether a command with this spec, given `prefix`, waits for the clipboard.
    pub const fn reads_clipboard(self, prefix: Option<Prefix>) -> bool {
        match self {
            Self::CountAndClipboard => matches!(prefix, None | Some(Prefix::Universal(_))),
            Self::KillEntry { .. } => true,
            _ => false,
        }
    }
}
