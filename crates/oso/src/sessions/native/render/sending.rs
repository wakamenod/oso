//! The messages being sent to a native session, as its transcript shows them until the CLI
//! replays them (ADR 0165): no rows, and none of a row's faces, so that none passes for a
//! message the CLI took. Each stands where its row will, so that only its look changes then.
//!
//! Must not depend on: the app; it reads the rows and writes text.

use std::ops::Range;

use super::{Face, Rendered, one_line};
use crate::sessions::native::rows::{Rows, Sending};
use crate::sessions::tools::message::read_back;

/// In its turn, sent into the turn under way (ADR 0303), and once its turn ended: the two columns
/// `〉` takes, so that nothing moves as the bar comes (ADR 0327).
const SENT: &str = "… ";
const STEERS: &str = "↳ ";
const UNCONFIRMED: &str = "✗ ";
/// What is said under one whose turn ended, after the program's name.
const NOT_CONFIRMED: &str = " did not say it took this";
/// And of one the person sent.
const BRINGS_BACK: &str = ": M-p in the composer brings it back";

/// Under one the person's stop dropped, before and after the program's name (ADR 0303).
const DROPPED: (&str, &str) = ("stopped before ", " read it");

/// The messages of `rows` being sent to `program`; nothing while none is.
pub fn sending_rows(rows: &Rows, program: &str) -> Rendered {
    let mut out = Rendered::default();
    let mut line = 0;
    for (at, sent) in rows.sending().enumerate() {
        if at > 0 || rows.gap_next() {
            out.put("\n", None);
            line += 1;
        }
        let start = out.text.len();
        let Sending {
            text,
            from,
            ended,
            steers,
            ..
        } = sent;
        // Another agent's message (ADR 0370): whose it is, by oso's line, and its own words.
        let (from, text) = match read_back(text) {
            Some((name, text)) if from.is_none() => (Some(name), text),
            _ => (from, text),
        };
        let from_here = out.faces.len();
        let mark = match (ended, steers) {
            (true, _) => UNCONFIRMED,
            (false, true) => STEERS,
            (false, false) => SENT,
        };
        match (from, sent.wake) {
            // oso's wake: its row's words, never its note as the person's (ADR 0302).
            (_, Some(words)) => {
                let line = format!("{mark}Woken by oso · {}\n", one_line(words));
                out.put(&line, Some(Face::Dim));
            }
            (Some(from), None) => {
                // Its `@` stands where no message's words do.
                let from = format!("{}@ from {}\n", mark.trim_end(), one_line(from));
                out.put(&from, Some(Face::Dim));
                out.said("  ", text, (Face::Dim, Face::Dim));
            }
            (None, None) => super::persons(&mut out, mark, (text, None), (Face::Dim, Face::Dim)),
        }
        if ended {
            let back = if sent.persons { BRINGS_BACK } else { "" };
            out.put(
                &match sent.dropped {
                    true => format!("  {}{program}{}{back}\n", DROPPED.0, DROPPED.1),
                    false => format!("  {program}{NOT_CONFIRMED}{back}\n"),
                },
                Some(Face::Dim),
            );
        }
        join(&mut out.faces, from_here);
        let first = line;
        line += out.text[start..].matches('\n').count();
        if from.is_none() && sent.wake.is_none() && !ended {
            out.said.push(first..line);
        }
    }
    out
}

/// Puts those of `faces` from `from` on that touch and are alike together, as they are kept.
fn join(faces: &mut Vec<(Range<usize>, Face)>, from: usize) {
    let mut kept = from;
    for at in from..faces.len() {
        let (range, face) = faces[at].clone();
        match faces[from..kept].last_mut() {
            Some((last, same)) if *same == face && last.end == range.start => last.end = range.end,
            _ => {
                faces[kept] = (range, face);
                kept += 1;
            }
        }
    }
    faces.truncate(kept);
}
