//! Replays Emacs's recorded behaviour through the [`Dispatcher`] (ADR 0273): each probe of
//! `emacs_probes/probes.txt`, keys on a text, must leave point, the mark, whether the region
//! shows and the text as `emacs -Q --batch` left them in `emacs_probes/recorded.json`, which
//! `just emacs-probes` writes. Where oso differs on purpose, a row of
//! `emacs_probes/divergences.txt` names the probe, the ADR that accepts the difference and the
//! one field that differs; a row that no longer holds fails as a difference does. No Emacs is
//! needed here.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::kill::FromClipboard;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::ViewSize;
use serde_json::Value;

use super::Dispatcher;
use super::motion_tests::{drain, text};

const PROBES: &str = include_str!("emacs_probes/probes.txt");
const RECORDED: &str = include_str!("emacs_probes/recorded.json");
const DIVERGENCES: &str = include_str!("emacs_probes/divergences.txt");

/// Where point is marked in a probe's text, as Emacs's manuals mark it.
const POINT: &str = "-!-";
/// Where the mark is.
const MARK: &str = "-m-";

/// The file name a probe without one has: Fundamental mode in both editors.
const NO_FILE: &str = "probe";

/// A batch Emacs's window, which the keys run in: 23 rows of 80 columns.
const VIEW: (usize, usize) = (23, 80);

/// What a probe starts from: its keys on its text, positions in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Probe {
    name: String,
    adr: Option<String>,
    file: String,
    keys: String,
    text: String,
    point: usize,
    mark: Option<usize>,
}

/// What the keys left, positions in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    point: usize,
    mark: Option<usize>,
    active: bool,
    text: String,
}

/// The fields a divergence names, each one way an outcome differs.
const FIELDS: [&str; 4] = ["point", "mark", "region", "text"];

impl Outcome {
    /// The fields in which `self` differs from `other`.
    fn differences(&self, other: &Self) -> BTreeSet<&'static str> {
        let differs = [
            self.point != other.point,
            self.mark != other.mark,
            self.active != other.active,
            self.text != other.text,
        ];
        FIELDS
            .into_iter()
            .zip(differs)
            .filter_map(|(field, differs)| differs.then_some(field))
            .collect()
    }
}

/// `text` without `marker`, and the character offset where it was.
fn take_marker(text: &str, marker: &str) -> Result<(String, Option<usize>), String> {
    let Some(at) = text.find(marker) else {
        return Ok((text.to_owned(), None));
    };
    if text[at + marker.len()..].contains(marker) {
        return Err(format!("{marker} twice"));
    }
    let without = format!("{}{}", &text[..at], &text[at + marker.len()..]);
    Ok((without, Some(text[..at].chars().count())))
}

/// The probes of `file`, in order, as `record.el` reads them.
fn parse_probes(file: &str) -> Result<Vec<Probe>, String> {
    struct Stanza<'a> {
        name: &'a str,
        fields: BTreeMap<&'a str, &'a str>,
        lines: Vec<&'a str>,
    }
    let mut stanzas: Vec<Stanza> = Vec::new();
    for line in file.lines() {
        if line.starts_with(';') || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("probe ") {
            stanzas.push(Stanza {
                name,
                fields: BTreeMap::new(),
                lines: Vec::new(),
            });
            continue;
        }
        let stanza = stanzas
            .last_mut()
            .ok_or_else(|| format!("a line outside a probe: {line}"))?;
        if line == "|" {
            stanza.lines.push("");
        } else if let Some(text) = line.strip_prefix("| ") {
            stanza.lines.push(text);
        } else if let Some((key @ ("adr" | "file" | "keys"), value)) = line.split_once(' ')
            && !value.is_empty()
        {
            if stanza.fields.insert(key, value).is_some() {
                return Err(format!("{}: `{key}` twice", stanza.name));
            }
        } else {
            return Err(format!("{}: not a probe's line: {line}", stanza.name));
        }
    }
    let mut names = BTreeSet::new();
    stanzas
        .into_iter()
        .map(|stanza| {
            let name = stanza.name;
            let well_named = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !well_named || !names.insert(name) {
                return Err(format!("{name}: not a name, or one taken"));
            }
            let marked = stanza.lines.join("\n");
            // Point first, so that the mark's offset is in the text without either marker,
            // as record.el reads them.
            let (unpointed, point) =
                take_marker(&marked, POINT).map_err(|e| format!("{name}: {e}"))?;
            let (text, mark) = take_marker(&unpointed, MARK).map_err(|e| format!("{name}: {e}"))?;
            let point = point.ok_or_else(|| format!("{name}: no {POINT}"))?;
            let point = match mark {
                Some(mark) if mark < point => point - MARK.chars().count(),
                _ => point,
            };
            let keys = stanza
                .fields
                .get("keys")
                .ok_or_else(|| format!("{name}: no keys"))?;
            Ok(Probe {
                name: name.to_owned(),
                adr: stanza.fields.get("adr").map(|adr| (*adr).to_owned()),
                file: stanza
                    .fields
                    .get("file")
                    .copied()
                    .unwrap_or(NO_FILE)
                    .to_owned(),
                keys: (*keys).to_owned(),
                text,
                point,
                mark,
            })
        })
        .collect()
}

