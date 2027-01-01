//! What the row under a composer's text says goes with the draft (ADR 0373), and what a send that
//! stopped says in the echo area, from what each name in it stands for.
//!
//! Must not depend on: the UI, threads or the editor's state; the caller says what stands.
//!
//! - A reason why a send would stop is said alone, and warns.
//! - Narrow, the directories before a file's name go first, then several are counted. A single
//!   one's line numbers are never cut.
//! - A file the session's program reads itself, as `@PATH`, is said with its size and no more: how much
//!   of a long one it reads is its own affair. In a command it only may be read, as that is not
//!   measured.
//! - A form that leaves out the file's name or a place does not tell what goes
//!   ([`Attaches::tells`]): a send then stops, and says it whole.

use std::path::PathBuf;

use oso_core::editor::SendExcerpt;
use oso_core::minibuffer::cells_of;

use crate::commands::agent_sessions::{Reference, Standing, counted};
use crate::sessions::send::output::{RUN_OF, what_of};
use crate::sessions::send::{To, escaped, place};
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
    /// The files the session's program is to read, each once, in the draft's order.
    pub files: &'a [FileNamed],
    /// It is known to read them: not in a command or a side question.
    pub reads: bool,
}

/// A file a draft names as `@PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileNamed {
    /// Its whole path.
    pub path: PathBuf,
    /// Its bytes, `None` while nobody looked, or why it cannot be read.
    pub size: Result<Option<u64>, Unread>,
}

/// Why a file a draft names must not go as `@PATH` now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// There is no file at its path any more.
    Gone,
    /// A directory or something else is there.
    NotAFile,
    /// Its open buffer withholds its text.
    Withheld,
}

impl Unread {
    const fn why(self) -> &'static str {
        match self {
            Self::Gone => "is gone",
            Self::NotAFile => "is no file now",
            Self::Withheld => "may hold a secret now",
        }
    }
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
    /// A send would stop, for the reason `why`.
    pub fn warning(why: &str) -> Self {
        Self {
            forms: vec![why.to_owned()],
            telling: 0,
            warns: true,
        }
    }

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

    /// What is said of names and of files, `read`, in one row: both in full, both short, or counted.
    fn and(self, read: &Self) -> Self {
        let last = |forms: &[String]| forms.last().cloned().unwrap_or_default();
        // The last form of files has no verb, for a row with nothing else.
        let read_last = last(&read.forms[..read.forms.len() - 1]);
        let both = |at: usize| format!("{} · {}", self.forms[at], read.forms[at]);
        Self {
            forms: vec![
                both(0),
                both(1),
                format!("{} · {read_last}", last(&self.forms)),
            ],
            telling: 2,
            warns: false,
        }
    }

    /// All of it.
    pub fn whole(&self) -> &str {
        self.forms.first().map_or("", String::as_str)
    }
}

/// What is said of `draft`, whose names stand for `stands`; nothing without names.
pub fn attaches(stands: &Stands, draft: &Draft<'_>) -> Option<Attaches> {
    let warns = |why: &str| Some(Attaches::warning(why));
    let mut goes = Vec::with_capacity(stands.len());
    for (_, stands) in stands {
        match stands {
            Ok(standing) => goes.push(standing),
            Err(why) => return warns(why),
        }
    }
    for file in draft.files {
        if let Err(why) = file.size {
            let path = file_label(file, draft.to, false);
            return warns(&format!("{path} {}: take its @ away", why.why()));
        }
    }
    let read = (!draft.files.is_empty()).then(|| files_read(draft));
    if goes.is_empty() {
        return read;
    }
    if let Some(why) = draft.refuses {
        return warns(why);
    }
    // What a debugger told is no text of a buffer that may hold secrets, and goes beside one's place.
    let mixed = !draft.command
        && goes.iter().any(|it| it.told.is_some())
        && goes.iter().any(|it| it.withheld);
    let naming = Label {
        to: draft.to,
        places: draft.command,
        mixed,
        names: true,
    };
    let whole = labels(&goes, naming, false);
    let bytes = goes.iter().map(|standing| standing.bytes).sum::<usize>();
    if !draft.command && draft.bytes.saturating_add(bytes) > MAX_MESSAGE {
        return warns(&format!("Over 64 KiB with {whole}"));
    }
    let names = names_go(&goes, naming, &whole);
    Some(match read {
        Some(read) => names.and(&read),
        None => names,
    })
}

