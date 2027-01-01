//! The rules of the web's languages, as the callers of `indent` name them: CSS, SCSS, JSON, HTML, PHP, Blade, Vue, XML,
//! JavaScript and TypeScript.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::blade::Blade;
use super::php::Php;
use super::xml::Xml;
use super::{Answer, Budget, Line, Settings, braces, nesting, pass};
use crate::rope::Rope;

/// The answers of CSS's rules for `lines`, as [`rust`](super::rust) (ADR 0164): one level past the line of
/// the bracket open at the line's start, and a closer back to it.
pub fn css(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Css>>(rope, settings, lines, budget)
}

/// The answers of SCSS's rules for `lines`, as [`css`] (ADR 0386): a value over several lines goes one level in from the
/// line it starts on, and the lines of a list of selectors stand together.
pub fn scss(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<braces::Rules<braces::Scss>>(rope, settings, lines, budget)
}

/// The answers of JSON's rules for `lines`, as [`css`], comments allowed.
pub fn json(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Json>>(rope, settings, lines, budget)
}

/// The answers of HTML's rules for `lines`, as [`rust`](super::rust) (ADR 0164): one level past the line
/// of the element open at the line's start, and an end tag back to it; a `<script>`'s text by
/// [`javascript`]'s rules and a `<style>`'s by [`css`]'s, one level in from their tag's line.
pub fn html(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Html>>(rope, settings, lines, budget)
}

/// The answers of PHP's rules for `lines`, as [`rust`](super::rust) (ADR 0366), by PSR-12 and its successor PER: the
/// code of a `<?php` from its line's column on; the HTML around it keeps its indentation.
pub fn php(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<Php>(rope, settings, lines, budget)
}

/// The answers of a Blade template's rules for `lines`, as [`html`] (ADR 0372): one level for what a directive
/// holds, and [`php`]'s rules in what is PHP.
pub fn blade(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<Blade>(rope, settings, lines, budget)
}

/// The answers of a Vue component's rules for `lines`, as [`html`] (ADR 0367): its scripts and styles
/// start at their tag's column, and a directive's value and a `{{ }}` go by [`typescript`]'s rules.
pub fn vue(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::Vue>>(rope, settings, lines, budget)
}

/// The answers of XML's rules for `lines`, as [`html`] (ADR 0362): an attribute's line lined up with
/// the first one on its tag's line, and a line of text kept, as its blanks may be data.
pub fn xml(rope: &Rope, settings: Settings, lines: &[Line], budget: &mut Budget) -> Vec<Answer> {
    pass::answers::<Xml>(rope, settings, lines, budget)
}

/// The answers of JavaScript's rules for `lines`, JSX among it, as [`rust`](super::rust) (ADR 0164): by
/// the bracket or element open at the line's start, one level more for a line that goes on
/// with a statement, and a `switch`'s labels as Prettier writes them.
pub fn javascript(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::JavaScript>>(rope, settings, lines, budget)
}

/// The answers of TypeScript's rules for `lines`, as [`javascript`] with no JSX.
pub fn typescript(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<nesting::Nesting<nesting::TypeScript>>(rope, settings, lines, budget)
}