/// What Emacs did, by probe, with what each started from, as `record.el` printed them.
fn parse_recorded(file: &str) -> Result<Vec<(Probe, Outcome)>, String> {
    let recorded: Value = serde_json::from_str(file).map_err(|e| e.to_string())?;
    let string = |value: &Value, key: &str| {
        value[key]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("no `{key}` in {value}"))
    };
    let offset = |value: &Value, key: &str| {
        value[key]
            .as_u64()
            .and_then(|at| usize::try_from(at).ok())
            .ok_or_else(|| format!("no `{key}` in {value}"))
    };
    let optional = |value: &Value, key: &str| match &value[key] {
        Value::Null => Ok(None),
        _ => offset(value, key).map(Some),
    };
    string(&recorded, "emacs")?;
    recorded["probes"]
        .as_array()
        .ok_or("no probes")?
        .iter()
        .map(|probe| {
            let result = &probe["result"];
            Ok((
                Probe {
                    name: string(probe, "name")?,
                    adr: None,
                    file: string(probe, "file")?,
                    keys: string(probe, "keys")?,
                    text: string(probe, "text")?,
                    point: offset(probe, "point")?,
                    mark: optional(probe, "mark")?,
                },
                Outcome {
                    point: offset(result, "point")?,
                    mark: optional(result, "mark")?,
                    active: result["active"]
                        .as_bool()
                        .ok_or_else(|| format!("no `active` in {result}"))?,
                    text: string(result, "text")?,
                },
            ))
        })
        .collect()
}

/// A row of the divergence list: a probe, the ADR that accepts its difference and the field
/// it differs in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Divergence {
    probe: String,
    adr: String,
    field: String,
}

fn parse_divergences(file: &str) -> Result<Vec<Divergence>, String> {
    file.lines()
        .filter(|line| !line.starts_with(';') && !line.trim().is_empty())
        .map(
            |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                [probe, adr, field] if FIELDS.contains(&field) => Ok(Divergence {
                    probe: probe.to_owned(),
                    adr: adr.to_owned(),
                    field: field.to_owned(),
                }),
                _ => Err(format!("not PROBE ADR FIELD: {line}")),
            },
        )
        .collect()
}

/// The byte offset of character `chars` in `text`.
fn byte_offset(text: &str, chars: usize) -> usize {
    text.char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .nth(chars)
        .expect("an offset inside the text")
}

/// The character offset of byte `at` in `text`.
fn char_offset(text: &str, at: usize) -> usize {
    text[..at].chars().count()
}

/// Runs `probe`'s keys through a [`Dispatcher`] on an editor with its text, one key at a
/// time, as Emacs runs a macro: isearch's jobs run after each, as Emacs searches before it
/// reads the next key, and a yank's read of the clipboard finds oso's own kill, as batch
/// Emacs has no clipboard and yanks its newest kill.
fn replay(probe: &Probe) -> Outcome {
    let mut buffer = Buffer::from_text(probe.file.clone(), &probe.text);
    buffer.set_mode(Mode::for_path(Path::new(&probe.file)));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(VIEW.0, VIEW.1));
    let start = Selection {
        cursor: byte_offset(&probe.text, probe.point),
        mark: probe.mark.map(|mark| byte_offset(&probe.text, mark)),
        goal: None,
    };
    editor.current_mut().0.selections =
        SelectionSet::from_parts(vec![start], 0).expect("one selection");
    let keys: KeySequence = probe
        .keys
        .parse()
        .unwrap_or_else(|e| panic!("{}: keys oso cannot read: {e:?}", probe.name));
    let mut dispatcher = Dispatcher::new();
    for key in keys.0 {
        dispatcher.handle_keys(&mut editor, [key]);
        drain(&mut editor);
        if dispatcher.take_clipboard_request().is_some() {
            dispatcher.clipboard_answered(&mut editor, &FromClipboard::Own);
        }
    }
    let after = text(&editor);
    let selections = &editor.current().0.selections;
    let primary = selections.primary();
    Outcome {
        point: char_offset(&after, primary.cursor),
        mark: primary.mark.map(|mark| char_offset(&after, mark)),
        active: selections.mark_active().is_active(),
        text: after,
    }
}

