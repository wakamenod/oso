//! Who asks an open prompt when it is not the person (ADR 0315): the words its float's chip
//! shows on its top edge, such as `Agent worker-3` or `Page example.com`, and its label without
//! the words that named the asker, which the float shows in their place. Where the chip has no
//! room, the label keeps those words. Its layout decides which, once, and what is drawn follows
//! it. The label itself, as `get-state`, `screen` and the agent channel give it, keeps them. A
//! label may say which of its words are sites: each shows whole, or `…` in its place.
//!
//! Must not depend on: the host, the control socket or the agent channel.

use std::ops::Range;

use super::Editor;
use super::agent::AGENT_LABEL;
use crate::frame::CellRect;
use crate::minibuffer::{Prompt, PromptId, PromptLayout, cells_of};

/// What goes before a source on its chip.
const MARK: &str = "◆ ";

/// What an agent's chip says with no name, and starts with before one.
pub(super) const AGENT: &str = "Agent";

/// The columns a chip keeps from its float's corners.
const CORNER: usize = 2;

/// The askers of the open prompts that have one.
#[derive(Debug, Default)]
pub(super) struct Sources(Vec<(PromptId, Source)>);

#[derive(Debug)]
struct Source {
    /// What the chip says.
    chip: Box<str>,
    /// The words in the label that name the asker, which the chip stands for.
    says: Box<str>,
    /// Where the label says a site, in order.
    sites: Vec<Range<usize>>,
    /// How its float shows it, as it was last laid out.
    shown: Shown,
}

/// How a float shows a prompt that has an asker.
#[derive(Debug)]
pub(super) struct Shown {
    /// Its label, as drawn.
    label: Box<str>,
    /// Its chip's cells on the top edge, and how much of the chip's words is on them.
    chip: Option<(CellRect, usize)>,
    /// Whether each site in its label shows whole.
    sites: bool,
}

/// The cells `chip` takes at the right of the top edge of `layout`'s float, if it has room
/// there: a row of padding along the edge, room above it in the float's anchor for the half of
/// the chip past the edge, or the frame's top row, and columns for all of it.
pub(super) fn chip_cells(layout: &PromptLayout, chip: &str) -> Option<CellRect> {
    let outer = layout.regions.outer;
    let above = outer.row == 0 || outer.row > layout.anchor.row;
    let columns = cells_of(MARK) + cells_of(chip);
    let room = outer.columns.saturating_sub(2 * CORNER);
    (above && layout.regions.inner.row > outer.row && columns + 2 <= room).then(|| CellRect {
        row: outer.row,
        column: outer.column + outer.columns - CORNER - columns,
        rows: 1,
        columns,
    })
}

/// `label` without the first `says` in it, and where `sites` are then; those in `says` go.
fn without(label: &str, says: &str, sites: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let Some(at) = label.find(says).filter(|_| !says.is_empty()) else {
        return (label.to_owned(), sites.to_vec());
    };
    let end = at + says.len();
    let kept = (sites.iter())
        .filter(|site| site.end <= at || site.start >= end)
        .map(|site| {
            let gone = if site.start >= end { says.len() } else { 0 };
            site.start - gone..site.end - gone
        })
        .collect();
    ([&label[..at], &label[end..]].concat(), kept)
}

/// Places `label` with `place`, `…` in the place of each of `sites` that would not show whole,
/// as a part of one could read as another site. Returns also the label as shown, and whether
/// every site shows.
fn with_whole_sites(
    mut label: String,
    sites: &[Range<usize>],
    place: &impl Fn(&str) -> PromptLayout,
) -> (PromptLayout, Box<str>, bool) {
    let layout = place(&label);
    let end = (layout.label.last())
        .filter(|_| layout.label_cells.rows > 0 && layout.label_cells.columns > 0)
        .map_or(0, |row| row.end);
    // One the label's own `…` follows at once would read as cut.
    let whole = |site: &&Range<usize>| site.end < end + usize::from(!layout.label_cut);
    if sites.iter().all(|site| whole(&site)) {
        return (layout, label.into(), true);
    }
    for site in sites.iter().rev().filter(|site| !whole(site)) {
        label.replace_range(site.clone(), "…");
    }
    (place(&label), label.into(), false)
}

