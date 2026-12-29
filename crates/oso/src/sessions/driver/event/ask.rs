//! What a session's agent asks the person before it goes on (ADR 0341): a call that waits for their
//! word, with what of it is shown, and questions to answer.
//!
//! Must not depend on: a backend's lines, threads or the UI; plain types, and how that input is shown.
//!
//! - All of it but the ids is the agent's text, untrusted.
//! - [`Asked`] keeps the call's input as its backend wrote it, as an allow gives it back whole. It is
//!   the one JSON among the events. What is common hands it back with the person's answer, shows or
//!   lists it, and knows none of its fields: what decides reads [`Acts`], as the driver read it, and
//!   only `native::stand_in` looks in the JSON too, for a secret in any string, whatever its field
//!   (ADR 0186).

use serde_json::Value;

use super::call::{Kind, ToolInput};
use crate::channel::protocol::mode::PermissionMode;
use crate::channel::protocol::permission::Call;

/// The most questions one call asks: Claude's tool takes 1 to 4, and opencode's names no most.
pub const MAX_QUESTIONS: usize = 32;
/// The most options a question offers, or none: Claude's tool takes 2 to 4, and opencode's names no most.
pub const MAX_OPTIONS: usize = 99;
/// The most kept of an answer in the row of an answered call, in bytes.
pub const MAX_ASKED: usize = 8 << 10;
/// The most of a plan kept, in bytes.
pub const MAX_PLAN: usize = 64 << 10;

/// A request of the agent's, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// One about a call, which oso can ask the person about.
    Asked(Asked),
    /// One about a call that oso cannot read, but whose id it can: denied at once, saying `why`.
    Unreadable { request_id: String, why: String },
    /// One of another kind, which its backend calls `subtype`, cut to [`MAX_NAME`](super::MAX_NAME):
    /// refused at once, as oso answers none.
    Unsupported { request_id: String, subtype: String },
}

impl Request {
    /// The backend's id of it, which its answer names.
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    pub fn id(&self) -> &str {
        match self {
            Self::Asked(asked) => &asked.request_id,
            Self::Unreadable { request_id, .. } | Self::Unsupported { request_id, .. } => {
                request_id
            }
        }
    }
}

/// What oso answers a request with. Its driver makes the line, and an [`Reply::Allow`] is what lets a
/// call run.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// The call may run, this once: `tool`'s with `input`, [`Asked::input`] whole, but for what
    /// `with` puts in it.
    Allow {
        tool: String,
        input: Value,
        with: With,
    },
    /// It may not, and the agent is told why.
    Deny(String),
    /// oso answers no request of its kind, and says why.
    Refuse(String),
}

/// What the person gives a call that may run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum With {
    /// Nothing: it runs as it was asked.
    Nothing,
    /// The answer to each question it asks, in their order.
    Answers(Vec<QuestionAnswer>),
    /// The plan as the person edited it, if they did, and the session's mode after it, if it is not
    /// to be the one in which each call that would ask, asks.
    Plan {
        edit: Option<String>,
        mode: Option<PermissionMode>,
    },
}

/// The person's answer to one question: what they picked and their own words, apart, as each backend
/// takes them its own way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionAnswer {
    pub question: String,
    /// The labels of the options picked, in the options' order.
    pub picked: Vec<String>,
    pub own: Option<String>,
}

impl QuestionAnswer {
    /// All of it in one text, its picks and then the own words, as Claude Code is told it and a row
    /// shows it.
    pub fn joined(&self) -> String {
        let parts: Vec<&str> = (self.picked.iter())
            .chain(&self.own)
            .map(String::as_str)
            .collect();
        parts.join(", ")
    }
}

