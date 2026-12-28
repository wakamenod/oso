//! `*report: NAME*`, a worker's report as the person reads it (ADR 0352, section 10): what oso saw, then the worker's
//! words, then the commands it ran, each under a heading of its own.
//!
//! Must not depend on: files, git's runs, threads, the channel, the UI or the app; plain values in, text and faces out.
//!
//! - It is made from the values that the orchestrator's reply is, so it withholds what that does.
//! - **Only oso's own lines begin at the left edge:** every line of a worker's text is set in, so none looks like a
//!   heading of oso's. A character that does not show is written out.
//! - What a face says, a word says too.

use std::ops::Range;
use std::path::{Component, Path};

use oso_core::syntax::{Highlight, Highlights};

use super::reply::{
    Checked, Command, Facts, From, MAX_FILES, Mark, Ran, Since, Text, Tree, line, shown,
};
use super::{Claim, Outcome, Report, Status};
use crate::sessions::driver::event::command::End;

const HEADING: Highlight = Highlight::Heading;
const QUIET: Highlight = Highlight::SessionQuiet;
const ALERT: Highlight = Highlight::SessionAlert;

/// The buffer's text.
#[derive(Debug)]
pub struct Page {
    pub text: String,
    pub faces: Highlights,
    /// The lines that name a file, each with its path under the worktree.
    pub files: Vec<(usize, String)>,
}

/// `report` of session `name` as the person reads it.
pub fn page(name: &str, report: &Report, facts: &Facts, ran: &Ran) -> Page {
    let mut out = Out::default();
    out.put(
        &format!("Report {} of {}", report.number, line(name)),
        Some(HEADING),
    );
    // To the minute, in the zone it was written in.
    let filed = report.filed.get(..16).unwrap_or(&report.filed);
    out.put(&format!("  {}", line(filed).replace('T', " ")), Some(QUIET));
    out.end();
    saw(&mut out, facts);
    words(&mut out, report);
    commands(&mut out, ran);
    out.done()
}

fn saw(out: &mut Out, facts: &Facts) {
    out.heading("What oso saw", "");
    let (since, loud) = match &facts.since.since {
        Since::Unchanged => ("unchanged since the report".to_owned(), None),
        Since::Changed(files) => (
            format!("{} changed since the report", count(*files, "file")),
            Some(ALERT),
        ),
        Since::NotKnown(why) => (format!("not known: {why}"), Some(QUIET)),
    };
    out.field("Work tree", &since, loud);
    if facts.since.secret > 0 {
        let secret = count(facts.since.secret, "file");
        out.field(
            "",
            &format!("{secret} that may hold secrets: not compared"),
            Some(QUIET),
        );
    }
    if facts.unsaved > 0 {
        let unsaved = format!("{} in oso not saved", count(facts.unsaved, "buffer"));
        out.field("", &unsaved, Some(ALERT));
    }
    if facts.shared {
        out.field(
            "",
            "another session runs in the same directory",
            Some(ALERT),
        );
    }
    match &facts.tree {
        Err(why) => out.field("Commit", &format!("not known: {why}"), Some(QUIET)),
        Ok(tree) => files(out, tree),
    }
    for (at, checked) in facts.commands.iter().enumerate() {
        let label = if at == 0 { "Commands" } else { "" };
        let (said, loud) = checked_words(checked);
        out.field(label, &format!("{}. {said}", at + 1), loud);
    }
}

fn files(out: &mut Out, tree: &Tree) {
    let short = tree.commit.get(..10).unwrap_or(&tree.commit);
    let on = match &tree.branch {
        Some(branch) => format!("{short} on {}", line(branch)),
        None => format!("{short}, on no branch"),
    };
    out.field("Commit", &on, None);
    let all = tree.files.len() + tree.more_files;
    let mut said = format!(
        "{} against {}",
        count(all, "file"),
        line(&tree.compared_with)
    );
    if tree.uncommitted > 0 {
        said += &format!(", {} not committed", tree.uncommitted);
    }
    out.field("Changed", &said, None);
    let shown = &tree.files[..tree.files.len().min(MAX_FILES)];
    for file in shown {
        if inside(&file.path) {
            out.files.push((out.line, file.path.clone()));
        }
        out.put(&" ".repeat(FIELD), None);
        match file.lines {
            None => out.put(&format!("{:>COUNTS$}", "not text"), Some(QUIET)),
            Some((added, removed)) => {
                let (added, removed) = (format!("+{added}"), format!("-{removed}"));
                let blanks = COUNTS.saturating_sub(added.len() + removed.len() + 1);
                out.put(&" ".repeat(blanks), None);
                out.put(&added, Some(Highlight::DiffAdded));
                out.put(" ", None);
                out.put(&removed, Some(Highlight::DiffRemoved));
            }
        }
        out.put(&format!("  {}", line(&file.path)), None);
        out.end();
    }
    for (left, why) in [
        (all - shown.len(), "more"),
        (tree.secret, "that may hold secrets, not named"),
        (tree.not_looked_at, "that git was told not to look at"),
    ] {
        if left > 0 {
            out.field("", &format!("{} {why}", count(left, "file")), Some(QUIET));
        }
    }
}

/// oso's word on a command, and its face if it needs the reader's eye.
fn checked_words(checked: &Checked) -> (String, Option<Highlight>) {
    let mut said = checked.mark.words();
    let fine = match &checked.mark {
        Mark::Ran(end) => fine(end),
        Mark::NotFound | Mark::NotSeen | Mark::NotCheckable => false,
    };
    for (holds, more) in [
        (checked.differs, "the worker says another end"),
        (checked.edited_after, "a file was edited after it"),
        (checked.by_subagent, "by a subagent"),
    ] {
        if holds {
            said = format!("{said}; {more}");
        }
    }
    if let Some(directory) = &checked.directory {
        said = format!("{said}; in {}", line(directory));
    }
    let loud = !fine || checked.differs || checked.edited_after;
    (said, loud.then_some(ALERT))
}

