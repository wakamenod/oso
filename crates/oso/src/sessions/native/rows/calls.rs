//! A native session's tool calls among its rows (ADR 0165): adding a call, to a row of its own
//! or to the last row it may share, putting the whole call in its place, changing a call
//! found by its id, finding one that waits for the person's permission, saying that it does, and
//! how the person answered it (step 2), questions with all that was asked (ADR 0182,
//! "Answered"); and folding a row, or one call of a row that holds several.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.
//!
//! - What a question's row keeps of what was asked is within a request's bounds,
//!   [`MAX_INPUT`] bytes in all, at most [`MAX_QUESTIONS`] questions of [`MAX_OPTIONS`]
//!   options, and each answer within [`MAX_ASKED`], as the person's own words may be longer.

use std::ops::Range;
use std::path::Path;

use oso_core::buffer::Buffer;

use super::{Kind, MAX_GROUP, Open, Row, RowChange, Rows, Tool, ToolInput, ToolState};
use crate::sessions::driver::event::ask::{MAX_ASKED, MAX_OPTIONS, MAX_QUESTIONS};
use crate::sessions::driver::event::call::{self, Called, MAX_INPUT};
use crate::sessions::driver::event::images::Images;
use crate::sessions::driver::event::session::Child;
use crate::sessions::native::capped;
use crate::sessions::native::request::Subagent;
use crate::sessions::send::output::parted;

/// The kinds of tools whose calls one after another share a row, each with its own tool's alone:
/// they read or search files, and change nothing.
const GROUPED: [call::Kind; 2] = [call::Kind::Read, call::Kind::Search];

/// A question the person answered, with all that was asked: what its call's row shows
/// (ADR 0182, "Answered").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    /// Its short label, empty if it has none.
    pub header: String,
    pub question: String,
    /// Each option's label and description.
    pub options: Vec<(String, String)>,
    /// An option's label, several joined, or the person's own words.
    pub answer: String,
}

impl Rows {
    /// Adds a tool call: to the last row when it and every call there are calls of one tool
    /// of a kind [`GROUPED`] names and may share a row, else as a row of its own. Says what changed,
    /// the row and the call's place in it.
    pub(super) fn add_call(&mut self, call: Tool, depth: u8) -> (RowChange, usize, usize) {
        let id = call.id.clone();
        self.turn.push(id.clone());
        let last = self.rows.len().wrapping_sub(1);
        let shares = self.may_share(&call)
            && matches!(self.rows.last(), Some(Row { kind: Kind::Tools(tools), .. })
                if tools.iter().all(|tool| !tool.apart && self.may_share(tool)));
        if let Some(Row {
            kind: Kind::Tools(tools),
            depth: at,
            ..
        }) = self.rows.last_mut()
            && *at == depth
            && shares
            && tools.len() < MAX_GROUP
            && tools.iter().all(|tool| tool.name == call.name)
        {
            tools.push(call);
            let slot = tools.len() - 1;
            self.calls.insert(id, (last, slot));
            return (RowChange::Changed(last), last, slot);
        }
        let change = self.push(Kind::Tools(vec![call]), depth, true);
        let row = self.rows.len() - 1;
        self.calls.insert(id, (row, 0));
        (change, row, 0)
    }

    /// Whether `call` may share a row: a read or a search inside the session's directory, of
    /// nothing that may hold secrets.
    pub(super) fn may_share(&self, call: &Tool) -> bool {
        if !GROUPED.contains(&call.kind) || call.input.cut {
            return false;
        }
        // One not known to match text may name paths.
        let pattern_inside = call.input.matches_text
            || call
                .input
                .text
                .as_deref()
                .is_none_or(|text| !text.starts_with(['/', '~', '\\']) && !text.contains(".."));
        let path_inside = call
            .input
            .path
            .as_deref()
            .is_none_or(|path| self.inside(Path::new(path)));
        pattern_inside && path_inside
    }

    /// Whether `path` is inside the session's directory and names nothing that may hold
    /// secrets (ADR 0044).
    pub(super) fn inside(&self, path: &Path) -> bool {
        let path = self.directory.join(path);
        path.starts_with(&self.directory)
            && !path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
            && !Buffer::judge_name(&path).is_withheld()
    }

