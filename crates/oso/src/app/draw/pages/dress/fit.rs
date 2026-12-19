//! The selected page's chip, fitted to its room (ADR 0313, "The selected page's chip, narrowed,
//! as amended"): its parts in the order it shows them, and the order they give way in, each
//! whole, the security last.
//!
//! Must not depend on: the browser, CEF or the window layer; it only reads a status.
//!
//! The site is whole, or `…` in its place says that it is missing: a part of it could be another
//! site's name.
//!
//! A mark that blinks off is fitted as if it were lit and leaves blanks as wide, so that the
//! chip neither moves nor changes what it says as it blinks.

use oso_core::editor::{SessionMarks, Status};
use oso_core::minibuffer::{CUT, cells_of, cut_to};
use oso_render::Face;

use super::super::super::tiled::modeline::agent_face;

/// The blanks between two parts.
const GAP: &str = "  ";

/// What is left of an agent's question that waits as its mark gives way, after the whole.
const ASKS: [&str; 2] = ["⚠ Agent asks", "⚠ Agent"];

/// What gives way, the first to go first; the order is the author's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Space,
    Title,
    Path,
    Percent,
    Zoom,
    /// The whole site, which leaves [`Part::NoSite`] in its place.
    Site,
    Downloads,
    Loading,
    Keys,
    Done,
    /// Not a part: here an agent's question gives way to the shorter words of [`ASKS`].
    ShorterAsks,
    Warnings,
    /// The frame's `Agent`, while the channel is on.
    Channel,
    /// Whose page it is: `agent`, `lent` or `read`.
    Whose,
    /// `…`, where the site had no room.
    NoSite,
    NeedsInput,
    /// An agent's question that waits.
    Asks,
    Recording,
    Security,
}

/// The order of [`Part`], but for the security, which is cut where it has no room alone.
const ORDER: [Part; 18] = [
    Part::Space,
    Part::Title,
    Part::Path,
    Part::Percent,
    Part::Zoom,
    Part::Site,
    Part::Downloads,
    Part::Loading,
    Part::Keys,
    Part::Done,
    Part::ShorterAsks,
    Part::Warnings,
    Part::Channel,
    Part::Whose,
    Part::NoSite,
    Part::NeedsInput,
    Part::Asks,
    Part::Recording,
];

/// A part of the chip as it shows.
struct Shown {
    part: Part,
    text: String,
    face: Face,
    /// What is between it and the part before it.
    before: &'static str,
    /// It blinks off now.
    dark: bool,
}

/// The parts, in the order they show.
struct Parts(Vec<Shown>);

impl Parts {
    fn push(&mut self, part: Part, text: &str, face: Face) {
        self.push_after(GAP, (part, text, face), false);
    }

    fn push_after(
        &mut self,
        before: &'static str,
        (part, text, face): (Part, &str, Face),
        dark: bool,
    ) {
        let text = text.trim();
        if !text.is_empty() {
            self.0.push(Shown {
                part,
                text: text.to_owned(),
                face,
                before,
                dark,
            });
        }
    }

    fn cells(&self) -> usize {
        (self.0.iter().enumerate())
            .map(|(at, shown)| {
                cells_of(&shown.text) + if at == 0 { 0 } else { cells_of(shown.before) }
            })
            .sum()
    }

    fn give_way(&mut self, part: Part) {
        self.0.retain(|shown| shown.part != part);
    }

    /// The site gives way, and `…` in its place says that it is missing.
    fn mark_site_missing(&mut self) {
        for shown in self.0.iter_mut().filter(|shown| shown.part == Part::Site) {
            shown.part = Part::NoSite;
            CUT.clone_into(&mut shown.text);
        }
    }

    /// The question that waits in its next shorter words, while there is one and the chip is
    /// wider than `room`.
    fn shorten_asks(&mut self, room: usize) {
        for words in ASKS {
            if self.cells() <= room {
                return;
            }
            for shown in self.0.iter_mut().filter(|shown| shown.part == Part::Asks) {
                words.clone_into(&mut shown.text);
            }
        }
    }
}