impl Editor {
    /// Says that prompt `id`, if it is open, is asked by `chip`, such as `Page example.com`, and
    /// that `says`, the first such words in its label, named the asker there: its float shows the
    /// chip on its top edge, and the label without them; or, where the chip has no room, the
    /// label with them (ADR 0315).
    pub fn set_prompt_source(&mut self, id: PromptId, chip: &str, says: &str) {
        let Some(prompt) = self.asked().find(|prompt| prompt.id == id) else {
            return;
        };
        // Until it is laid out, as it is at once if it is innermost.
        let shown = Shown {
            label: without(&prompt.label, says, &[]).0.into(),
            chip: None,
            sites: true,
        };
        let open: Vec<PromptId> = self.asked().map(|prompt| prompt.id).collect();
        self.sources
            .0
            .retain(|(at, _)| *at != id && open.contains(at));
        let source = Source {
            chip: chip.into(),
            says: says.into(),
            sites: Vec::new(),
            shown,
        };
        self.sources.0.push((id, source));
        self.relayout_if_innermost(id);
    }

    /// Makes `label` that of prompt `id`, if it is open, with its depth as the label it opened with
    /// has: for what the host finds of the prompt's subject only once it is open.
    pub fn set_prompt_label(&mut self, id: PromptId, label: &str) {
        let Some(at) = self.prompts.iter().position(|prompt| prompt.id == id) else {
            return;
        };
        let prompt = &mut self.prompts[at];
        prompt.label = super::agent::prompt_label(label.to_owned(), prompt.kind, false, at + 1);
        self.relayout_prompt();
    }

    /// Says where the label of prompt `id`, whose asker [`Editor::set_prompt_source`] named, says
    /// a site: `sites`, ranges of [`Prompt::label`], in order. Each shows whole, or `…` in its
    /// place, never a part, which could read as another site.
    pub fn set_prompt_sites(&mut self, id: PromptId, sites: &[Range<usize>]) {
        let Some(prompt) = self.asked().find(|prompt| prompt.id == id) else {
            return;
        };
        let sites = (sites.iter())
            .filter(|site| prompt.label.get((*site).clone()).is_some())
            .cloned()
            .collect();
        if let Some((_, source)) = self.sources.0.iter_mut().find(|(at, _)| *at == id) {
            source.sites = sites;
        }
        self.relayout_if_innermost(id);
    }

    /// Whether prompt `id`'s float shows whole every site [`Editor::set_prompt_sites`] gave,
    /// as it is laid out now: in its label, or on the chip that stands for those words.
    pub fn prompt_sites_shown(&self, id: PromptId) -> bool {
        self.source(id).is_none_or(|source| source.shown.sites)
    }

    /// The chip that names who asks the innermost prompt, if its float has room for it: its
    /// cells on the top edge, its mark and its words.
    pub fn prompt_source_chip(&self) -> Option<(CellRect, [&str; 2])> {
        let source = self.source(self.prompts.last()?.id)?;
        let (cells, words) = source.shown.chip?;
        Some((cells, [MARK, source.chip.get(..words)?]))
    }

    fn relayout_if_innermost(&mut self, id: PromptId) {
        if self.prompts.last().is_some_and(|prompt| prompt.id == id) {
            self.relayout_prompt();
        }
    }

    /// Where `prompt`, the innermost, goes as `place` puts a label, and, for one that has an
    /// asker, how it shows: with the chip where that has room, an agent's without its name
    /// before not at all, and else with the asker in its label.
    pub(super) fn place_with_source(
        &self,
        prompt: &Prompt,
        place: impl Fn(&str) -> PromptLayout,
    ) -> (PromptLayout, Option<Shown>) {
        let Some(source) = self.source(prompt.id) else {
            return (place(&prompt.label), None);
        };
        let (label, sites) = without(&prompt.label, &source.says, &source.sites);
        let (layout, label, sites) = with_whole_sites(label, &sites, &place);
        let all = source.chip.len();
        let least = if prompt.from_agent {
            AGENT.len().min(all)
        } else {
            all
        };
        let chip = [all, least].into_iter().find_map(|words| {
            let cells = chip_cells(&layout, source.chip.get(..words)?)?;
            Some((cells, words))
        });
        if chip.is_some() {
            return (layout, Some(Shown { label, chip, sites }));
        }
        let (layout, label, sites) = with_whole_sites(prompt.label.clone(), &source.sites, &place);
        (layout, Some(Shown { label, chip, sites }))
    }

