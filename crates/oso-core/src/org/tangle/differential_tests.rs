//! Each encoder against Emacs's own tables, code point by code point: for every character,
//! oso writes the bytes Emacs writes, or refuses it. Development only: the tables come from
//! `fixtures/coding-tables.el` run with `emacs -Q`, are read from the directory
//! `OSO_CODING_TABLES` and are not committed.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::collections::HashMap;
use std::path::Path;

use super::coding::{Charset, Coding, Eol, encode};

/// The table file and the charset of each coding checked.
const CODINGS: [(&str, Charset); 5] = [
    ("latin-1.tsv", Charset::Latin1),
    ("euc-jp.tsv", Charset::EucJp),
    ("shift_jis.tsv", Charset::ShiftJis),
    ("cp932.tsv", Charset::Cp932),
    ("iso-2022-jp.tsv", Charset::Iso2022Jp),
];

/// The bytes Emacs writes each code point as, from a table.
fn table(path: &Path) -> HashMap<u32, Vec<u8>> {
    let text = std::fs::read_to_string(path).expect("a table");
    text.lines()
        .map(|line| {
            let (point, hex) = line.split_once('\t').expect("a tab");
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
                .collect();
            (u32::from_str_radix(point, 16).expect("a code point"), bytes)
        })
        .collect()
}

#[test]
#[ignore = "development only: needs the tables in OSO_CODING_TABLES"]
#[expect(
    clippy::disallowed_macros,
    reason = "reports how much Emacs writes that oso refuses"
)]
fn every_code_point_is_written_as_emacs_writes_it_or_refused() {
    let Some(dir) = std::env::var_os("OSO_CODING_TABLES") else {
        panic!("set OSO_CODING_TABLES to the tables' directory");
    };
    for (file, charset) in CODINGS {
        let emacs = table(&Path::new(&dir).join(file));
        let coding = Coding {
            charset,
            eol: Eol::Lf,
        };
        let mut wrong = Vec::new();
        let mut refused = 0;
        for c in (0..=0x10_ffff).filter_map(char::from_u32) {
            match (encode(&c.to_string(), coding), emacs.get(&u32::from(c))) {
                (Some(ours), Some(theirs)) if ours == *theirs => {}
                (None, Some(_)) => refused += 1,
                (None, None) => {}
                (ours, theirs) => {
                    wrong.push(format!("U+{:04X}: {ours:02X?} {theirs:02X?}", u32::from(c)))
                }
            }
        }
        eprintln!(
            "{file}: {} written as Emacs does, {refused} refused",
            emacs.len() - refused
        );
        assert!(wrong.is_empty(), "{file}:\n{}", wrong.join("\n"));
    }
}
