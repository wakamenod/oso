//! The views an agent reads of a page's accessibility tree (ADR 0276, step 2): the whole tree, the
//! elements one acts on, and the outline of headings and landmarks; and the refs that name a
//! DOM node for as long as the page shows the same document.
//!
//! Must not depend on: the app, CEF or the channel; this shapes rows off the UI thread.
//!
//! - A row's role, name and value are already cleaned and cut (`tree`): this only lays them out.
//! - A node keeps its number across every read of its document, whatever the view: [`Refs`]
//!   numbers it the first time a read names it, at most [`MOST_REFS`] numbers, few enough that
//!   a read's copy of them on the UI thread stays quick.
//! - Two elements of one role and name are told apart by what holds them: the nearest named
//!   row, list item, article, region, form, dialog or landmark above them, else the last heading
//!   before them.

use std::collections::HashMap;

use super::frames::Frame;

/// The most nodes one document's reads number; past them a row has no ref.
const MOST_REFS: usize = 20_000;

/// The most characters of what holds an element that its row says, and of a row's first text
/// that names it.
const MOST_CONTEXT: usize = 60;
const MOST_ROW_TEXT: usize = 40;

/// The roles an unnamed holder is named by the first text of; Chromium's `LayoutTableRow` is a
/// row of a table it takes for layout, as one with no header.
const BY_TEXT: &[&str] = &["row", "LayoutTableRow", "listitem", "article"];

/// The roles of the rows whose name is text a holder may be named by.
const TEXTS: &[&str] = &[
    "StaticText",
    "cell",
    "LayoutTableCell",
    "gridcell",
    "rowheader",
    "columnheader",
    "heading",
    "paragraph",
    "term",
];

/// The roles of what one acts on: a link, a field, a button and their kin, as Chromium names
/// them, its own names for a select's and a list box's options among them.
pub(super) const ACTIONABLE: &[&str] = &[
    "link",
    "button",
    "textbox",
    "searchbox",
    "combobox",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "option",
    "listbox",
    "treeitem",
    "MenuListOption",
    "ListBoxOption",
    "DisclosureTriangle",
    "PopUpButton",
];

/// The roles of a page's landmarks, which its outline gives; a `form` or a `region` only if
/// named, as assistive technology takes them.
const LANDMARKS: &[&str] = &[
    "banner",
    "navigation",
    "main",
    "complementary",
    "contentinfo",
    "search",
    "form",
    "region",
];

/// The roles whose name tells which of two alike elements is which.
const HOLDERS: &[&str] = &[
    "row",
    "LayoutTableRow",
    "listitem",
    "article",
    "region",
    "form",
    "dialog",
    "group",
    "tabpanel",
    "navigation",
    "main",
    "complementary",
    "banner",
    "contentinfo",
    "search",
];

/// The role of the row that begins a child frame's rows, which no node of a page has.
pub(super) const FRAME: &str = "frame";

/// One row of a page's tree, as read: cleaned, cut, its reference given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) depth: usize,
    pub(super) role: String,
    pub(super) name: String,
    pub(super) reference: Option<usize>,
    pub(super) properties: Vec<String>,
    pub(super) value: Option<String>,
}

impl Entry {
    /// Its row in the whole tree, indented by its depth.
    pub(super) fn tree_row(&self, most_depth: usize) -> String {
        let mut row = "  ".repeat(self.depth.min(most_depth));
        row.push_str(&self.line());
        row
    }

    /// `- role "name" [ref=n] properties value="…"`.
    pub(super) fn line(&self) -> String {
        let mut row = format!("- {}", self.role);
        if !self.name.is_empty() {
            row.push_str(&format!(" {:?}", self.name));
        }
        if let Some(reference) = self.reference {
            row.push_str(&format!(" [ref={reference}]"));
        }
        for property in &self.properties {
            row.push(' ');
            row.push_str(property);
        }
        if let Some(value) = self.value.as_ref().filter(|value| !value.is_empty()) {
            row.push_str(&format!(" value={value:?}"));
        }
        row
    }

    /// A heading's level, from its `level=n` property.
    pub(super) fn level(&self) -> Option<usize> {
        self.properties
            .iter()
            .find_map(|property| property.strip_prefix("level=")?.parse().ok())
    }
}

/// The rows of `entries` one acts on, each with a reference, flat; those of one role and name
/// say what holds them.
pub(super) fn elements(entries: &[Entry]) -> Vec<String> {
    (named_elements(entries).into_iter())
        .map(|(_, row)| row)
        .collect()
}