    /// Keeps how the innermost prompt shows, as [`Self::place_with_source`] found it.
    pub(super) fn note_shown(
        &mut self,
        layout: PromptLayout,
        shown: Option<Shown>,
    ) -> PromptLayout {
        let id = self.prompts.last().map(|prompt| prompt.id);
        if let Some(shown) = shown
            && let Some((_, source)) = self.sources.0.iter_mut().find(|(at, _)| Some(*at) == id)
        {
            source.shown = shown;
        }
        layout
    }

    /// Marks the prompts the agent channel caused that have no asker yet as the agent's: `Agent`,
    /// their label without [`AGENT_LABEL`] (ADR 0315).
    pub(super) fn note_agent_sources(&mut self) {
        let new: Vec<PromptId> = (self.asked())
            .filter(|prompt| prompt.from_agent && self.prompt_source(prompt.id).is_none())
            .map(|prompt| prompt.id)
            .collect();
        for id in new {
            self.set_prompt_source(id, AGENT, AGENT_LABEL);
        }
    }

    /// Names the agent that asks prompt `id`, one the agent channel caused: its chip says
    /// `Agent` and `name`, such as a hosted session's (ADR 0315).
    pub fn name_prompt_agent(&mut self, id: PromptId, name: &str) {
        if self
            .asked()
            .any(|prompt| prompt.id == id && prompt.from_agent)
        {
            self.set_prompt_source(id, &format!("{AGENT} {name}"), AGENT_LABEL);
        }
    }

    /// The agent's question `id` opened or went back to wait, its label's depth changed with
    /// it: what its float shows follows, its asker kept.
    pub(super) fn note_agent_source_label(&mut self, id: PromptId) {
        let chip = self.prompt_source(id).unwrap_or(AGENT).to_owned();
        self.set_prompt_source(id, &chip, AGENT_LABEL);
    }

    /// The open prompts, and the agent's questions that wait for the person.
    fn asked(&self) -> impl Iterator<Item = &Prompt> {
        self.prompts.iter().chain(&self.waiting.0)
    }

    /// Who asks prompt `id`, if it is open or waits and is not the person's own: what its float's
    /// chip says where it has room.
    pub fn prompt_source(&self, id: PromptId) -> Option<&str> {
        self.source(id).map(|source| &*source.chip)
    }

    /// What `prompt`'s float shows as its label: without the words that named its asker while
    /// its chip shows, and with them where that has no room (ADR 0315).
    pub fn shown_label<'a>(&'a self, prompt: &'a Prompt) -> &'a str {
        self.source(prompt.id)
            .map_or(prompt.label(), |source| &source.shown.label)
    }