/// What is said of `goes`, which has some, `whole` its longest label.
fn names_go(goes: &[&Standing], naming: Label<'_>, whole: &str) -> Attaches {
    let (first, command) = (goes[0], naming.places);
    let several = goes.len() > 1
        || goes
            .iter()
            .any(|it| it.found.is_some() || it.told.is_some() || it.places.len() > 1);
    // A stop's place is one, whatever a command leaves out of it.
    let is_one = |it: &Standing| {
        (it.told.as_ref()).is_some_and(|(_, told)| command || told.starts_with("1 "))
    };
    let verb = if several && !(goes.len() == 1 && is_one(first)) {
        "go"
    } else {
        "goes"
    };
    let (says, why) = match (first.withheld && !naming.mixed, command) {
        (true, _) => (format!("{verb} as a place only"), ": it may hold secrets"),
        (_, true) => (
            format!("{verb} as a place only"),
            ": a command takes no code",
        ),
        _ => (format!("{verb} with it"), ""),
    };
    let short = labels(goes, naming, true);
    let mut forms = vec![format!("{whole} {says}{why}"), format!("{short} {says}")];
    let mut telling = forms.len();
    if several {
        // Without the variables' names it does not tell what goes.
        if !command && goes.iter().any(|it| it.told.is_some()) {
            let naming = Label {
                names: false,
                ..naming
            };
            forms.push(format!("{} {says}", labels(goes, naming, true)));
        }
        let count: usize = goes.iter().map(|it| it.places.len().max(1)).sum();
        forms.push(match count {
            1 => format!("1 reference {}", says.replacen("go ", "goes ", 1)),
            _ => format!("{count} references {says}"),
        });
    } else {
        // An unsaved buffer that visits no file is named whole.
        let lines = short.rfind(':').map(|at| format!("…{}", &short[at..]));
        forms.push(short);
        telling += 1;
        forms.extend(lines);
    }
    Attaches {
        forms,
        telling,
        warns: false,
    }
}

/// What is said of the files of `draft`, which has some.
fn files_read(draft: &Draft<'_>) -> Attaches {
    let verb = if draft.reads { "reads" } else { "may read" };
    let sized = |file: &FileNamed, short| match file.size {
        Ok(Some(bytes)) => format!("{}, {}", file_label(file, draft.to, short), size(bytes)),
        _ => file_label(file, draft.to, short),
    };
    let all = |short| {
        let files: Vec<String> = (draft.files.iter())
            .map(|file| sized(file, short))
            .collect();
        files.join(" · ")
    };
    let mut forms: Vec<String> = [false, true]
        .map(|short| format!("Claude Code {verb} {}", all(short)))
        .into();
    let count = draft.files.len();
    if count > 1 {
        forms.push(format!("Claude Code {verb} {count} files"));
        forms.push(format!("{count} files"));
    } else {
        forms.extend(
            draft
                .files
                .iter()
                .map(|file| file_label(file, draft.to, true)),
        );
    }
    Attaches {
        forms,
        telling: 2,
        warns: false,
    }
}

/// Where the file of a draft `to` a session is, with the directories before its name cut if `short`.
fn file_label(file: &FileNamed, to: To<'_>, short: bool) -> String {
    let inside = file.path.strip_prefix(to.directory).unwrap_or(&file.path);
    match file.path.file_name().filter(|_| short) {
        Some(name) if inside.components().count() > 1 => format!("…/{}", name.to_string_lossy()),
        _ => inside.to_string_lossy().into_owned(),
    }
}