    /// Puts a whole tool call in its open place, or adds it. A call that joined a row while
    /// its input streamed and may not share it leaves for a row of its own when it is the
    /// last call of the last row, and is marked [`Tool::apart`] when it is not.
    pub(super) fn fill_call(
        &mut self,
        open: Option<Open>,
        mut call: Tool,
        depth: u8,
    ) -> Vec<RowChange> {
        let Some(open) = open else {
            return vec![self.add_call(call, depth).0];
        };
        let shares = self.may_share(&call);
        let last_row = open.row + 1 == self.rows.len();
        let Kind::Tools(tools) = &mut self.rows[open.row].kind else {
            return Vec::new();
        };
        let count = tools.len();
        let Some(place) = tools.get_mut(open.slot) else {
            return Vec::new();
        };
        call.folded = place.folded;
        if count == 1 || shares {
            *place = call;
            return vec![RowChange::Changed(open.row)];
        }
        if last_row && open.slot + 1 == count {
            tools.pop();
            let id = call.id.clone();
            let change = self.push(Kind::Tools(vec![call]), depth, true);
            self.calls.insert(id, (self.rows.len() - 1, 0));
            return vec![RowChange::Changed(open.row), change];
        }
        call.apart = true;
        *place = call;
        vec![RowChange::Changed(open.row)]
    }

    /// What the agent or the task that a call started does, or that it is over.
    pub(super) fn child(&mut self, child: Child) -> Vec<RowChange> {
        let Some(id) = child.call else {
            return Vec::new();
        };
        let doing = (child.doing)
            .and_then(|doing| self.update_call(&id, |tool| tool.progress = Some(doing)));
        let mut changes: Vec<RowChange> = doing.into_iter().collect();
        if child.over.is_some() {
            changes.extend(self.agent_over(&id));
        }
        changes
    }

    /// Turns the row at `index` between folded and not, or with `slot` that call of the row
    /// when the row is open and holds several. Rows of one line do not fold.
    pub fn toggle(&mut self, index: usize, slot: Option<usize>) -> Option<RowChange> {
        let row = self.rows.get_mut(index)?;
        match (&mut row.kind, slot) {
            (Kind::Tools(tools), Some(slot)) if tools.len() > 1 && !row.folded => {
                let tool = tools.get_mut(slot)?;
                tool.folded = !tool.folded;
            }
            // Thinking with no text has nothing to open.
            (Kind::Thinking { text, .. }, _) if text.is_empty() => return None,
            // Of a message, only the outputs in it fold.
            (Kind::Prompt(text), _) => {
                parted(text)?;
                row.folded = !row.folded;
            }
            (Kind::Tools(_) | Kind::Thinking { .. } | Kind::Peer { .. } | Kind::Wake { .. }, _) => {
                row.folded = !row.folded;
            }
            _ => return None,
        }
        Some(RowChange::Changed(index))
    }

    /// Shows all the pictures of the call in row `index`, the one at `slot` of a row of several,
    /// past the first its row shows (ADR 0231, step 8).
    pub fn show_all_images(&mut self, index: usize, slot: Option<usize>) -> Option<RowChange> {
        let Kind::Tools(tools) = &mut self.rows.get_mut(index)?.kind else {
            return None;
        };
        let tool = tools.get_mut(slot.unwrap_or(0))?;
        (!tool.all_images).then(|| {
            tool.all_images = true;
            RowChange::Changed(index)
        })
    }

    /// Point is on picture `at` of the grid `grid` of row `index` (ADR 0325): of the folded
    /// turn's the row ends with `turn`, else of the person's, or of those the call at `slot`
    /// brought. The row draws its label with that one's name.
    pub fn picture_at_point(
        &mut self,
        index: usize,
        (slot, turn): (Option<usize>, bool),
        (grid, at): (&Range<usize>, usize),
    ) -> Option<RowChange> {
        let row = self.rows.get_mut(index)?;
        let at_point = match &mut row.kind {
            _ if turn => &mut row.worked.as_mut()?.pictures.at_point,
            Kind::Pictures(images) => &mut images.at_point,
            Kind::Tools(tools) => {
                let result = tools.get_mut(slot.unwrap_or(0))?.result.as_mut()?;
                &mut result.images.at_point
            }
            _ => return None,
        };
        at_point.put(grid, at);
        Some(RowChange::Changed(index))
    }

