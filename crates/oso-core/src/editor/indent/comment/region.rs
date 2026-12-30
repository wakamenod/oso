//! Commenting and uncommenting the lines of a region (ADR 0224): which markers each line takes, and the
//! edits. In PHP and Blade each line goes by what is on it (ADR 0366, ADR 0372); elsewhere all take the first line's.
//!
//! Must not depend on: `command` or `keymap`; it reads a buffer.

use super::super::leads::Lead;
use super::line::{column_offset, commented, uncommented};
use super::part::reading;
use super::{CommentAct, CommentError, MAX_CHANGED_LINES, Markers, Planned};
use crate::buffer::{Buffer, Mode};
use crate::display_map::DisplaySnapshot;
use crate::rope::Rope;
use crate::sexp::{Parts, Table};

/// A line to comment, or what follows the `<?php` on it, as the lead of that alone.
struct Marked {
    lead: Lead,
    markers: Markers,
    /// Its marker goes right before its text, not at the region's least indentation.
    inline: bool,
}

/// The lines of `leads`, one run of a region's, that hold something to comment, each with its markers.
/// A line whose indentation is longer than the scan reads is left as it is.
fn marked(
    buffer: &Buffer,
    display: &DisplaySnapshot,
    own: Markers,
    leads: &[Lead],
    parts: &mut Parts,
) -> Result<Vec<Marked>, CommentError> {
    let mut read = |at| reading(buffer, display, own, at, parts).ok_or(CommentError::TooLarge);
    let php = matches!(buffer.mode(), Mode::Php | Mode::Blade);
    let mut first = None;
    let literate = buffer.mode() == Mode::LiterateHaskell;
    if let (false, Some(lead)) = (php || literate, leads.first()) {
        first = Some(read(lead.start)?.0);
    }
    let mut lines = Vec::with_capacity(leads.len());
    for lead in leads.iter().filter(|lead| !lead.blank && !lead.long) {
        if let Some(markers) = first {
            lines.push(Marked {
                lead: *lead,
                markers,
                inline: false,
            });
            continue;
        }
        let (markers, start) = read(lead.start)?;
        if literate {
            // The prose of a literate file has no comments (ADR 0375).
            lines.extend((start.table() == Table::Haskell).then_some(Marked {
                lead: *lead,
                markers,
                inline: false,
            }));
            continue;
        }
        let html = start.table() == Table::Html;
        let (after, end) = read(lead.text_end)?;
        if buffer.mode() == Mode::Blade {
            // One where a piece starts or ends stays: its mark would be in one and its text in the other.
            if start.same_part(&end) {
                lines.push(Marked {
                    lead: *lead,
                    markers,
                    inline: false,
                });
            }
        } else if html && end.table() != Table::Html {
            // The line opens PHP and does not end it: a `-->` after it would be code.
            lines.extend(after_tag(buffer.text(), *lead).map(|lead| Marked {
                lead,
                markers: after,
                inline: true,
            }));
        } else if html || !is_end_tag(buffer.text(), lead) {
            lines.push(Marked {
                lead: *lead,
                markers,
                inline: false,
            });
        }
    }
    Ok(lines)
}

/// What follows the last `<?php` or `<?` of `lead`'s line, as a lead of its own: none if nothing does, or
/// after a `<?=`, which needs a value.
fn after_tag(rope: &Rope, lead: Lead) -> Option<Lead> {
    let text: String = rope.chunks_in_range(lead.start..lead.text_end).collect();
    let tag = text.rfind("<?")? + 2;
    let rest = &text[tag..];
    if rest.starts_with('=') {
        return None;
    }
    let named = (rest.get(..3)).is_some_and(|name| name.eq_ignore_ascii_case("php"));
    let code = if named { &rest[3..] } else { rest };
    let code = code.trim_start_matches([' ', '\t']);
    let first = *code.as_bytes().first()?;
    Some(Lead {
        bytes: text.len() - code.len(),
        first: Some(first),
        ..lead
    })
}

/// Whether `lead`'s line, which starts in PHP, starts with the `?>` that ends it.
fn is_end_tag(rope: &Rope, lead: &Lead) -> bool {
    let at = lead.start + lead.bytes;
    lead.first == Some(b'?') && rope.byte_at(at + 1) == Some(b'>')
}

/// Comments or uncomments `leads`, one run of a region's lines, as `act` says.
pub(super) fn region_edits(
    (buffer, display): (&Buffer, &DisplaySnapshot),
    own: Markers,
    leads: &[Lead],
    act: CommentAct,
    parts: &mut Parts,
    planned: &mut Planned,
) -> Result<(), CommentError> {
    let rope = buffer.text();
    let lines = marked(buffer, display, own, leads, parts)?;
    // Commenting changes every line with text: one past the bound is refused before any is read.
    let edits: usize = (lines.iter())
        .map(|line| if line.markers.block() { 2 } else { 1 })
        .sum();
    if act != CommentAct::Uncomment && planned.edits.len() + edits > MAX_CHANGED_LINES {
        return Err(CommentError::TooLarge);
    }
    let uncomment = match act {
        CommentAct::Comment => false,
        CommentAct::Uncomment => true,
        CommentAct::Toggle => (lines.iter()).all(|line| commented(rope, &line.lead, line.markers)),
    };
    if uncomment {
        for line in lines {
            for range in uncommented(rope, &line.lead, line.markers) {
                planned.push(range, "")?;
            }
        }
        return Ok(());
    }
    let least = (lines.iter().filter(|line| !line.inline))
        .map(|line| line.lead.column)
        .min();
    for Marked {
        lead,
        markers,
        inline,
    } in &lines
    {
        let at = match least {
            Some(least) if !inline => column_offset(rope, lead, least, buffer.tab_width()),
            _ => lead.start + lead.bytes,
        };
        planned.push(at..at, &format!("{} ", markers.start))?;
        if markers.block() {
            planned.push(lead.text_end..lead.text_end, &format!(" {}", markers.end))?;
        }
    }
    Ok(())
}