/// A request about a call: the call that would run, and what the backend says of who may answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// The backend's id of it, which its answer names.
    pub request_id: String,
    /// The tool, the call's id, and its input when it is at most
    /// [`MAX_INPUT`](crate::channel::protocol::permission::MAX_INPUT) bytes as JSON: what the person
    /// is asked about.
    pub call: Call,
    /// What it asks, read from that input.
    pub about: About,
    /// What it acts on, read from that input; none where the call has none.
    pub acts: Option<Box<Acts>>,
    /// The files and directories the call names, by which it is looked up where they lead.
    pub paths: Box<Paths>,
    /// How it is told that the call's row shows what the request asks.
    pub row: Row,
    /// The input whole, which an `allow` gives back.
    pub input: Value,
    /// Only the person answers it, never a stand-in.
    pub person_only: bool,
    /// Whether the auto mode's classifier handed the call to the person.
    pub classifier: bool,
    /// The driver's side may answer it itself in a moment, and then takes it back: it need not be shown at once.
    pub passing: bool,
    /// The task of the subagent that made the call, where the request itself says it.
    pub task: Option<String>,
}

impl Asked {
    /// Whether oso has no place to ask it in, and denies it unasked (ADR 0195, Q5 (a)): a request to
    /// run a call that the backend marks as needing the person, and that the classifier did not hand
    /// over. An `allow` would answer what oso never showed.
    pub fn unaskable(&self) -> bool {
        self.person_only && !self.classifier && matches!(self.about, About::Call { .. })
    }
}

/// How a request is told to be about the call its row shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Row {
    /// By what it acts on, against what the stream said of the call.
    #[default]
    ByActs,
    /// The driver compared the inputs whole: whether they are the same.
    Compared { same: bool },
}

/// The files and directories a call names, as the driver read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paths {
    /// Each that a field for one names.
    pub named: Vec<Named>,
    /// The whole paths by which the request itself says which files it is about, if it does.
    pub whole: Vec<String>,
}

/// A path that a call names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub path: String,
    /// Which of the parts asked about shows it; none only where no part is shown.
    pub part: Option<usize>,
}

/// Where a path leads, when that is elsewhere than it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leads {
    To(Target),
    /// A link on the way names something that is not there, which a write would make.
    Nowhere(Target),
    /// It could not be looked up.
    Unknown,
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Its whole path.
    pub path: String,
    /// Its path in the session's directory, if it is there.
    pub below: Option<String>,
    /// Its path in the session's project, or in its directory with no project, if it is there.
    pub project: Option<String>,
}

/// What a call acts on, by which it is judged and told from another (ADR 0186): the driver reads it
/// from the input, and judges nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Acts {
    /// The whole command a shell runs, for a tool that runs one.
    pub command: Option<String>,
    /// Every place the input names, whole.
    pub places: Vec<Place>,
    /// Those of its paths that lead elsewhere than they say, and where: looked up by the stream, never
    /// read from the input.
    pub leads: Vec<(String, Leads)>,
    /// What the call works on, read as the stream's own calls are.
    pub input: ToolInput,
}

/// A field that names where a call acts; `None` for one that cannot be read, or that a search leaves
/// out, as it then acts in the session's directory at the time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A file or a directory.
    Path(Option<String>),
    /// A search's pattern of names, which is relative to its path.
    Names(Option<String>),
}

/// What a request asks the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// To run a call: what its tool does, and what it asks for in the order it is shown, `None` for
    /// an input that cannot be shown.
    Call {
        kind: Kind,
        parts: Option<Vec<Part>>,
    },
    /// To run a call of this kind, of which the request does not say all that would run: it may be
    /// denied, and never allowed.
    Ungiven(Kind),
    /// Questions, or why they are not asked.
    Questions(Result<Vec<Choices>, Unasked>),
    /// To approve a plan; `None` for one that cannot be read.
    Plan(Option<Plan>),
}

impl About {
    /// What the tool of the call it is about does.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Call { kind, .. } | Self::Ungiven(kind) => *kind,
            Self::Questions(_) => Kind::Question,
            Self::Plan(_) => Kind::Plan,
        }
    }
}

/// A plan that waits to be approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Its text, cut to [`MAX_PLAN`].
    pub text: String,
    pub cut: bool,
    /// Every other field its request gives that holds something, each a [`Part::Field`]: an approval
    /// gives them back too.
    pub others: Vec<Part>,
}