/// `bytes` in the largest unit that leaves at least one of it: kilobytes are thousands.
fn size(bytes: u64) -> String {
    let tenths = |unit: u64| (bytes + unit / 20) / (unit / 10);
    match bytes {
        1 => "1 byte".to_owned(),
        0..1_000 => format!("{bytes} bytes"),
        1_000..999_500 => format!("{} KB", (bytes + 500) / 1_000),
        999_500..999_950_000 => format!("{}.{} MB", tenths(1_000_000) / 10, tenths(1_000_000) % 10),
        _ => format!(
            "{}.{} GB",
            tenths(1_000_000_000) / 10,
            tenths(1_000_000_000) % 10
        ),
    }
}

/// How what goes is named.
#[derive(Clone, Copy)]
struct Label<'a> {
    to: To<'a>,
    /// Places alone go.
    places: bool,
    /// Some of it goes as a place only, which says so itself.
    mixed: bool,
    /// The variables' names are said beside how many go.
    names: bool,
}

/// `row`, what is said of the names in a draft, with the outputs of the commands `names` that go with it
/// too (ADR 0374), in all `bytes` with the draft.
pub fn with_outputs(row: Option<Attaches>, names: &[String], bytes: usize) -> Option<Attaches> {
    if names.is_empty() || row.as_ref().is_some_and(|row| row.warns) {
        return row;
    }
    let count = names.len();
    let (what, verb) = if count == 1 {
        ("output", "goes")
    } else {
        ("outputs", "go")
    };
    let of = what_of(names);
    let the = if of.starts_with(RUN_OF) { "the " } else { "" };
    let whole = format!("{the}{of} {verb} with it");
    if bytes > MAX_MESSAGE {
        return Some(Attaches::warning(&format!(
            "Over 64 KiB with the {of}: d on a command's row takes one out"
        )));
    }
    // Each command's own row says that it goes, so their number tells it.
    let short = format!("{count} {what} {verb} with it");
    let Some(row) = row else {
        return Some(Attaches {
            forms: vec![whole, short],
            telling: 2,
            warns: false,
        });
    };
    let telling = row.telling + 1;
    let first = format!("{} · {whole}", row.whole());
    let forms = std::iter::once(first)
        .chain(row.forms.iter().map(|form| format!("{form} · {short}")))
        .collect();
    Some(Attaches {
        forms,
        telling,
        warns: false,
    })
}

