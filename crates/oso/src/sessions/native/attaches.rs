//! What the row under a composer's text says goes with the draft (ADR 0373), and what a send that
//! stopped says in the echo area, from what each name in it stands for.
//!
//! Must not depend on: the UI, threads or the editor's state; the caller says what stands.
//!
//! - A reason why a send would stop is said alone, and warns.
//! - Narrow, the directories before a file's name go first, then several are counted. A single
//!   one's line numbers are never cut.
//! - A form that leaves out the file's name or a place does not tell what goes
//!   ([`Attaches::tells`]): a send then stops, and says it whole.

use oso_core::editor::SendExcerpt;
use oso_core::minibuffer::cells_of;

use crate::commands::agent_sessions::{Reference, Standing, counted};
use crate::sessions::send::{To, place};
use crate::sessions::stream::MAX_MESSAGE;

/// What each name in a draft stands for, once each, in the draft's order, or why nothing.
pub type Stands = Vec<(Reference, Result<Standing, String>)>;

/// A draft with names in it, as far as the words need it.
#[derive(Clone, Copy, Debug)]
pub struct Draft<'a> {
    /// Where it goes.
    pub to: To<'a>,
    /// Its bytes.
    pub bytes: usize,
    /// It is a slash command, which takes places only.
    pub command: bool,
    /// Why nothing can go after it, whatever the names stand for.
    pub refuses: Option<&'static str>,
}

/// What is said, the longest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attaches {
    forms: Vec<String>,
    /// How many of them, from the first, name the file and every place.
    telling: usize,
    /// A send would stop.
    pub warns: bool,
}

impl Attaches {
    /// The longest that fits in `columns` cells, else the shortest.
    pub fn at(&self, columns: usize) -> &str {
        let fits = self.forms.iter().find(|form| cells_of(form) <= columns);
        fits.or(self.forms.last()).map_or("", String::as_str)
    }

    /// Whether what is said in `columns` cells tells what goes: it fits, and names the file and every
    /// place.
    pub fn tells(&self, columns: usize) -> bool {
        let mut telling = self.forms.iter().take(self.telling);
        !self.warns && telling.any(|form| cells_of(form) <= columns)
    }

    /// All of it.
    pub fn whole(&self) -> &str {
        self.forms.first().map_or("", String::as_str)
    }
}

/// What is said of `draft`, whose names stand for `stands`; nothing without names.
pub fn attaches(stands: &Stands, draft: &Draft<'_>) -> Option<Attaches> {
    let warns = |why: &str| {
        Some(Attaches {
            forms: vec![why.to_owned()],
            telling: 0,
            warns: true,
        })
    };
    let mut goes = Vec::with_capacity(stands.len());
    for (_, stands) in stands {
        match stands {
            Ok(standing) => goes.push(standing),
            Err(why) => return warns(why),
        }
    }
    let first = *goes.first()?;
    if let Some(why) = draft.refuses {
        return warns(why);
    }
    let whole = labels(&goes, draft.to, false);
    let bytes = goes.iter().map(|standing| standing.bytes).sum::<usize>();
    if !draft.command && draft.bytes.saturating_add(bytes) > MAX_MESSAGE {
        return warns(&format!("Over 64 KiB with {whole}"));
    }
    let several = goes.len() > 1
        || goes
            .iter()
            .any(|it| it.found.is_some() || it.places.len() > 1);
    let verb = if several { "go" } else { "goes" };
    let (says, why) = match (first.withheld, draft.command) {
        (true, _) => (format!("{verb} as a place only"), ": it may hold secrets"),
        (_, true) => (
            format!("{verb} as a place only"),
            ": a command takes no code",
        ),
        _ => (format!("{verb} with it"), ""),
    };
    let short = labels(&goes, draft.to, true);
    let mut forms = vec![format!("{whole} {says}{why}"), format!("{short} {says}")];
    let mut telling = forms.len();
    if several {
        let count: usize = goes.iter().map(|it| it.places.len().max(1)).sum();
        forms.push(match count {
            1 => format!("1 reference {says}"),
            _ => format!("{count} references {says}"),
        });
    } else {
        // An unsaved buffer that visits no file is named whole.
        let lines = short.rfind(':').map(|at| format!("…{}", &short[at..]));
        forms.push(short);
        telling += 1;
        forms.extend(lines);
    }
    Some(Attaches {
        forms,
        telling,
        warns: false,
    })
}