/// [`elements`]' rows, each with its element's name, which `find` matches.
pub(super) fn named_elements(entries: &[Entry]) -> Vec<(&str, String)> {
    let mut holders: Vec<Holder> = Vec::new();
    let mut heading: Option<String> = None;
    let mut found: Vec<(&Entry, Option<String>)> = Vec::new();
    for entry in entries {
        while holders
            .last()
            .is_some_and(|holder| holder.depth >= entry.depth)
        {
            holders.pop();
        }
        let actionable = ACTIONABLE.contains(&entry.role.as_str());
        if actionable && entry.reference.is_some() {
            let held = (holders.iter().rev())
                .find_map(Holder::label)
                .or_else(|| heading.clone());
            found.push((entry, held));
        }
        // An unnamed row or list item is named by its first text, never one inside a field.
        let in_field = actionable || holders.last().is_some_and(|holder| holder.in_field);
        if !in_field && TEXTS.contains(&entry.role.as_str()) && !entry.name.is_empty() {
            let unnamed = (holders.iter_mut().rev()).find(|holder| holder.named_by_text);
            if let Some(holder) = unnamed.filter(|holder| holder.text.is_none()) {
                holder.text = Some(cut(&entry.name, MOST_ROW_TEXT));
            }
        }
        if entry.role == "heading" && !entry.name.is_empty() {
            heading = Some(format!("heading {:?}", cut(&entry.name, MOST_CONTEXT)));
        }
        let holds = HOLDERS.contains(&entry.role.as_str());
        holders.push(Holder {
            depth: entry.depth,
            // A layout table's row is a row to the agent.
            role: holds.then(|| entry.role.replace("LayoutTableRow", "row")),
            name: (holds && !entry.name.is_empty()).then(|| cut(&entry.name, MOST_CONTEXT)),
            named_by_text: entry.name.is_empty() && BY_TEXT.contains(&entry.role.as_str()),
            text: None,
            in_field,
        });
    }
    let mut seen: HashMap<(&str, &str), usize> = HashMap::new();
    for (entry, _) in &found {
        *seen.entry((&entry.role, &entry.name)).or_default() += 1;
    }
    found
        .iter()
        .map(|(entry, held)| {
            let mut row = entry.line();
            let alike = seen.get(&(entry.role.as_str(), entry.name.as_str())) > Some(&1);
            if let Some(held) = held.as_ref().filter(|_| alike) {
                row.push_str(&format!(" (in {held})"));
            }
            (entry.name.as_str(), row)
        })
        .collect()
}

/// A row above an element, as [`elements`] walks them.
struct Holder {
    depth: usize,
    /// Its role, if it is one whose name tells two elements apart, and that name.
    role: Option<String>,
    name: Option<String>,
    /// It is an unnamed row or list item, and the first text in it, once found.
    named_by_text: bool,
    text: Option<String>,
    /// It is, or is in, a field or another element one acts on.
    in_field: bool,
}

impl Holder {
    /// What it says of an element in it: its role and its name, or its first text.
    fn label(&self) -> Option<String> {
        let role = self.role.as_ref()?;
        let name = self.name.as_ref().or(self.text.as_ref())?;
        Some(format!("{role} {name:?}"))
    }
}

/// The headings of `entries`, indented by their level, and their landmarks.
pub(super) fn outline(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| {
            if entry.role == FRAME {
                return Some(entry.line());
            }
            if entry.role == "heading" {
                let level = entry.level().unwrap_or(1).clamp(1, 6);
                return Some(format!("{}{}", "  ".repeat(level - 1), entry.line()));
            }
            let named = !entry.name.is_empty() || !matches!(entry.role.as_str(), "form" | "region");
            (LANDMARKS.contains(&entry.role.as_str()) && named).then(|| entry.line())
        })
        .collect()
}

/// `text` cut at `most` characters.
fn cut(text: &str, most: usize) -> String {
    let mut out: String = text.chars().take(most).collect();
    if text.chars().count() > most {
        out.push('…');
    }
    out
}

/// The refs of one document: for the reference `base + n`, the backend id of its DOM node at
/// `n - 1`. A page's documents never share a number: each numbers on from the one before, so
/// that a ref of a document gone names no node of the next.
#[derive(Debug, Default, Clone)]
pub struct Refs {
    base: usize,
    pub(super) nodes: Vec<i64>,
    /// The frame each node is in, by its place in `frames` from 1; 0 for the page's own document.
    held: Vec<usize>,
    index: HashMap<(usize, i64), usize>,
    /// The child frames whose nodes were numbered, each with its document, and the one being
    /// read, as `held` gives it.
    frames: Vec<Frame>,
    reading: usize,
}

