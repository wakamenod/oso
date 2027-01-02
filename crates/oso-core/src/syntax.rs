//! What syntax highlighting shares with the editor: the edits a parser follows, and a buffer's
//! highlights, a map of runs that follows edits until the next report (ADR 0111). The parsers
//! themselves are in `oso-syntax`, which only the tip crate uses.
//!
//! Must not depend on: `buffer`, `editor` or `display_map`; it sees only offsets.

mod compose;
mod defuns;
mod highlights;

use std::ops::RangeInclusive;

pub use compose::compose;
pub use defuns::{Defun, DefunKind, Defuns};
pub(crate) use highlights::RunsBefore;
pub use highlights::{Highlights, Runs};

/// The largest text highlighted: a larger buffer stays plain, and keeps no log of its edits. A
/// tree and its highlights cost 15 to 45 times the text in code, and about 55 in Markdown (ADR
/// 0111, as amended 2026-12-18).
pub const MAX_BYTES: usize = 12 << 20;

/// The largest Markdown highlighted, in a buffer or a document: highlighting Markdown costs far
/// more than code, and 10 MiB of it passes the time limits (ADR 0111, as amended 2026-12-18).
pub const MAX_MARKDOWN_BYTES: usize = 2 << 20;

/// The largest CSV or TSV highlighted: its reader makes no tree, and only what windows show is painted
/// (ADR 0384).
pub const MAX_CSV_BYTES: usize = 64 << 20;

/// One replacement in a batch of edits: `old_len` bytes at `start` became `new_len` bytes.
///
/// A batch is what one command did to a buffer. Its splices are ascending and apart, and every
/// offset in them is in the text before the batch, as the cursors follow them (ADR 0053).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    /// Where the replaced text starts, in bytes.
    pub start: usize,
    /// How many bytes were replaced.
    pub old_len: usize,
    /// How many bytes replaced them.
    pub new_len: usize,
}