/// What each of `goes` is, with the directories before a file's name cut if `short`.
fn labels(goes: &[&Standing], to: To<'_>, short: bool) -> String {
    let shown = |excerpt: &SendExcerpt| {
        let place = place(excerpt, to);
        match place.rfind('/').filter(|_| short) {
            Some(at) => format!("…{}", &place[at..]),
            None => place,
        }
    };
    let label = |standing: &&Standing| {
        let mut label = match &standing.found {
            Some((file, errors, warnings)) => {
                let file = shown(file);
                let file = file.rsplit_once(':').map_or(&*file, |(file, _)| file);
                format!("{file}: {}", counted(*errors, *warnings))
            }
            None => {
                let places: Vec<String> = standing.places.iter().map(shown).collect();
                places.join(", ")
            }
        };
        if standing.unsaved {
            label.push_str(" (not saved)");
        }
        label
    };
    goes.iter().map(label).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use oso_core::buffer::Buffer;
    use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
    use oso_core::editor::{Editor, Source};

    use super::*;
    use crate::commands::agent_sessions::standing;
    use crate::sessions::driver::Driver;

    fn plain() -> Draft<'static> {
        Draft {
            to: To {
                directory: Path::new("/work"),
                driver: Driver::Claude,
            },
            bytes: 20,
            command: false,
            refuses: None,
        }
    }

    fn file(path: &str) -> Buffer {
        let mut buffer = Buffer::visiting(path.into());
        buffer.apply_load(oso_core::load::decode_all(
            b"one\ntwo\n",
            oso_core::display_map::TabWidth::default(),
        ));
        buffer.judge_secret(Some(&[path.into()]));
        buffer.set_followed(true);
        let error = |severity| New {
            range: 0..0,
            severity,
            tags: Tags::default(),
            source: "",
            code: "",
            message: "bad",
        };
        let found = [Severity::Error, Severity::Error, Severity::Warning].map(error);
        let (revision, len) = (buffer.revision(), buffer.text().len());
        buffer.take_diagnostics(revision, Diagnostics::new("server", found, len));
        buffer
    }

    /// What `references` stand for in `buffer`, whose first two bytes are a region each.
    fn stands(buffer: &Buffer, references: &[Reference]) -> Stands {
        let source = Source {
            id: Editor::default().window().buffer(),
            buffer,
            cursor: 0,
            regions: vec![],
        };
        let of = |&reference| {
            let stands = standing(&source, reference).map_err(|why| why.to_string());
            (reference, stands)
        };
        references.iter().map(of).collect()
    }

    /// As `@cursor` stands at the lines `places`, whatever the buffer holds there.
    fn lines(path: &str, places: &[(usize, usize)]) -> (Reference, Result<Standing, String>) {
        let buffer = file(path);
        let (_, found) = stands(&buffer, &[Reference::Diagnostics]).remove(0);
        let found = found.unwrap_or_else(|_| {
            let plain = file("/work/plain");
            stands(&plain, &[Reference::Diagnostics])
                .remove(0)
                .1
                .unwrap()
        });
        let place = |&(first, last)| SendExcerpt {
            path: Some(path.into()),
            buffer: "walk.rs".into(),
            first,
            last,
            text: None,
        };
        let mut standing: Standing = found;
        standing.places = places.iter().map(place).collect();
        standing.found = None;
        standing.withheld = buffer.is_secret();
        (Reference::Cursor, Ok(standing))
    }

    fn said(stands: &Stands, draft: &Draft<'_>) -> Vec<String> {
        attaches(stands, draft).unwrap().forms
    }

    #[test]
    fn a_single_place_keeps_its_lines_however_narrow() {
        let one = vec![lines("/work/src/walk.rs", &[(13, 19)])];
        let forms = [
            "src/walk.rs:13-19 goes with it",
            "…/walk.rs:13-19 goes with it",
            "…/walk.rs:13-19",
            "…:13-19",
        ];
        assert_eq!(said(&one, &plain()), forms);
        let attaches = attaches(&one, &plain()).unwrap();
        assert_eq!((attaches.at(30), attaches.at(29)), (forms[0], forms[1]));
        assert_eq!(attaches.at(3), "…:13-19");
        // The file's name is in the first three, 15 cells the shortest.
        assert_eq!(
            [30, 15, 14, 7].map(|room| attaches.tells(room)),
            [true, true, false, false]
        );
        assert!(!attaches.warns);
    }

    #[test]
    fn several_are_counted_where_they_do_not_fit() {
        let buffer = file("/work/src/walk.rs");
        let mut both = vec![lines("/work/src/walk.rs", &[(13, 19)])];
        both.extend(stands(&buffer, &[Reference::Diagnostics]));
        assert_eq!(
            said(&both, &plain()),
            [
                "src/walk.rs:13-19 · src/walk.rs: 2 errors, 1 warning go with it",
                "…/walk.rs:13-19 · …/walk.rs: 2 errors, 1 warning go with it",
                "2 references go with it",
            ]
        );
        let regions = vec![lines("/work/a.rs", &[(1, 1), (5, 6), (9, 9)])];
        let forms = said(&regions, &plain());
        assert_eq!(forms[0], "a.rs:1, a.rs:5-6, a.rs:9 go with it");
        assert_eq!(forms[2], "3 references go with it");
        let attaches = attaches(&regions, &plain()).unwrap();
        let short = cells_of(&forms[1]);
        assert_eq!(
            (attaches.tells(short), attaches.tells(short - 1)),
            (true, false)
        );
    }

    #[test]
    fn what_goes_as_a_place_only_says_why() {
        let secret = vec![lines("/work/.env", &[(13, 19)])];
        assert_eq!(
            said(&secret, &plain())[0],
            ".env:13-19 goes as a place only: it may hold secrets"
        );
        let one = vec![lines("/work/a.rs", &[(3, 3)])];
        let command = Draft {
            command: true,
            ..plain()
        };
        assert_eq!(
            said(&one, &command)[0],
            "a.rs:3 goes as a place only: a command takes no code"
        );
    }

    #[test]
    fn a_reason_to_stop_is_said_alone() {
        let mut stands = vec![lines("/work/a.rs", &[(3, 3)])];
        let refuses = Draft {
            refuses: Some("Close the code block first"),
            ..plain()
        };
        assert_eq!(said(&stands, &refuses), ["Close the code block first"]);
        stands[0].1.as_mut().unwrap().bytes = MAX_MESSAGE;
        let long = attaches(&stands, &plain()).unwrap();
        assert_eq!(
            (long.whole(), long.warns),
            ("Over 64 KiB with a.rs:3", true)
        );
        stands.push((Reference::Region, Err("No region in a.rs".into())));
        assert_eq!(said(&stands, &refuses), ["No region in a.rs"]);
        assert!(!long.tells(200), "a reason tells no place");
        assert_eq!(attaches(&vec![], &plain()), None);
    }
}