/// Whether ADR `number` is in `docs/dev/adr`.
fn adr_exists(number: &str) -> bool {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/adr");
    number.len() == 4
        && number.chars().all(|c| c.is_ascii_digit())
        && std::fs::read_dir(dir)
            .expect("the ADRs")
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&format!("{number}-")))
            })
}

/// Every reason the probes, the recording and the divergence list disagree, empty when they
/// agree: oso's outcomes come from `replay`.
fn problems(
    probes: &[Probe],
    recorded: &[(Probe, Outcome)],
    divergences: &[Divergence],
    replay: impl Fn(&Probe) -> Outcome,
) -> Vec<String> {
    let mut problems = Vec::new();
    let recorded: BTreeMap<&str, &(Probe, Outcome)> = recorded
        .iter()
        .map(|entry| (entry.0.name.as_str(), entry))
        .collect();
    let mut differing: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for probe in probes {
        if let Some(adr) = &probe.adr
            && !adr_exists(adr)
        {
            problems.push(format!("{}: no ADR {adr}", probe.name));
        }
        let Some((input, emacs)) = recorded.get(probe.name.as_str()) else {
            problems.push(format!(
                "{}: not recorded; run `just emacs-probes`",
                probe.name
            ));
            continue;
        };
        let as_recorded = Probe {
            adr: probe.adr.clone(),
            ..input.clone()
        };
        if &as_recorded != probe {
            problems.push(format!(
                "{}: changed since it was recorded; run `just emacs-probes`",
                probe.name
            ));
            continue;
        }
        let oso = replay(probe);
        let fields = oso.differences(emacs);
        for field in &fields {
            let listed = divergences
                .iter()
                .any(|row| row.probe == probe.name && row.field == *field);
            if !listed {
                problems.push(format!(
                    "{}: oso's {field} differs from Emacs's and no row of divergences.txt \
                     accepts it\n  keys {}\n  Emacs {emacs:?}\n  oso   {oso:?}",
                    probe.name, probe.keys
                ));
            }
        }
        if !fields.is_empty() {
            differing.insert(&probe.name, fields);
        }
    }
    let names: BTreeSet<&str> = probes.iter().map(|probe| probe.name.as_str()).collect();
    for name in recorded.keys().filter(|name| !names.contains(*name)) {
        problems.push(format!(
            "{name}: recorded but no longer a probe; run `just emacs-probes`"
        ));
    }
    let mut seen = BTreeSet::new();
    for row in divergences {
        let at = format!("divergences.txt: {} {} {}", row.probe, row.adr, row.field);
        if !seen.insert((&row.probe, &row.field)) {
            problems.push(format!("{at}: listed twice"));
        }
        if !adr_exists(&row.adr) {
            problems.push(format!("{at}: no ADR {}", row.adr));
        }
        if !names.contains(row.probe.as_str()) {
            problems.push(format!("{at}: no such probe; remove the row"));
        } else if !differing
            .get(row.probe.as_str())
            .is_some_and(|fields| fields.contains(row.field.as_str()))
        {
            problems.push(format!("{at}: oso now matches Emacs there; remove the row"));
        }
    }
    problems
}