/// What a range of text is, as highlighting tells it. It names no colour: the renderer gives
/// each a face, and a theme its colours (ADR 0111).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Highlight {
    /// A comment, and a doc comment.
    Comment,
    /// A string or a character, with its escapes.
    String,
    /// A keyword, or a label.
    Keyword,
    /// A type, or a constructor.
    Type,
    /// A function or a method.
    Function,
    /// A constant, a number or a boolean.
    Constant,
    /// A field, or a key in TOML.
    Property,
    /// A macro or an attribute.
    Macro,
    /// A heading in Markdown, drawn bold (ADR 0351).
    Heading,
    /// Emphasis in Markdown, Org or a reply that a font can slant: drawn in italic, in the text's
    /// colour. One with a letter no font slants ([`is_upright`]) is [`Highlight::Emphasis`], or a
    /// reply's [`Highlight::SessionEmphasis`] (ADR 0351).
    PlainEmphasis,
    /// A link or a reference in Markdown.
    Link,
    /// The marks of Markdown, drawn faint (ADR 0351): of headings, emphasis, code, fences, lists,
    /// quotes, links and tables, and thematic breaks.
    Markup,
    /// A line a review's diff puts in, with its `+` (ADR 0122), or a git status's hunk (ADR
    /// 0127). Only the host's review view and status give these and the review faces below; no
    /// parser does.
    DiffAdded,
    /// A line a review's diff takes out, with its `-`.
    DiffRemoved,
    /// A file's header in a review.
    DiffFileHeader,
    /// A hunk's header in a review, `@@ -40,3 +40,7 @@`.
    DiffHunkHeader,
    /// The words of an added line that refinement marks, in a git status (ADR 0127, step 1c):
    /// drawn on the refined background, as a review's are.
    DiffRefineAdded,
    /// The words of a removed line that refinement marks.
    DiffRefineRemoved,
    /// As [`Highlight::DiffRefineAdded`], in the looks of what the file's language says the words
    /// are, such as a Markdown file's bold (ADR 0354).
    DiffRefineAddedIn(OrgLooks),
    /// As [`Highlight::DiffRefineAddedIn`], of a removed line.
    DiffRefineRemovedIn(OrgLooks),
    /// The label of the person's comment in a review.
    CommentPerson,
    /// The label of an agent's comment in a review.
    CommentAgent,
    /// A comment whose line went, or what says so.
    Outdated,
    /// A comment of the person's sent to the agent, and not changed since: its bar, label and
    /// text, dimmed (ADR 0122, step 12).
    Sent,
    /// What says a hunk was accepted, rejected or viewed, and a file's count of them (ADR 0122,
    /// step 5).
    Decided,
    /// What needs the person: a session's needs-input mark (ADR 0131, as amended), and words
    /// and signs that wait on the person. Only the host gives these; no parser does.
    SessionAlert,
    /// A waiting session's mark and name on the lit beat of its blink, drawn inverse on a fill
    /// in the alert's colour (ADR 0140, as amended): only the host's `*Spaces*` gives these.
    SessionAlertLit,
    /// The key that answers a native session's request, drawn on a chip: only the host gives it; no
    /// parser does.
    KeyChip,
    /// A request's title, and what names it in its keys' row (ADR 0353): oso's words alone; no
    /// parser gives this or the next.
    RequestTitle,
    /// A key of a request's beside the one that answers.
    RequestKey,
    /// What a line of a native session's request starts with, under its title (ADR 0182), which
    /// its tint is drawn by: oso's marks and words alone; no parser gives it.
    RequestBody,
    /// The title of a notice of a native session's, which its bar is drawn by (ADR 0393): oso's words
    /// alone; no parser gives this or the two below.
    TellTitle,
    /// The mark and the word of one that something failed.
    TellFailed,
    /// What a notice says, which its ground is drawn by.
    TellBody,
    /// The chosen row of enghi's task list (ADR 0191, E3) and of a list of previews (ADR 0360):
    /// only the host gives it.
    EnghiCurrent,
    /// Work under way: a working session's mark, and what is still running.
    SessionWorking,
    /// A done session's mark.
    SessionDone,
    /// A failed session's mark, and what went wrong (ADR 0131, as amended).
    SessionFailed,
    /// The mark of a session ready for review (ADR 0131, as amended).
    SessionReview,
    /// An idle session's mark (ADR 0131, as amended).
    SessionIdle,
    /// What is said quietly in `*Spaces*`: a stopped session's mark, a place, a reason, and a
    /// whole row of a session run outside oso.
    SessionQuiet,
    /// The name of the space in front in `*Spaces*` (ADR 0140).
    SessionFront,
    /// A space's name in `*Spaces*` (ADR 0140).
    SessionSpace,
    /// A repository's name in `*Spaces*` (ADR 0140).
    SessionRepository,
    /// What the person said in a native session (ADR 0165, "The rows' colours"). Only the
    /// host's transcripts give these and the 23 below; no parser does.
    SessionPrompt,
    /// What a line of the person's starts with, such as `〉`, which its bar is drawn by (ADR 0327).
    SessionPromptMark,
    /// What an agent wrote to start a native session, or another session's message to it, open.
    SessionBrief,
    /// What a line of it starts with, and who it is from, which its bar is drawn by.
    SessionBriefMark,
    /// A tool's name on its row, which no reply's text is in.
    SessionTool,
    /// What is looked up on a row of the host's and not read, such as how long a turn took or a
    /// session's age (ADR 0354).
    SessionFaint,
    /// Inline code in a reply, and a fence's in no language oso reads.
    SessionCode,
    /// What stands for a bullet, a list's number, a quote or a rule in a reply.
    SessionBullet,
    /// The box rules of a table in a reply.
    SessionTable,
    /// A heading in a reply, drawn in bold (ADR 0165, "The look: styles").
    SessionHeading,
    /// Strong text in a reply, and a table's header.
    SessionStrong,
    /// Inline code in strong text or a heading.
    SessionStrongCode,
    /// Emphasis in a reply with a letter no font slants, drawn in italic, in a colour that tells it
    /// (ADR 0351).
    SessionEmphasis,
    /// A link in a reply, drawn underlined.
    SessionLink,
    /// What Claude thought, drawn in italic.
    SessionThinking,
    /// The mark of a call or of thinking under way.
    SessionRunning,
    /// The icon of a tool that reads, or its character, as the 7 below.
    SessionIconRead,
    /// One that changes files.
    SessionIconWrite,
    /// One that runs commands.
    SessionIconShell,
    /// One that searches.
    SessionIconSearch,
    /// One that runs an agent.
    SessionIconAgent,
    /// One that reads the web.
    SessionIconWeb,
    /// One that keeps tasks.
    SessionIconTask,
    /// Any other.
    SessionIconOther,
    /// A directory listing's header line, its path (ADR 0134). Only the host's listings give
    /// these seven; no parser does.
    DiredHeader,
    /// A directory's name, or a link's that leads to one.
    DiredDirectory,
    /// A link's name.
    DiredSymlink,
    /// The name of a link that leads nowhere.
    DiredBrokenSymlink,
    /// The name of a file someone may run.
    DiredExecutable,
    /// The name of a pipe, a socket or a device.
    DiredSpecial,
    /// The mode, owner, size and time of a row, said quietly.
    DiredDetails,
    /// A row's mark, `*`.
    DiredMark,
    /// The name of a marked row.
    DiredMarked,
    /// A row's deletion flag, `D`, and the row's name (`d`).
    DiredFlagged,
    /// A git status section's heading, such as `Unstaged changes (2)` (ADR 0127). Only the
    /// host's status buffers give these six; no parser does.
    GitSectionHeading,
    /// The name of the branch checked out, in bold (ADR 0354).
    GitBranchHead,
    /// A local branch's name.
    GitBranchLocal,
    /// A remote branch's name, such as an upstream.
    GitBranchRemote,
    /// A commit's short id, faint: looked up, not read (ADR 0354).
    GitHash,
    /// What a status says quietly: a label, a file's status letter and counts, a pull request's number, ahead and behind, notes and marks.
    GitDetail,
    /// What a commit's message holds past what its line should (ADR 0127, step 1b): the
    /// summary's characters past 50, a body line's past 72, and a second line that is not
    /// empty. Only the host gives these; no parser does.
    GitCommitOverlong,
    /// A graph's lanes (ADR 0127, step 4), coloured in turn: the lane at index `i` takes the
    /// `i % 8`th. Only the host's graph buffers give these.
    GitLane0,
    GitLane1,
    GitLane2,
    GitLane3,
    GitLane4,
    GitLane5,
    GitLane6,
    GitLane7,
    /// A tag's name on a graph's row.
    GitTag,
    /// What a graph's filter matched in a row, and each filter's value in its heading (step
    /// 4c).
    GitMatch,
    /// The lines of an annotation (ADR 0209) by their commit's age, as Emacs's `vc-annotate`
    /// colours them: `GitAge0` the newest of the file's commits, `GitAge17` the oldest, the steps
    /// spread evenly over the span between them. A dark theme draws a line's text in its age's
    /// colour, a light one fills its row with it. Only the host's annotations give these.
    GitAge0,
    GitAge1,
    GitAge2,
    GitAge3,
    GitAge4,
    GitAge5,
    GitAge6,
    GitAge7,
    GitAge8,
    GitAge9,
    GitAge10,
    GitAge11,
    GitAge12,
    GitAge13,
    GitAge14,
    GitAge15,
    GitAge16,
    GitAge17,
    /// An annotation's line that no commit has yet: changed in the buffer or the work tree.
    GitUncommitted,
    /// A sample's `AC` in `*jejeje*`, and "All N tests passed!" (ADR 0191). Only the host's
    /// `*jejeje*` gives these six; no parser does.
    JejejeAc,
    /// A sample's `WA`, and "N / M passed".
    JejejeWa,
    /// A sample's `TLE`.
    JejejeTle,
    /// A sample's `RE`.
    JejejeRe,
    /// A sample's `SKIP`.
    JejejeSkip,
    /// What is said quietly: oso's lines, and the labels of a wrong answer's blocks.
    JejejeDetail,
    /// The used part of a plan limit's bar in `*usage*`, and its percent (ADR 0208). Only the
    /// host's `*usage*` gives these three; no parser does.
    UsageBar,
    /// A limit past 70% used, or one the CLI calls a warning.
    UsageWarning,
    /// A limit past 90% used, or one the CLI calls critical.
    UsageCritical,
    /// A match of a search, listed with its line as occur lists it: a PDF's occur list (ADR
    /// 0231, step 6c), drawn in the colour of a completion's matched characters. Only the host
    /// gives it; no parser does.
    Match,
    /// What a server or a run says of a line in a list of places (ADR 0368, step 7), by how severe it
    /// is, in the colours a diagnostic has. Only the host's lists give these three; no parser does.
    ListedError,
    ListedWarning,
    ListedInformation,
    /// One of a terminal's 16 colors, 0 to 15, in a terminal's copy (ADR 0203, step 3): drawn in
    /// the theme's `terminal-color-N`. Only the host gives these; no parser does.
    Terminal(u8),
    /// An Org heading's title, by its level, 1 to 8 (ADR 0228): a deeper heading takes the
    /// level its depth comes to when the eight repeat, as Org's level faces do.
    OrgHeading(u8),
    /// What Org says of the text rather than in it, drawn dim: `#+KEY:` lines, block and
    /// drawer lines with their header arguments, and the markers, stars, brackets and link
    /// targets around Org's text.
    OrgMeta,
    /// The value of an Org document's `#+title:`.
    OrgTitle,
    /// The key of a property in an Org drawer, `:KEY:`.
    OrgProperty,
    /// Org's `=verbatim=` text.
    Verbatim,
    /// Org's `~code~` text.
    Code,
    /// Org's `*strong*` text and Markdown's `**strong**`, drawn in bold.
    Strong,
    /// Emphasis in Org or Markdown with a letter no font slants, drawn in italic, in a colour that
    /// tells it (ADR 0351).
    Emphasis,
    /// Org's `_underlined_` text.
    Underline,
    /// Org's `+struck+` text, struck through.
    Strike,
    /// A list item's bullet in Org.
    Bullet,
    /// An Org table's row.
    Table,
    /// An Org heading's `TODO`.
    Todo,
    /// An Org heading's `DONE`.
    Done,
    /// An Org heading's tags, `:a:b:`.
    Tag,
    /// An Org timestamp, `<2026-12-05 Sat>` or `[2026-12-05 Sat]`.
    Date,
    /// A list item's checkbox in Org, `[ ]`, `[X]` or `[-]`.
    Checkbox,
    /// Org or Markdown markup inside one or more spans of emphasis or a Markdown heading, such as
    /// the `/b/` of `+a /b/ c+`: in
    /// `class`'s colour, with its own look and the looks of the spans `around` it, as Emacs
    /// combines nested faces (ADR 0228, step 13).
    OrgNested {
        /// What the innermost span is.
        class: OrgClass,
        /// The looks of the spans that hold it.
        around: OrgLooks,
    },
    /// A place in a file that a run's output names (ADR 0361), drawn underlined.
    RunPlace,
}

