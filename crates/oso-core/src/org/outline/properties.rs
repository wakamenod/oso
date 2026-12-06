//! The `:VISIBILITY:` properties of a document's headings, for [`super::Outline`]: read only in
//! a heading's own property drawer, right after its line or its planning line, or in the
//! drawer at the top of the document, as Org's `org-at-property-p` reads them.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::ops::Range;

use super::{Element, Outline};

/// Where the line read stands with respect to a property drawer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Before the first heading, past comments only, no blank line: the document's own
    /// property drawer may come.
    #[default]
    Top,
    /// Right after heading `index`'s line, or its planning line once `planned`.
    AfterHeading { index: usize, planned: bool },
    /// In the property drawer of heading `index`, or the document's.
    Drawer(Option<usize>),
    /// Anywhere else: the next heading is what matters.
    Free,
}

/// Reads the lines of a document in order for its `:VISIBILITY:` properties.
#[derive(Debug, Default)]
pub(super) struct Properties {
    state: State,
}

impl Properties {
    /// Takes in the line at `range`, `line` its text, of kind `element`; `outline` holds the
    /// headings before it and this one, if it is a heading.
    pub(super) fn line(
        &mut self,
        outline: &mut Outline,
        range: &Range<usize>,
        element: &Element,
        line: &str,
    ) {
        let trimmed = line.trim_matches([' ', '\t']);
        self.state = match (self.state, element) {
            (_, Element::Heading { .. }) => State::AfterHeading {
                index: outline.headings.len().saturating_sub(1),
                planned: false,
            },
            (State::Top, Element::DrawerBegin) if is_properties(trimmed) => State::Drawer(None),
            (State::Top, Element::Comment) if !trimmed.is_empty() => State::Top,
            (State::AfterHeading { index, .. }, Element::DrawerBegin) if is_properties(trimmed) => {
                State::Drawer(Some(index))
            }
            (
                State::AfterHeading {
                    index,
                    planned: false,
                },
                _,
            ) if is_planning(trimmed) => State::AfterHeading {
                index,
                planned: true,
            },
            (State::Drawer(_), Element::DrawerEnd) => State::Free,
            (State::Drawer(owner), Element::Property) => {
                if let Some(value) = visibility(line) {
                    let value = range.start + value.start..range.start + value.end;
                    match owner.and_then(|index| outline.headings.get_mut(index)) {
                        Some(heading) => heading.visibility = Some(value),
                        None if owner.is_none() => {
                            outline.top_visibility.get_or_insert(range.start);
                        }
                        None => {}
                    }
                }
                State::Drawer(owner)
            }
            (State::Drawer(owner), _) => State::Drawer(owner),
            _ => State::Free,
        };
    }
}

/// Whether a trimmed line opens a property drawer; its case does not count, as in Org.
fn is_properties(trimmed: &str) -> bool {
    trimmed.eq_ignore_ascii_case(":PROPERTIES:")
}

/// Whether a trimmed line is a planning line, as Org's `org-planning-line-re` reads one.
fn is_planning(trimmed: &str) -> bool {
    ["SCHEDULED:", "DEADLINE:", "CLOSED:"]
        .iter()
        .any(|word| trimmed.starts_with(word))
}

/// If `line` is `:VISIBILITY:` with a value, the value's bytes in the line, without the white
/// space around it. The key's case does not count, as in Org.
fn visibility(line: &str) -> Option<Range<usize>> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let key = line.get(indent..indent + ":VISIBILITY:".len())?;
    if !key.eq_ignore_ascii_case(":VISIBILITY:") {
        return None;
    }
    let rest = &line[indent + key.len()..];
    let after = rest.trim_start_matches([' ', '\t']);
    if after.len() == rest.len() {
        // Org wants white space between the key and the value.
        return None;
    }
    let value = after.trim_end_matches([' ', '\t']);
    let start = line.len() - after.len();
    (!value.is_empty()).then_some(start..start + value.len())
}
