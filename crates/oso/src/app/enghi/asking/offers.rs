//! What the task list's prompts offer (ADR 0191, E4): the projects and the contexts to pick
//! from, the task's own first, as enghi.el's `enghi--read-choice` offers them, and the tags a
//! filing's answer names.
//!
//! Must not depend on: the editor or prompts; the host turns these into candidates.

use std::collections::HashMap;

use super::super::api::Id;
use super::{Ask, Asking, NONE, Of};

impl Asking {
    /// The task's project, if it is not among the active ones: it may be done or in Someday.
    pub(super) fn current_project(&self) -> Option<(String, Id)> {
        let Of::Task {
            project: Some(id),
            project_title,
            ..
        } = &self.of
        else {
            return None;
        };
        let active = self.projects.iter().any(|(_, active)| active == id);
        (!active).then(|| (project_title.clone(), *id))
    }

    /// The project's prompt: the task's project first, else none if it may be none, then the
    /// active projects, then none; a name that is none of them makes a project.
    pub(super) fn project_prompt(&mut self, required: bool) -> Ask {
        let current = match &self.of {
            Of::Task { project, .. } => *project,
            Of::Project(_) => None,
        };
        let inactive = self.current_project();
        let all = || inactive.iter().chain(self.projects.iter());
        let first = all().find(|(_, id)| Some(*id) == current);
        let rest = all().filter(|(_, id)| Some(*id) != current);
        self.offered = offer(first, rest, !required);
        Ask::Pick {
            label: if required {
                "Project (required): "
            } else {
                "Project: "
            },
            items: self
                .offered
                .iter()
                .map(|(label, _)| label.clone())
                .collect(),
            notes: Vec::new(),
            takes_input: true,
            history: "enghi-project",
        }
    }

    /// The context's prompt: the task's context first, else none, then the others, then none.
    pub(super) fn context_prompt(&mut self) -> Ask {
        let current = match &self.of {
            Of::Task { context, .. } => *context,
            Of::Project(_) => None,
        };
        let contexts = self.contexts.as_ref().map_or(&[][..], |c| &c.list[..]);
        let named: Vec<(String, Id)> = (contexts.iter())
            .map(|context| (context.name.clone(), context.id))
            .collect();
        let first = named.iter().find(|(_, id)| Some(*id) == current);
        let rest = named.iter().filter(|(_, id)| Some(*id) != current);
        self.offered = offer(first, rest, true);
        Ask::Pick {
            label: "Context: ",
            items: self
                .offered
                .iter()
                .map(|(label, _)| label.clone())
                .collect(),
            notes: Vec::new(),
            takes_input: false,
            history: "enghi-context",
        }
    }

    /// What the candidate `answer` of the pick open stands for: `Some(None)` for none, `None`
    /// if it is none of them.
    pub(super) fn offered(&self, answer: &str) -> Option<Option<(Id, String)>> {
        (self.offered.iter())
            .find(|(label, _)| label == answer)
            .map(|(_, stands)| stands.clone())
    }
}

/// What a pick offers: each candidate's text and what it stands for, `None` for none.
pub(super) type Offered = Vec<(String, Option<(Id, String)>)>;

/// The candidates of a pick: `first`, else none if `none`; then `rest`; then none, if `none` and
/// it is not first. A name is shown trimmed; one that is empty, reads as none or is another's
/// too is shown with its id, so each candidate stands for one thing.
fn offer<'a>(
    first: Option<&'a (String, Id)>,
    rest: impl Iterator<Item = &'a (String, Id)>,
    none: bool,
) -> Offered {
    let named: Vec<&(String, Id)> = first.into_iter().chain(rest).collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (name, _) in &named {
        *seen.entry(name.trim()).or_default() += 1;
    }
    let label = |name: &str, id: Id| {
        let name = name.trim();
        if name.is_empty() || name == NONE || seen.get(name).is_some_and(|&n| n > 1) {
            format!("{name} (#{})", id.get()).trim_start().to_owned()
        } else {
            name.to_owned()
        }
    };
    let mut offered: Offered = Vec::with_capacity(named.len() + 1);
    if first.is_none() && none {
        offered.push((NONE.to_owned(), None));
    }
    for (name, id) in named {
        offered.push((label(name, *id), Some((*id, name.clone()))));
    }
    if first.is_some() && none {
        offered.push((NONE.to_owned(), None));
    }
    offered
}

/// The most tags a filing takes.
const MAX_TAGS: usize = 50;

/// The tags of `answer`, each between commas, trimmed, the empty and repeated ones left out.
pub(super) fn tags_of(answer: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in answer.split(',').map(str::trim) {
        if !tag.is_empty() && !tags.iter().any(|kept| kept == tag) && tags.len() < MAX_TAGS {
            tags.push(tag.to_owned());
        }
    }
    tags
}
