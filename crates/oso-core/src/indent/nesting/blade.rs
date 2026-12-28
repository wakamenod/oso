//! What the directives of a Blade template do to the indentation of its HTML, scripts and styles (ADR
//! 0372, step 3): `super::super::blade` finds them, and here they open a level and close it.
//!
//! Must not depend on: `buffer`; it reads what is open. Each search looks among the innermost
//! `SEARCH` only.
//!
//! - A directive holds its lines as an element does. It is open in what it stands in: a start tag, a
//!   script, or HTML.
//! - What a branch opens and does not close, as the `<a>` of an `@if ($link) <a> @endif`, moves nothing
//!   past its end, and is `loose`: the next end tag of its name closes it and not an element around it.
//! - An end tag in a directive closes no element that was open before the directive: it may not come. It
//!   makes up for one that a branch opens after it, as in `@if ($third) </div><div> @endif`.

use super::{Dialect, Inside, Kind, Language, NAME_BYTES, Name, Nesting, Open, tag_name};
use crate::blade::{Role, ends};

/// How many of the innermost directives, brackets and elements are looked through.
const SEARCH: usize = 64;

/// How many loose elements are kept.
const MOST_LOOSE: usize = 64;

/// The name of an element, with how much was open around the tag of it that a branch left alone.
type Alone = (usize, Name);

/// A directive that a line holds.
#[derive(Clone, Copy, Debug)]
pub(in crate::indent) struct Mark {
    /// Where in the line it does what it does.
    pub(in crate::indent) at: usize,
    /// The indentation of the line it starts on.
    pub(in crate::indent) indent: usize,
    pub(in crate::indent) role: Role,
    /// Its name, whole when it ends something.
    pub(in crate::indent) name: Opener,
}

/// A directive's name, in lowercase, with room for the `end` of the longest kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::indent) struct Opener {
    end: bool,
    name: Name,
}

impl Opener {
    pub(in crate::indent) fn of(name: &[u8]) -> Self {
        let own = crate::blade::own_end(name);
        Self {
            end: own.is_some(),
            name: tag_name(own.unwrap_or(name), true),
        }
    }

    /// Whether it ends the directive `opener`.
    fn closes(self, opener: &Open) -> bool {
        let mut whole = [0; NAME_BYTES + 3];
        whole[..3].copy_from_slice(b"end");
        let own = self.name.as_bytes();
        whole[3..3 + own.len()].copy_from_slice(own);
        let from = if self.end { 0 } else { 3 };
        opener.directive
            && ends(
                &whole[from..3 + own.len()],
                opener.name.as_bytes(),
                NAME_BYTES,
            )
    }

    /// Whether, between a directive and its end, it goes with `opener`.
    fn goes_with(self, opener: &Open) -> bool {
        let of = opener.name.as_bytes();
        opener.directive
            && match self.name.as_bytes() {
                b"case" | b"default" => of == b"switch",
                b"empty" => of == b"forelse",
                _ => of != b"switch",
            }
    }
}

/// What a template's directives left behind and what is still to come of them.
#[derive(Debug, Default)]
pub(super) struct Directives {
    /// Those of the line at hand, in order.
    marks: Vec<Mark>,
    /// How many of them are done.
    done: usize,
    /// The elements a directive left open.
    loose: Vec<Alone>,
    /// The end tags in a directive that closed nothing.
    early: Vec<Alone>,
}

impl Directives {
    /// Forgets the tags left alone past the outermost `depth`.
    fn forget(&mut self, depth: usize) {
        self.loose.retain(|&(at, _)| at <= depth);
        self.early.retain(|&(at, _)| at <= depth);
    }
}

impl Open {
    /// Whether it is an element whose content has started.
    pub(super) fn is_element(&self) -> bool {
        matches!(self.kind, Kind::Tag(_)) && !self.directive
    }

    /// Whether it is code that its closer or end tag ends.
    pub(super) fn is_raw(&self) -> bool {
        self.kind.is_raw() && !self.directive
    }
}

impl<F: Language> Nesting<F> {
    /// Reads a line of a template whose Blade is blanked or crossed out in `bytes`, with the directives it holds.
    pub(in crate::indent) fn read_template(
        &mut self,
        bytes: &[u8],
        indent: usize,
        marks: &mut Vec<Mark>,
    ) {
        std::mem::swap(&mut self.blade.marks, marks);
        self.blade.done = 0;
        self.read(bytes, indent);
        // A line of nothing else has none read.
        self.marks(usize::MAX);
        std::mem::swap(&mut self.blade.marks, marks);
    }

    /// Does what the directives of the line do that are at `at` or before it.
    pub(super) fn marks(&mut self, at: usize) {
        while let Some(&mark) = self.blade.marks.get(self.blade.done)
            && mark.at <= at
        {
            self.blade.done += 1;
            // The text of a `<pre>` or `<textarea>` has no lines of its own to move.
            if self.inside != Inside::Verbatim {
                self.mark(mark);
            }
        }
    }