/// The selected window's chip in `room` cells: `warnings`, the frame's marks, the page line and
/// the space.
pub(super) fn selected_chip(
    status: &Status,
    (warnings, marks): (&str, SessionMarks),
    insecure: bool,
    room: usize,
) -> Vec<(String, Face)> {
    let mut parts = parts(status, (warnings, marks), insecure);
    for part in ORDER {
        if parts.cells() <= room {
            break;
        }
        match part {
            Part::ShorterAsks => parts.shorten_asks(room),
            Part::Site => parts.mark_site_missing(),
            part => parts.give_way(part),
        }
    }
    if let [only] = &mut parts.0[..] {
        let (shown, cut) = cut_to(&only.text, room);
        only.text = [shown, cut].concat();
    }
    (parts.0.into_iter().enumerate())
        .map(|(at, shown)| {
            let text = match shown.dark {
                true => " ".repeat(cells_of(&shown.text)),
                false => shown.text,
            };
            let before = if at == 0 { "" } else { shown.before };
            ([before, &text].concat(), shown.face)
        })
        .collect()
}

/// Every part there is, in the order they show.
fn parts(status: &Status, (warnings, marks): (&str, SessionMarks), insecure: bool) -> Parts {
    let mut parts = Parts(Vec::new());
    parts.push(Part::Warnings, warnings, Face::Warning);
    let agent = if status.agent.starts_with('⚠') {
        Part::Asks
    } else {
        Part::Channel
    };
    let dark = status.agent_drawn() != status.agent;
    parts.push_after(GAP, (agent, status.agent, agent_face(status)), dark);
    let dictation = if status.dictation.starts_with('●') {
        Face::Dictation
    } else {
        Face::Prompt
    };
    parts.push(Part::Recording, status.dictation, dictation);
    // A window that says nothing of the frame says nothing of its sessions.
    if !status.sessions.is_empty() {
        for (part, mark, count, face) in [
            (Part::NeedsInput, '⚠', marks.needs_input, Face::SessionAlert),
            (Part::Done, '●', marks.done, Face::SessionDone),
        ] {
            if count > 0 {
                let text = format!("{mark} {count}");
                parts.push_after(GAP, (part, &text, face), marks.dark);
            }
        }
    }
    let [words, site, path, title, tail] = status.page_parts().map(|(text, _)| text);
    let words_face = if insecure { Face::Warning } else { Face::Float };
    for word in words.split(GAP) {
        let part = match word.trim() {
            "agent" | "lent" | "read" => Part::Whose,
            _ => Part::Security,
        };
        parts.push(part, word, words_face);
    }
    // The page line has the site whole, or `…` already.
    let site_part = if site == CUT {
        Part::NoSite
    } else {
        Part::Site
    };
    parts.push(site_part, site, Face::Float);
    let after_site = if site.trim().is_empty() { GAP } else { "" };
    parts.push_after(after_site, (Part::Path, path, Face::Prompt), false);
    parts.push(Part::Title, title, Face::Prompt);
    for piece in tail.split(GAP) {
        push_tail(&mut parts, piece.trim());
    }
    parts.push(Part::Space, &status.space, Face::Prompt);
    parts
}

/// A piece of what ends the page line, oso's words all, so that how it is written tells what
/// it is.
fn push_tail(parts: &mut Parts, piece: &str) {
    if piece.starts_with('↓') {
        let (count, percent) = piece.split_once(' ').unwrap_or((piece, ""));
        parts.push(Part::Downloads, count, Face::Float);
        parts.push_after(" ", (Part::Percent, percent, Face::Float), false);
    } else if piece.starts_with("loading ") {
        parts.push(Part::Loading, piece, Face::Float);
    } else if piece.ends_with('%') {
        parts.push(Part::Zoom, piece, Face::Float);
    } else {
        parts.push(Part::Keys, piece, Face::Float);
    }
}

#[cfg(test)]
mod tests;