impl Refs {
    /// The refs of the document after the one `before` numbered.
    pub(super) fn after(before: &Self) -> Self {
        Self {
            base: before.base + before.nodes.len(),
            ..Self::default()
        }
    }

    /// The backend id of the node `reference` names; `Err(true)` if it is a number of a
    /// document before, `Err(false)` if no read has given it.
    pub(super) fn node(&self, reference: usize) -> Result<i64, bool> {
        match reference.checked_sub(self.base + 1) {
            None => Err(true),
            Some(at) => self.nodes.get(at).copied().ok_or(false),
        }
    }

    /// The nodes numbered from now on are the child frame `frame`'s, or with none the page's own
    /// document's.
    pub(super) fn enter(&mut self, frame: Option<&Frame>) {
        self.reading = frame.map_or(0, |frame| {
            let known = self.frames.iter().position(|held| held == frame);
            known.unwrap_or_else(|| {
                self.frames.push(frame.clone());
                self.frames.len() - 1
            }) + 1
        });
    }

    /// The child frame the node `reference` names is in; none for the page's own document.
    pub(super) fn frame(&self, reference: usize) -> Option<&Frame> {
        let at = *self.held.get(reference.checked_sub(self.base + 1)?)?;
        self.frames.get(at.checked_sub(1)?)
    }

    /// The reference of the DOM node `backend`: the one it had, or the next, while fewer than
    /// [`MOST_REFS`] are numbered.
    pub(super) fn number(&mut self, backend: i64) -> Option<usize> {
        if let Some(&reference) = self.index.get(&(self.reading, backend)) {
            return Some(reference);
        }
        if self.nodes.len() >= MOST_REFS {
            return None;
        }
        self.nodes.push(backend);
        self.held.push(self.reading);
        let reference = self.base + self.nodes.len();
        self.index.insert((self.reading, backend), reference);
        Some(reference)
    }
}

#[cfg(test)]
mod tests {
    use super::super::frames::Frame;
    use super::{Entry, Refs, elements, outline};

    fn entry(depth: usize, role: &str, name: &str, reference: Option<usize>) -> Entry {
        Entry {
            depth,
            role: role.into(),
            name: name.into(),
            reference,
            properties: Vec::new(),
            value: None,
        }
    }

    #[test]
    fn a_ref_keeps_the_frame_its_node_is_in() {
        let frame = |loader: &str| Frame {
            id: "F1".into(),
            loader: loader.into(),
            host: "a.test".into(),
            target: None,
            depth: 1,
        };
        let (first, moved) = (frame("x"), frame("y"));
        let mut refs = Refs::default();
        refs.enter(None);
        assert_eq!(refs.number(7), Some(1));
        refs.enter(Some(&first));
        assert_eq!(refs.number(7), Some(2), "another frame's node");
        refs.enter(None);
        assert_eq!(refs.number(7), Some(1));
        refs.enter(Some(&first));
        assert_eq!(refs.number(7), Some(2));
        refs.enter(Some(&moved));
        assert_eq!(refs.number(7), Some(3), "the frame's next document's");
        assert_eq!((refs.frame(1), refs.frame(2)), (None, Some(&first)));
        assert_eq!(refs.frame(3), Some(&moved));
        assert_eq!(refs.frame(4), None);
        let next = Refs::after(&refs);
        assert_eq!(next.frame(2), None);
    }

    #[test]
    fn an_unnamed_row_is_told_by_its_first_text_never_a_field_s() {
        let entries = [
            entry(0, "table", "", None),
            entry(1, "row", "", None),
            entry(2, "cell", "", None),
            entry(3, "textbox", "Card", Some(1)),
            entry(4, "StaticText", "4111 1111 1111 1111", None),
            entry(
                2,
                "cell",
                "Alice, who has a name far longer than any row should say",
                None,
            ),
            entry(3, "button", "Edit", Some(2)),
            entry(1, "row", "", None),
            entry(2, "button", "Edit", Some(3)),
        ];
        let rows = elements(&entries);
        assert_eq!(
            rows[1],
            "- button \"Edit\" [ref=2] (in row \"Alice, who has a name far longer than an…\")"
        );
        assert_eq!(rows[2], "- button \"Edit\" [ref=3]");
        assert!(rows.iter().all(|row| !row.contains("4111")), "{rows:?}");
    }