/// Where Unicode has Chinese, Japanese and Korean letters and their marks, which fonts have no
/// italic of (ADR 0351).
const UPRIGHT: [RangeInclusive<char>; 8] = [
    '\u{1100}'..='\u{11ff}',
    '\u{2e80}'..='\u{a4cf}',
    '\u{a960}'..='\u{a97f}',
    '\u{ac00}'..='\u{d7ff}',
    '\u{f900}'..='\u{faff}',
    '\u{fe30}'..='\u{fe6f}',
    '\u{ff00}'..='\u{ffef}',
    '\u{20000}'..='\u{3ffff}',
];

/// Whether no font slants `c`: a Chinese, Japanese or Korean letter, or a full-width form (ADR
/// 0351).
pub fn is_upright(c: char) -> bool {
    c >= *UPRIGHT[0].start() && UPRIGHT.iter().any(|range| range.contains(&c))
}

impl Highlight {
    /// The looks a file's own markup is drawn in, as Org's, Markdown's and what is nested in
    /// theirs: none for any other class. The renderer's looks agree, which a test there says.
    pub fn markup_looks(self) -> OrgLooks {
        let mut looks = OrgLooks::default();
        match self {
            Self::Strong | Self::Heading | Self::Todo => looks.strong = true,
            Self::Emphasis | Self::PlainEmphasis => looks.emphasis = true,
            Self::Underline => looks.underline = true,
            Self::Strike => looks.strike = true,
            Self::OrgNested { class, around } => {
                let own = class.alone().markup_looks();
                looks = OrgLooks {
                    strong: own.strong || around.strong,
                    emphasis: own.emphasis || around.emphasis,
                    underline: own.underline || around.underline,
                    strike: own.strike || around.strike,
                };
            }
            _ => {}
        }
        looks
    }
}