    /// The files `SendUserFile` call `id` sent, read (ADR 0318): its result shows them, its row
    /// opens on them as on any call's pictures, and its turn keeps them while folded. Nothing
    /// for a call no row holds, or one with no result.
    pub fn files_sent(&mut self, id: &str, files: Images) -> Vec<RowChange> {
        let mut changes = Vec::new();
        let any = !files.is_empty();
        changes.extend(self.update_call(id, |tool| {
            if let Some(result) = &mut tool.result {
                result.images = files;
                tool.folded &= !any;
            }
        }));
        if let Some(&(row, _)) = self.calls.get(id).filter(|_| any) {
            self.rows[row].folded = false;
            changes.extend(self.turn_pictures_of(row));
        }
        changes
    }

    /// Changes the call `id`, if there is one, and says its row changed.
    pub(super) fn update_call(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Tool),
    ) -> Option<RowChange> {
        let &(row, slot) = self.calls.get(id)?;
        let Kind::Tools(tools) = &mut self.rows.get_mut(row)?.kind else {
            return None;
        };
        change(tools.get_mut(slot)?);
        Some(RowChange::Changed(row))
    }

    /// Call `id`, while a row holds it.
    pub fn call(&self, id: &str) -> Option<&Tool> {
        let &(row, slot) = self.calls.get(id)?;
        let Kind::Tools(tools) = &self.rows.get(row)?.kind else {
            return None;
        };
        tools.get(slot)
    }

    /// The subagent that made `call`, if one did, and its task where the call that started it is here.
    pub fn subagent_of(&self, call: &Tool) -> Option<Subagent> {
        let started = self.call(call.parent.as_deref()?);
        let agent = started.filter(|started| started.kind == call::Kind::Agent);
        Some(Subagent {
            task: agent.and_then(|agent| agent.input.text.clone()),
        })
    }

    /// The person denied call `id` (step 2e-2): its row says so, with `note`.
    pub fn denied(&mut self, id: &str, note: &str) -> Option<RowChange> {
        let note = note.to_owned();
        self.update_call(id, |tool| tool.state = ToolState::Denied(note))
    }

    /// Call `id`, one request for which was refused, runs on: opencode asks about each call that a
    /// script makes, under the script's own (ADR 0341). None where nothing was refused, or it ended.
    pub fn goes_on(&mut self, id: &str) -> Option<RowChange> {
        (self.call(id))
            .filter(|tool| matches!(tool.state, ToolState::Denied(_)) && tool.result.is_none())?;
        self.update_call(id, |tool| tool.state = ToolState::Running)
    }

    /// The space's orchestrator allowed call `id` (ADR 0186): its row says `row`, who did.
    pub fn allowed(&mut self, id: &str, row: &str) -> Option<RowChange> {
        let row = row.to_owned();
        self.update_call(id, |tool| tool.allowed = Some(row))
    }

    /// The person approved call `id`, a plan (part 3d), `edited` or not, with
    /// `after` the mode after it: its row says so.
    pub fn approved(
        &mut self,
        id: &str,
        edited: bool,
        after: oso_core::editor::Approval,
    ) -> Option<RowChange> {
        self.update_call(id, |tool| tool.approved = Some((edited, after)))
    }

    /// Call `id` asks to approve a plan of `lines` lines: its row says so, as what it works on (ADR 0353).
    /// None when it said the same already.
    pub fn plan_of(&mut self, id: &str, lines: usize) -> Option<RowChange> {
        self.call(id).filter(|tool| tool.plan != Some(lines))?;
        self.update_call(id, |tool| tool.plan = Some(lines))
    }

    /// The person answered call `id`'s questions as `answered` says: its row keeps them, within
    /// the bounds above.
    pub fn answered(&mut self, id: &str, answered: Vec<Answered>) -> Option<RowChange> {
        let kept = bounded(answered);
        self.update_call(id, |tool| tool.answered = Some(kept))
    }

    /// The person is asked about call `id`, or no more: its row says so, and a folded turn it
    /// is in opens (ADR 0200). None when it said the same already.
    pub fn waits(&mut self, id: &str, waiting: bool) -> Vec<RowChange> {
        let Some(&(row, slot)) = self.calls.get(id) else {
            return Vec::new();
        };
        let Some(Kind::Tools(tools)) = self.rows.get_mut(row).map(|row| &mut row.kind) else {
            return Vec::new();
        };
        let Some(tool) = tools.get_mut(slot).filter(|tool| tool.waiting != waiting) else {
            return Vec::new();
        };
        tool.waiting = waiting;
        let mut changes = vec![RowChange::Changed(row)];
        if waiting && self.rows[row].hidden {
            changes = self.open_turn_of(row);
        }
        changes
    }

    /// The calls `ids` that the rows hold as unfinished, with no result, said again by a stream
    /// taken over, whose process still runs them (ADR 0312, step 7a-2): they run again, in the
    /// turn under way, so that a request for one finds it and its result ends it. Those drawn
    /// before it was taken over were left unfinished, as a stopped session's.
    pub fn run_again(&mut self, ids: &[String]) -> Vec<RowChange> {
        let mut changes = Vec::new();
        for id in ids {
            let Some(&(row, slot)) = self.calls.get(id) else {
                continue;
            };
            let Some(Kind::Tools(tools)) = self.rows.get_mut(row).map(|row| &mut row.kind) else {
                continue;
            };
            let unfinished =
                |tool: &&mut Tool| tool.state == ToolState::Unfinished && tool.result.is_none();
            let Some(tool) = tools.get_mut(slot).filter(unfinished) else {
                continue;
            };
            tool.state = ToolState::Running;
            if !self.turn.contains(id) {
                self.turn.push(id.clone());
            }
            changes.push(RowChange::Changed(row));
        }
        changes
    }

    /// The call `id` of a whole message, which runs and has no result yet: what the person is
    /// asked about when the CLI asks permission for it (ADR 0165, step 2). `None` while its
    /// message streams, once it has a result, or if there is none.
    pub fn waiting_call(&self, id: &str) -> Option<&Tool> {
        let &(row, slot) = self.calls.get(id)?;
        let Kind::Tools(tools) = &self.rows.get(row)?.kind else {
            return None;
        };
        let tool = tools.get(slot)?;
        (tool.state == ToolState::Running && tool.result.is_none()).then_some(tool)
    }
}