fn fine(end: &End) -> bool {
    matches!(end, End::NoError | End::Status(0))
}

fn words(out: &mut Out, report: &Report) {
    let words = &report.words;
    out.heading("What the worker says", "not checked by oso");
    let loud = (words.status != Status::Done).then_some(ALERT);
    out.field("Status", words.status.name(), loud);
    out.told("Summary", &words.summary);
    for (at, claim) in words.commands.iter().enumerate() {
        let label = if at == 0 { "Commands" } else { "" };
        out.told(label, &claimed(at + 1, claim));
    }
    for (at, left) in words.left.iter().enumerate() {
        out.told(if at == 0 { "Left" } else { "" }, &format!("- {left}"));
    }
    if let Some(stopped) = &words.stopped {
        out.told("Stopped", stopped);
    }
}

/// The claim, the lines after its first set in under it.
fn claimed(number: usize, claim: &Claim) -> String {
    let outcome: Outcome = claim.outcome;
    let note = (claim.note.as_ref()).map_or_else(String::new, |note| format!(": {note}"));
    let said = format!("{}\n{}{note}", claim.command, outcome.name());
    format!("{number}. {}", said.replace('\n', "\n   "))
}

fn commands(out: &mut Out, ran: &Ran) {
    let from = match ran.from {
        From::Stream => "newest first",
        From::Hooks => "newest first, as its hooks told",
    };
    out.heading("Commands it ran", from);
    if ran.gap {
        out.set_in(
            "Some are missing: the record does not go back to the session's start",
            QUIET,
        );
    }
    if ran.commands.is_empty() {
        out.set_in("None that oso saw", QUIET);
    }
    for command in &ran.commands {
        one_command(out, command);
    }
    if ran.more || ran.earlier_not_kept > 0 {
        out.set_in("Older ones are not shown", QUIET);
    }
}

fn one_command(out: &mut Out, command: &Command) {
    let mut end = command.end.words();
    if command.named {
        end += "; in the report";
    }
    if command.by_subagent {
        end += "; by a subagent";
    }
    if let Some(directory) = &command.directory {
        end = format!("{end}; in {}", line(directory));
    }
    out.put(&format!("  {:>4}  ", command.number), Some(QUIET));
    let face = if fine(&command.end) { QUIET } else { ALERT };
    out.put(&end, Some(face));
    out.end();
    match &command.text {
        Text::MayHoldSecret => out.told_at(8, "not shown: it may hold a secret", Some(QUIET)),
        Text::Given { text, whole } => {
            out.told_at(8, text, None);
            if let Some(bytes) = whole {
                out.told_at(8, &format!("(cut: {bytes} bytes in all)"), Some(QUIET));
            }
        }
    }
}

fn count(n: usize, what: &str) -> String {
    match n {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    }
}

/// Whether `path`, read from a file any program can write, stays under the worktree it is joined to.
fn inside(path: &str) -> bool {
    let parts = || Path::new(path).components();
    parts().next().is_some() && parts().all(|part| matches!(part, Component::Normal(_)))
}

/// The column of a field's value, past the longest label.
const FIELD: usize = 13;

/// The cells of a file's lines added and removed.
const COUNTS: usize = 11;

#[derive(Default)]
struct Out {
    text: String,
    faces: Vec<(Range<usize>, Highlight)>,
    files: Vec<(usize, String)>,
    /// The line written now.
    line: usize,
}

impl Out {
    fn put(&mut self, text: &str, face: Option<Highlight>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(face) = face.filter(|_| !text.is_empty()) {
            self.faces.push((start..self.text.len(), face));
        }
    }

    fn end(&mut self) {
        self.text.push('\n');
        self.line += 1;
    }

    fn heading(&mut self, text: &str, note: &str) {
        self.end();
        self.put(text, Some(HEADING));
        if !note.is_empty() {
            self.put(&format!("  {note}"), Some(QUIET));
        }
        self.end();
    }

    /// One line of oso's own.
    fn field(&mut self, label: &str, text: &str, face: Option<Highlight>) {
        self.label(label);
        self.put(text, face);
        self.end();
    }

    fn label(&mut self, label: &str) {
        self.put(
            &format!("  {label:<width$}", width = FIELD - 2),
            Some(QUIET),
        );
    }

    /// The worker's text beside `label`, each of its lines set in.
    fn told(&mut self, label: &str, text: &str) {
        for (at, line) in shown(text).split('\n').enumerate() {
            self.label(if at == 0 { label } else { "" });
            self.put(line, None);
            self.end();
        }
    }

    fn told_at(&mut self, column: usize, text: &str, face: Option<Highlight>) {
        for line in shown(text).split('\n') {
            self.put(&" ".repeat(column), None);
            self.put(line, face);
            self.end();
        }
    }

    fn set_in(&mut self, text: &str, face: Highlight) {
        self.put(&format!("  {text}"), Some(face));
        self.end();
    }

    fn done(self) -> Page {
        let mut at = 0;
        let runs = self.faces.iter().flat_map(|(range, face)| {
            let plain = (range.start - at, None);
            at = range.end;
            [plain, (range.len(), Some(*face))]
        });
        let mut faces = Highlights::new(self.text.len());
        faces.replace(0..self.text.len(), runs);
        Page {
            faces,
            text: self.text,
            files: self.files,
        }
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