/// What Org or Markdown markup inside a span of emphasis is ([`Highlight::OrgNested`]): a span
/// of emphasis itself, verbatim text, code, a link, a timestamp, or a marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrgClass {
    /// As [`Highlight::Strong`].
    Strong,
    /// As [`Highlight::Emphasis`].
    Emphasis,
    /// As [`Highlight::Underline`].
    Underline,
    /// As [`Highlight::Strike`].
    Strike,
    /// As [`Highlight::Verbatim`].
    Verbatim,
    /// As [`Highlight::Code`].
    Code,
    /// As [`Highlight::Link`].
    Link,
    /// As [`Highlight::OrgMeta`]: a marker, or a link's brackets and target.
    Meta,
    /// As [`Highlight::Date`].
    Date,
    /// As [`Highlight::PlainEmphasis`].
    PlainEmphasis,
    /// As [`Highlight::String`], which Markdown's inline code is.
    InlineCode,
}

impl OrgClass {
    /// The highlight the same markup has when no span holds it.
    pub fn alone(self) -> Highlight {
        match self {
            Self::Strong => Highlight::Strong,
            Self::Emphasis => Highlight::Emphasis,
            Self::Underline => Highlight::Underline,
            Self::Strike => Highlight::Strike,
            Self::Verbatim => Highlight::Verbatim,
            Self::Code => Highlight::Code,
            Self::Link => Highlight::Link,
            Self::Meta => Highlight::OrgMeta,
            Self::Date => Highlight::Date,
            Self::PlainEmphasis => Highlight::PlainEmphasis,
            Self::InlineCode => Highlight::String,
        }
    }
}

/// The looks of Org's spans of emphasis that hold some markup ([`Highlight::OrgNested`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four looks that add up independently, as Emacs's face attributes"
)]
pub struct OrgLooks {
    /// Inside `*strong*`, or a Markdown heading: bold.
    pub strong: bool,
    /// Inside `/emphasis/`: italic.
    pub emphasis: bool,
    /// Inside `_underlined_`: a line under it.
    pub underline: bool,
    /// Inside `+struck+`: a line through it.
    pub strike: bool,
}