#[test]
fn oso_does_what_emacs_did_but_where_an_adr_accepts_otherwise() {
    let probes = parse_probes(PROBES).expect("probes.txt");
    let recorded = parse_recorded(RECORDED).expect("recorded.json");
    let divergences = parse_divergences(DIVERGENCES).expect("divergences.txt");
    assert!(!probes.is_empty());
    let problems = problems(&probes, &recorded, &divergences, replay);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

mod format {
    use super::*;

    fn probe(name: &str, keys: &str, text: &str) -> Probe {
        Probe {
            name: name.to_owned(),
            adr: None,
            file: NO_FILE.to_owned(),
            keys: keys.to_owned(),
            text: text.to_owned(),
            point: 0,
            mark: None,
        }
    }

    #[test]
    fn a_stanza_gives_its_text_point_and_mark_in_characters() {
        let file =
            "; a comment\n\nprobe p-1\nadr 0229\nfile notes.org\nkeys C-f\n| é-m-ab\n| c-!-d\n|\n";
        let probes = parse_probes(file).unwrap();
        assert_eq!(
            probes,
            [Probe {
                name: "p-1".to_owned(),
                adr: Some("0229".to_owned()),
                file: "notes.org".to_owned(),
                keys: "C-f".to_owned(),
                text: "éab\ncd\n".to_owned(),
                point: 5,
                mark: Some(1),
            }]
        );
    }

    #[test]
    fn a_mark_after_point_leaves_points_offset() {
        let probes = parse_probes("probe p\nkeys C-f\n| a-!-b-m-c\n").unwrap();
        assert_eq!((probes[0].point, probes[0].mark), (1, Some(2)));
    }

    #[test]
    fn a_probe_without_point_keys_or_a_free_name_is_refused() {
        assert!(parse_probes("probe p\nkeys C-f\n| ab\n").is_err());
        assert!(parse_probes("probe p\n| -!-ab\n").is_err());
        assert!(parse_probes("probe p\nkeys a\n| -!-\nprobe p\nkeys a\n| -!-\n").is_err());
        assert!(parse_probes("probe P\nkeys a\n| -!-\n").is_err());
        assert!(parse_probes("probe p\nkeys a\n| -!--!-\n").is_err());
        assert!(parse_probes("keys a\n").is_err());
    }

    #[test]
    fn offsets_go_between_characters_and_bytes() {
        assert_eq!(byte_offset("aéb", 2), 3);
        assert_eq!(byte_offset("aéb", 3), 4);
        assert_eq!(char_offset("aéb", 3), 2);
    }

    /// The list must fail in each way it can go stale, or it proves nothing.
    #[test]
    fn a_difference_without_a_row_and_a_row_without_a_difference_both_fail() {
        let probes = [probe("p", "C-f", "ab")];
        let emacs = Outcome {
            point: 1,
            mark: None,
            active: false,
            text: "ab".to_owned(),
        };
        let recorded = [(probes[0].clone(), emacs.clone())];
        let row = |field: &str| Divergence {
            probe: "p".to_owned(),
            adr: "0229".to_owned(),
            field: field.to_owned(),
        };
        let same = |_: &Probe| emacs.clone();
        let moved = |_: &Probe| Outcome {
            point: 2,
            ..emacs.clone()
        };
        assert_eq!(
            problems(&probes, &recorded, &[], same),
            Vec::<String>::new()
        );
        assert_eq!(
            problems(&probes, &recorded, &[row("point")], moved),
            Vec::<String>::new()
        );
        // A difference no row accepts.
        assert_eq!(problems(&probes, &recorded, &[], moved).len(), 1);
        // A row whose probe now matches.
        assert_eq!(problems(&probes, &recorded, &[row("point")], same).len(), 1);
        // A row for another field than the one that differs: both fail.
        assert_eq!(problems(&probes, &recorded, &[row("text")], moved).len(), 2);
        // A row whose probe is gone, or whose ADR is.
        let gone = Divergence {
            probe: "q".to_owned(),
            ..row("point")
        };
        assert_eq!(problems(&probes, &recorded, &[gone], same).len(), 1);
        let no_adr = Divergence {
            adr: "9999".to_owned(),
            ..row("point")
        };
        assert_eq!(problems(&probes, &recorded, &[no_adr], moved).len(), 1);
    }

    #[test]
    fn a_probe_changed_or_dropped_since_the_recording_fails() {
        let probes = [probe("p", "C-f", "ab")];
        let emacs = Outcome {
            point: 1,
            mark: None,
            active: false,
            text: "ab".to_owned(),
        };
        let same = |_: &Probe| emacs.clone();
        let edited = [(probe("p", "C-b", "ab"), emacs.clone())];
        assert_eq!(problems(&probes, &edited, &[], same).len(), 1);
        assert_eq!(problems(&probes, &[], &[], same).len(), 1);
        let extra = [
            (probes[0].clone(), emacs.clone()),
            (probe("q", "C-f", "ab"), emacs.clone()),
        ];
        assert_eq!(problems(&probes, &extra, &[], same).len(), 1);
    }
}