    fn source(&self, id: PromptId) -> Option<&Source> {
        let open = self.asked().any(|prompt| prompt.id == id);
        (self.sources.0.iter())
            .find(|(at, _)| *at == id && open)
            .map(|(_, source)| source)
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;
    use crate::frame::FrameSize;
    use crate::minibuffer::Kind;

    fn sized(rows: usize, columns: usize) -> Editor {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows, columns });
        editor
    }

    /// The label the innermost prompt's float shows, as far as its rows go.
    fn drawn(editor: &Editor) -> &str {
        let layout = editor.prompt_layout().unwrap();
        let label = editor.shown_label(editor.prompt().unwrap());
        let end = layout.label.last().map_or(0, |row| row.end);
        &label[..end]
    }

    /// The host may say later what the prompt is about; a prompt closed since is left alone.
    #[test]
    fn a_label_changes_while_its_prompt_is_open() {
        let mut editor = sized(42, 120);
        let text = Kind::Text { history: None };
        let id = editor.open_prompt("Device: ".to_owned(), text).unwrap();
        editor.set_prompt_label(id, "Device (now Pixel 8): ");
        assert_eq!(editor.prompt().unwrap().label(), "Device (now Pixel 8): ");
        assert_eq!(drawn(&editor), "Device (now Pixel 8): ");
        editor.quit();
        editor.set_prompt_label(id, "Device: ");
        assert!(editor.prompt().is_none());
    }

    #[test]
    fn a_site_in_a_label_shows_whole_or_not_at_all() {
        let host = format!("bank.example.{}.test", "a".repeat(100));
        let mut editor = sized(42, 120);
        let text = Kind::Text { history: None };
        let label = format!("Password for {host}: ");
        let id = editor.open_prompt(label, text).unwrap();
        editor.set_prompt_source(id, "Page x.test", "");
        editor.set_prompt_sites(id, std::slice::from_ref(&(13..13 + host.len())));
        assert!(editor.prompt_sites_shown(id));
        assert!(drawn(&editor).contains(&host));
        // Three rows of a narrow float do not hold it.
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 40,
        });
        assert!(!editor.prompt_sites_shown(id));
        assert_eq!(drawn(&editor), "Password for …: ");
        assert!(editor.prompt().unwrap().label().contains(&host));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 120,
        });
        assert!(editor.prompt_sites_shown(id));
        assert!(drawn(&editor).contains(&host));
    }

    /// The label's message is cut, and the sites before it are not.
    #[test]
    fn a_long_message_takes_no_room_from_the_sites_before_it() {
        let mut editor = sized(8, 48);
        let says = "An embedded page at ads.example on bank.example says: ";
        let question = format!("{says}{}", "word ".repeat(60));
        let id = editor.ask(question, "save-buffer").unwrap();
        editor.set_prompt_source(id, "Page ads.example in bank.example", says);
        editor.set_prompt_sites(id, &[20..31, 35..47]);
        assert_eq!(editor.prompt_source_chip(), None, "no row above the label");
        assert!(editor.prompt_sites_shown(id));
        assert!(drawn(&editor).starts_with(says));
        assert!(editor.prompt_layout().unwrap().label_cut);
    }

    /// Where an agent's name has no room its chip says only `Agent`, so that its question keeps
    /// the rows it was measured for; its label says it only where no chip shows.
    #[test]
    fn an_agent_s_chip_gives_up_its_name_before_its_label_takes_it_back() {
        let mut editor = sized(42, 120);
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        editor.name_prompt_agent(id, &"n".repeat(50));
        editor.open_waiting_prompt().unwrap();
        let words = |editor: &Editor| {
            let chip = editor.prompt_source_chip();
            chip.map(|(_, [_, words])| words.len())
        };
        assert_eq!(words(&editor), Some(56));
        assert!(drawn(&editor).starts_with("Save over"));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 48,
        });
        assert_eq!(words(&editor), Some(5));
        assert!(drawn(&editor).starts_with("Save over"));
        editor.set_frame_size(FrameSize {
            rows: 8,
            columns: 48,
        });
        assert_eq!(words(&editor), None);
        assert!(drawn(&editor).starts_with("Agent: Save over"));
    }

    #[test]
    fn an_agent_s_question_names_its_asker_on_the_chip_and_keeps_its_label() {
        let mut editor = Editor::default();
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        let prompt = editor.prompt().unwrap();
        assert!(
            prompt.label().starts_with("Agent: Save over"),
            "{}",
            prompt.label()
        );
        assert_eq!(editor.prompt_source(id), Some("Agent"));
        assert!(editor.shown_label(prompt).starts_with("Save over"));
    }

    #[test]
    fn an_agent_s_chip_takes_its_name_and_a_person_s_prompt_none() {
        let mut editor = Editor::default();
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        // Named as it waits, it keeps its name as it opens.
        editor.name_prompt_agent(id, "worker-3");
        assert_eq!(editor.prompt_source(id), Some("Agent worker-3"));
        editor.open_waiting_prompt().unwrap();
        assert_eq!(editor.prompt_source(id), Some("Agent worker-3"));
        assert!(
            editor
                .shown_label(editor.prompt().unwrap())
                .starts_with("Save over")
        );
        let own = editor.ask("Revert notes.md?", "save-buffer").unwrap();
        editor.name_prompt_agent(own, "worker-3");
        assert_eq!(editor.prompt_source(own), None);
    }

    #[test]
    fn a_page_s_question_shows_its_host_on_the_chip() {
        let mut editor = Editor::default();
        let id = editor
            .ask("Page bank.example says: Leave?", "save-buffer")
            .unwrap();
        editor.set_prompt_source(id, "Page bank.example", "Page bank.example says: ");
        let prompt = editor.prompt().unwrap();
        assert_eq!(editor.prompt_source(id), Some("Page bank.example"));
        assert!(editor.shown_label(prompt).starts_with("Leave?"));
        assert!(prompt.label().starts_with("Page bank.example says: "));
    }

    #[test]
    fn a_person_s_own_prompt_has_no_asker() {
        let mut editor = Editor::default();
        let id = editor.ask("Revert notes.md?", "save-buffer").unwrap();
        assert_eq!(editor.prompt_source(id), None);
        let prompt = editor.prompt().unwrap();
        assert_eq!(editor.shown_label(prompt), prompt.label());
    }
}