    #[test]
    fn a_layout_table_s_rows_are_told_by_their_first_cell() {
        let entries = [
            entry(0, "LayoutTable", "", None),
            entry(1, "LayoutTableRow", "", None),
            entry(2, "LayoutTableCell", "User 1", None),
            entry(2, "LayoutTableCell", "Edit", None),
            entry(3, "button", "Edit", Some(1)),
            entry(1, "LayoutTableRow", "", None),
            entry(2, "LayoutTableCell", "User 2", None),
            entry(2, "LayoutTableCell", "Edit", None),
            entry(3, "button", "Edit", Some(2)),
        ];
        assert_eq!(
            elements(&entries),
            [
                "- button \"Edit\" [ref=1] (in row \"User 1\")",
                "- button \"Edit\" [ref=2] (in row \"User 2\")",
            ]
        );
    }

    #[test]
    fn elements_are_what_one_acts_on_and_alike_ones_say_what_holds_them() {
        let mut level = entry(1, "heading", "Users", Some(2));
        level.properties.push("level=2".into());
        let entries = [
            entry(0, "RootWebArea", "Page", Some(1)),
            level,
            entry(1, "row", "Alice 3", None),
            entry(2, "button", "Edit", Some(3)),
            entry(1, "row", "Bob 5", None),
            entry(2, "button", "Edit", Some(4)),
            entry(1, "StaticText", "Hello", Some(5)),
            entry(1, "link", "Docs", Some(6)),
            entry(1, "link", "No ref", None),
        ];
        assert_eq!(
            elements(&entries),
            [
                "- button \"Edit\" [ref=3] (in row \"Alice 3\")",
                "- button \"Edit\" [ref=4] (in row \"Bob 5\")",
                "- link \"Docs\" [ref=6]",
            ]
        );
    }

    #[test]
    fn alike_elements_with_no_named_holder_say_the_heading_before_them() {
        let entries = [
            entry(0, "heading", "Plans", Some(1)),
            entry(0, "button", "Buy", Some(2)),
            entry(0, "heading", "Extras", Some(3)),
            entry(0, "button", "Buy", Some(4)),
        ];
        assert_eq!(
            elements(&entries),
            [
                "- button \"Buy\" [ref=2] (in heading \"Plans\")",
                "- button \"Buy\" [ref=4] (in heading \"Extras\")",
            ]
        );
    }

    #[test]
    fn the_outline_is_headings_by_level_and_landmarks() {
        let mut h1 = entry(2, "heading", "Title", Some(2));
        h1.properties.push("level=1".into());
        let mut h3 = entry(3, "heading", "Part", Some(4));
        h3.properties.push("level=3".into());
        let entries = [
            entry(0, "RootWebArea", "Page", Some(1)),
            entry(1, "navigation", "Site", Some(5)),
            entry(1, "form", "", Some(6)),
            entry(1, "main", "", Some(3)),
            h1,
            h3,
            entry(3, "paragraph", "Text", Some(7)),
        ];
        assert_eq!(
            outline(&entries),
            [
                "- navigation \"Site\" [ref=5]",
                "- main [ref=3]",
                "- heading \"Title\" [ref=2] level=1",
                "    - heading \"Part\" [ref=4] level=3",
            ]
        );
    }

    #[test]
    fn a_node_keeps_its_number_for_the_document() {
        let mut refs = Refs::default();
        assert_eq!((refs.number(101), refs.number(105)), (Some(1), Some(2)));
        assert_eq!(refs.number(105), Some(2));
        assert_eq!(refs.number(107), Some(3));
        assert_eq!(refs.number(101), Some(1));
        assert_eq!(refs.number(107), Some(3));
        assert_eq!(refs.nodes, [101, 105, 107]);
        assert_eq!(refs.node(2), Ok(105));
        assert_eq!(refs.node(4), Err(false));
    }

    #[test]
    fn a_ref_of_a_document_before_names_no_node_of_the_next() {
        let mut before = Refs::default();
        for backend in [101, 102, 103] {
            before.number(backend);
        }
        // The next document's nodes, even the same backend ids, number from 4.
        let mut next = Refs::after(&before);
        assert_eq!((next.number(201), next.number(101)), (Some(4), Some(5)));
        for stale in 1..=3 {
            assert_eq!(next.node(stale), Err(true), "{stale}");
        }
        assert_eq!(next.node(5), Ok(101));
        assert_eq!(next.node(0), Err(true));
    }
}