/// What each of `goes` is, with the directories before a file's name cut if `short`.
fn labels(goes: &[&Standing], says: Label<'_>, short: bool) -> String {
    let to = says.to;
    let shown = |excerpt: &SendExcerpt| {
        let place = place(excerpt, to);
        match place.rfind('/').filter(|_| short) {
            Some(at) => format!("…{}", &place[at..]),
            None => place,
        }
    };
    let label = |standing: &&Standing| {
        if let Some((at, told)) = &standing.told {
            let at = at.as_ref().map(shown);
            let count = told.split(" (").next().filter(|_| !says.names);
            let told = escaped(count.unwrap_or(told));
            return match at {
                Some(at) if says.places => at,
                Some(at) => format!("{at}: {told}"),
                None => told,
            };
        }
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
        if says.mixed && standing.withheld {
            label.push_str(" (place only)");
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
            files: &[],
            reads: true,
        }
    }

    fn named(path: &str, size: Result<Option<u64>, Unread>) -> FileNamed {
        let path = path.into();
        FileNamed { path, size }
    }

    #[test]
    fn a_file_the_session_reads_is_said_with_its_size() {
        let files = [named("/work/src/walk.rs", Ok(Some(14_210)))];
        let draft = Draft {
            files: &files,
            ..plain()
        };
        let one = attaches(&vec![], &draft).unwrap();
        assert_eq!(
            one.forms,
            [
                "Claude Code reads src/walk.rs, 14 KB",
                "Claude Code reads …/walk.rs, 14 KB",
                "…/walk.rs"
            ]
        );
        assert_eq!(
            [36, 34, 33].map(|room| one.tells(room)),
            [true, true, false]
        );
        let command = Draft {
            reads: false,
            ..draft
        };
        let may = attaches(&vec![], &command).unwrap();
        assert_eq!(may.whole(), "Claude Code may read src/walk.rs, 14 KB");
        let files = [named("/work/a.rs", Ok(None)), named("/x/b.rs", Ok(Some(1)))];
        let several = attaches(
            &vec![],
            &Draft {
                files: &files,
                ..plain()
            },
        )
        .unwrap();
        assert_eq!(
            several.forms,
            [
                "Claude Code reads a.rs · /x/b.rs, 1 byte",
                "Claude Code reads a.rs · …/b.rs, 1 byte",
                "Claude Code reads 2 files",
                "2 files"
            ]
        );
        assert!(!several.tells(30), "a count names no file");
        let both = vec![lines("/work/src/walk.rs", &[(13, 19)])];
        let both = attaches(&both, &draft).unwrap();
        assert_eq!(
            both.whole(),
            "src/walk.rs:13-19 goes with it · Claude Code reads src/walk.rs, 14 KB"
        );
        assert!(both.tells(cells_of(&both.forms[1])) && !both.tells(40));
    }

    #[test]
    fn a_file_that_cannot_be_read_now_stops_a_send_and_says_why() {
        for (size, why) in [
            (Unread::Gone, "src/walk.rs is gone: take its @ away"),
            (
                Unread::NotAFile,
                "src/walk.rs is no file now: take its @ away",
            ),
            (
                Unread::Withheld,
                "src/walk.rs may hold a secret now: take its @ away",
            ),
        ] {
            let files = [
                named("/work/a.rs", Ok(None)),
                named("/work/src/walk.rs", Err(size)),
            ];
            let draft = Draft {
                files: &files,
                ..plain()
            };
            for stands in [vec![], vec![lines("/work/a.rs", &[(3, 3)])]] {
                let said = attaches(&stands, &draft).unwrap();
                assert_eq!((said.whole(), said.warns), (why, true));
            }
        }
    }

    #[test]
    fn a_size_is_short_and_rounded() {
        for (bytes, said) in [
            (0, "0 bytes"),
            (999, "999 bytes"),
            (1_000, "1 KB"),
            (14_499, "14 KB"),
            (999_499, "999 KB"),
            (999_500, "1.0 MB"),
            (1_449_999, "1.4 MB"),
            (999_949_999, "999.9 MB"),
            (999_950_000, "1.0 GB"),
        ] {
            assert_eq!(size(bytes), said);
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
            stopped: None,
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

    /// As `@variables` stands at line 41 of `a.rs`, with what is `said` of them.
    fn variables(said: &str) -> (Reference, Result<Standing, String>) {
        let (_, stands) = lines("/work/src/a.rs", &[(41, 41)]);
        let mut standing = stands.unwrap();
        standing.told = Some((standing.places.pop(), said.to_owned()));
        (Reference::Variables, Ok(standing))
    }

    #[test]
    fn variables_are_told_by_place_and_names_and_beside_a_secret_file_s_place() {
        let one = vec![variables("2 values (sum, to\u{202e}ken)")];
        assert_eq!(
            said(&one, &plain()),
            [
                "src/a.rs:41: 2 values (sum, to\\u{202e}ken) go with it",
                "…/a.rs:41: 2 values (sum, to\\u{202e}ken) go with it",
                "…/a.rs:41: 2 values go with it",
                "1 reference goes with it",
            ]
        );
        let attaches = attaches(&one, &plain()).unwrap();
        assert!(
            !attaches.tells(33),
            "without the names it does not tell what goes"
        );
        let command = Draft {
            command: true,
            ..plain()
        };
        assert_eq!(
            said(&one, &command)[0],
            "src/a.rs:41 goes as a place only: a command takes no code"
        );
        assert_eq!(
            said(&vec![variables("1 call")], &plain())[0],
            "src/a.rs:41: 1 call goes with it"
        );
        let both = vec![lines("/work/.env", &[(1, 2)]), variables("1 value (sum)")];
        assert_eq!(
            said(&both, &plain())[0],
            ".env:1-2 (place only) · src/a.rs:41: 1 value (sum) go with it"
        );
    }

    #[test]
    fn variables_beside_a_file_are_told_with_it_and_not_without_their_names() {
        let files = [named("/work/src/b.rs", Ok(Some(14_000)))];
        let draft = Draft {
            files: &files,
            ..plain()
        };
        let one = vec![variables("2 values (sum, cart)")];
        assert_eq!(
            said(&one, &draft),
            [
                "src/a.rs:41: 2 values (sum, cart) go with it · Claude Code reads src/b.rs, 14 KB",
                "…/a.rs:41: 2 values (sum, cart) go with it · Claude Code reads …/b.rs, 14 KB",
                "1 reference goes with it · Claude Code reads …/b.rs, 14 KB",
            ]
        );
        let attaches = attaches(&one, &draft).unwrap();
        assert!(attaches.tells(80) && !attaches.tells(60));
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

    /// The outputs are said after the names, and their number alone tells what goes, as each command's
    /// row says it too.
    #[test]
    fn outputs_are_named_and_counted_where_they_do_not_fit() {
        let names = |count: usize| vec!["! ls".to_owned(); count];
        let one = with_outputs(None, &names(1), 10).unwrap();
        assert_eq!(one.whole(), "output of ! ls goes with it");
        assert_eq!(one.at(20), "1 output goes with it");
        assert!(one.tells(21) && !one.tells(20));
        // A run that was handed over (ADR 0361, step 12).
        let run = with_outputs(None, &["run of cargo test".to_owned()], 10).unwrap();
        assert_eq!(run.whole(), "the run of cargo test goes with it");
        let both = ["! ls".to_owned(), "run of cargo test".to_owned()];
        let both = with_outputs(None, &both, 10).unwrap();
        assert_eq!(
            both.whole(),
            "outputs of ! ls, run of cargo test go with it"
        );
        let two = with_outputs(None, &names(2), 10).unwrap();
        assert_eq!(two.whole(), "outputs of ! ls, ! ls go with it");
        let named = attaches(&vec![lines("/w/src/a.rs", &[(3, 5)])], &plain()).unwrap();
        let whole = named.whole().to_owned();
        let both = with_outputs(Some(named.clone()), &names(2), 10).unwrap();
        assert_eq!(
            both.whole(),
            format!("{whole} · outputs of ! ls, ! ls go with it")
        );
        assert!(
            both.at(cells_of(&whole) + 25)
                .ends_with(" · 2 outputs go with it")
        );
        // A narrow form that no longer tells the place does not with an output either.
        assert_eq!(named.tells(12), both.tells(12 + 25));
        assert_eq!(with_outputs(Some(named.clone()), &[], 10), Some(named));
        assert!(
            with_outputs(None, &names(1), MAX_MESSAGE + 1)
                .unwrap()
                .warns
        );
        let stops = with_outputs(Some(Attaches::warning("No file")), &names(1), 10);
        assert_eq!(stops.unwrap().whole(), "No file");
    }

    #[test]
    fn an_output_is_said_after_the_files_the_session_reads() {
        let files = [named("/work/a.rs", Ok(Some(10)))];
        let draft = Draft {
            files: &files,
            ..plain()
        };
        let read = attaches(&vec![], &draft).unwrap();
        let both = with_outputs(Some(read.clone()), &["! ls".to_owned()], 10).unwrap();
        assert_eq!(
            both.whole(),
            format!("{} · output of ! ls goes with it", read.whole())
        );
        assert!(both.tells(cells_of(both.whole())));
        // Where the file's name does not fit, neither tells what goes.
        assert_eq!(read.tells(9), both.tells(9 + 24));
    }
}