/// A call not yet answered, folded.
pub(super) fn new_call(call: Called, input: ToolInput, state: ToolState) -> Tool {
    Tool {
        id: call.id,
        parent: None,
        name: call.name,
        server: call.server,
        kind: call.kind,
        input,
        streamed: 0,
        state,
        result: None,
        progress: None,
        folded: true,
        apart: false,
        plan: None,
        approved: None,
        allowed: None,
        waiting: false,
        answered: None,
        all_images: false,
    }
}

/// `answered` within the bounds the module names: what was asked cut where [`MAX_INPUT`] bytes
/// of it are kept, and each answer at [`MAX_ASKED`], with `…`.
fn bounded(answered: Vec<Answered>) -> Vec<Answered> {
    let mut room = MAX_INPUT;
    let mut keep = |text: &mut String| {
        let kept = capped(text, room).0.len();
        text.truncate(kept);
        room -= kept;
    };
    let mut answered = answered;
    answered.truncate(MAX_QUESTIONS);
    for asked in &mut answered {
        keep(&mut asked.header);
        keep(&mut asked.question);
        asked.options.truncate(MAX_OPTIONS);
        for (label, about) in &mut asked.options {
            keep(label);
            keep(about);
        }
        let (kept, cut) = capped(&asked.answer, MAX_ASKED);
        let kept = kept.len();
        asked.answer.truncate(kept);
        if cut {
            asked.answer.push('…');
        }
    }
    answered
}