/// One question and the options it offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    /// The question, whose text is also its answer's key.
    pub question: String,
    /// Its short label, if any.
    pub header: String,
    /// Each option's label and description.
    pub options: Vec<(String, String)>,
    /// It takes several options.
    pub multi: bool,
    /// Every other field of it, and after the last question the request's, that holds something, each a
    /// [`Part::Field`], and what it is of: the answers give them back too.
    pub others: Vec<(Of, Part)>,
}

/// What a field beside a question's own is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The question's option at this place.
    Option(usize),
    Question,
    /// The whole request.
    Request,
}

/// Why questions are denied unasked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unasked {
    /// Its input is over what a request carries, or there is none.
    Large,
    /// Its input is not as the tool's.
    Unread,
    /// Two of its questions, or of a question's options, read the same.
    Alike,
    /// A question that takes several has a label that holds `, `, by which the CLI joins those
    /// taken: one taken could read as several.
    Joined,
    /// It asks this many questions.
    Questions(usize),
    /// A question offers this many options.
    Options(usize),
    /// One of its texts is over what its driver reads of one, and was cut: this many bytes.
    Long(usize),
    /// A question's block would be over the lines a block shows.
    Tall,
}

/// A part of what a call asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// What a shell runs.
    Command(String),
    /// The file it changes.
    File(String),
    /// Where the path before it leads, in oso's words.
    Leads(Leads),
    /// Which of how many changes the parts after it are of, from 1.
    Nth(usize, usize),
    /// A text put in place of another.
    Change { old: String, new: String },
    /// A text written as a file's whole.
    Written(String),
    /// Why it runs, as the agent says.
    Why(String),
    /// Any other field: its name, and its value.
    Field(String, Shown),
    /// The parts after it are the call's again, after its changes'.
    Call,
    /// oso does not know the tool as the backend's own: a plugin or an MCP server may have added it.
    Added {
        /// The tool's name, where a script that the call runs calls it: the parts after it are what the script gives it.
        script: Option<String>,
        /// It is given something.
        input: bool,
    },
    /// Another than the agent wrote would run, as the backend or a plugin changed the call: the parts after it.
    Changed {
        /// The tool that would run, where it is another.
        tool: Option<String>,
        input: bool,
    },
    /// The parts after it are the call as the agent wrote it.
    Wrote { input: bool },
    /// What a call that a script makes asks for, before the parts that say it.
    Inside(Inside),
    /// In which directory a script's command runs.
    In(Where),
    /// The script that makes the call: its text, or the parts after it.
    Script(Option<String>),
}

/// What a script's call asks for, with the name of its action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inside {
    Runs(String),
    /// To change files.
    Changes(String),
    /// To reach a directory outside the project.
    Outside,
}

/// Where a script's command runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Where {
    /// In this directory, as the script wrote it.
    Directory(String),
    /// The script names none.
    Session,
    /// More than one of the script's calls may have asked.
    Unknown,
}

/// A field's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// A text, as it is: one that could be read as another value is JSON.
    Text(String),
    /// Any other, as JSON, in one line or more.
    Json(String),
}

/// A call's input `value` as indented JSON, cut to at most `max` bytes at a character, for the
/// person to read whole (ADR 0165, step 2), and whether it was cut.
pub fn pretty(value: &Value, max: usize) -> (String, bool) {
    json(value, max, true)
}

/// `value` as JSON, indented if `indented`, cut to at most `max` bytes at a character, and whether
/// it was cut.
pub(in crate::sessions::driver) fn json(
    value: &Value,
    max: usize,
    indented: bool,
) -> (String, bool) {
    struct Kept(Vec<u8>, usize);
    impl std::io::Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let room = self.1 - self.0.len();
            self.0.extend_from_slice(&bytes[..bytes.len().min(room)]);
            if bytes.len() > room {
                return Err(std::io::ErrorKind::FileTooLarge.into());
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut kept = Kept(Vec::new(), max);
    let written = if indented {
        serde_json::to_writer_pretty(&mut kept, value)
    } else {
        serde_json::to_writer(&mut kept, value)
    };
    let valid = std::str::from_utf8(&kept.0).map_or_else(|error| error.valid_up_to(), str::len);
    let text = String::from_utf8_lossy(&kept.0[..valid]).into_owned();
    (text, written.is_err())
}