    fn mark(&mut self, mark: Mark) {
        match mark.role {
            Role::Opens => {
                let kind = self
                    .open
                    .last()
                    .map_or(Kind::Tag(super::Element::Normal), |open| open.kind);
                self.push(kind, mark.indent, mark.name.name);
                if self.deeper == 0
                    && let Some(open) = self.open.last_mut()
                {
                    open.directive = true;
                }
            }
            Role::Middle => {
                if let Some(at) = self.directive(|open| mark.name.goes_with(open)) {
                    self.close_to(at + 1);
                    self.blade.forget(at);
                    self.open[at].cases =
                        mark.name.name.as_bytes() != b"empty" && self.is_switch(at);
                }
            }
            Role::Ends if self.deeper > 0 => self.deeper -= 1,
            Role::Ends => {
                if let Some(at) = self.directive(|open| mark.name.closes(open)) {
                    self.loosen(at);
                    self.close_to(at);
                }
            }
            Role::Plain => {}
        }
    }

    fn is_switch(&self, at: usize) -> bool {
        self.open[at].name.as_bytes() == b"switch"
    }

    /// Where the innermost directive that `is` says is.
    fn directive(&self, is: impl Fn(&Open) -> bool) -> Option<usize> {
        let from = self.open.len().saturating_sub(SEARCH);
        let found = self.open[from..].iter().rposition(is);
        found.map(|at| from + at)
    }

    /// Notes the elements open in the directive at `at`, which is ending.
    fn loosen(&mut self, at: usize) {
        let Directives { loose, early, .. } = &mut self.blade;
        for (depth, _) in loose.iter_mut().chain(early.iter_mut()) {
            *depth = (*depth).min(at);
        }
        let from = at.max(self.open.len().saturating_sub(SEARCH));
        for open in self.open[from..].iter().filter(|open| open.is_element()) {
            if let Some(end) = early.iter().rposition(|&(_, name)| name == open.name) {
                early.remove(end);
            } else if loose.len() < MOST_LOOSE {
                loose.push((at, open.name));
            }
        }
    }

    /// Closes what is open past the outermost `depth`, and the script or style it is in with it.
    fn close_to(&mut self, depth: usize) {
        self.open.truncate(depth);
        if self.dialect != Dialect::Html && !self.open.iter().any(Open::is_raw) {
            self.dialect = Dialect::Html;
            self.inside = Inside::Code;
        }
    }

    /// Whether an end tag of `name` closes a loose element, which it then does.
    pub(super) fn closes_loose(&mut self, name: Name) -> bool {
        let found = self.loose(name);
        if let Some(found) = found {
            self.blade.loose.remove(found);
        }
        found.is_some()
    }

    /// The innermost loose element of `name`, if none of the name was opened after it.
    fn loose(&self, name: Name) -> Option<usize> {
        let loose = &self.blade.loose;
        let found = loose.iter().rposition(|&(_, loose)| loose == name)?;
        let element = self.directive(|open| open.is_element() && open.name == name);
        element
            .is_none_or(|at| at < loose[found].0)
            .then_some(found)
    }

    /// Whether an end tag that would close the element at `at` stands in a directive opened in it. If it does
    /// not, the tags left alone in that element go with it.
    pub(super) fn leaves_directive(&mut self, at: usize) -> bool {
        if !F::BLADE {
            return false;
        }
        let Some(directive) = self.open[at..].iter().rposition(|open| open.directive) else {
            self.blade.forget(at);
            return false;
        };
        if self.blade.early.len() < MOST_LOOSE {
            let name = self.open[at].name;
            self.blade.early.push((at + directive + 1, name));
        }
        true
    }

    /// The column of a line that starts with the directive `name`, if it closes a level: an end, an `@else`.
    pub(in crate::indent) fn directive_column(&self, role: Role, name: Opener) -> Option<usize> {
        let at = match role {
            Role::Ends => self.directive(|open| name.closes(open))?,
            Role::Middle => self.directive(|open| name.goes_with(open))?,
            Role::Opens | Role::Plain => return None,
        };
        let label = self.is_switch(at) && role == Role::Middle;
        let further = if label {
            self.settings.indent_size()
        } else {
            0
        };
        Some(self.open[at].indent.saturating_add(further))
    }

    /// The column of a line that starts with an end tag of the name that `text` starts with, where HTML's
    /// rules have another: in a directive that its element is around, or of a loose element.
    pub(in crate::indent) fn end_tag_column(&self, text: &[u8]) -> Option<usize> {
        let name = tag_name(text, true);
        let element = self.directive(|open| open.is_element() && open.name == name);
        let within = match element {
            Some(at) if self.open[at].is_raw() => false,
            Some(at) => self.open[at..].iter().any(|open| open.directive),
            None => self.open.last().is_some_and(|open| open.directive),
        };
        if !within && self.loose(name).is_none() {
            return None;
        }
        let size = self.settings.indent_size();
        let inside = |open: &Open| {
            open.indent
                .saturating_add(if open.cases { 2 * size } else { size })
        };
        // Where the directive's lines go, whatever a branch of it left open.
        let around = match element {
            _ if within => self.open.iter().rfind(|open| open.directive),
            _ => self.open.last(),
        };
        Some(around.map_or(0, inside))
    }
}
