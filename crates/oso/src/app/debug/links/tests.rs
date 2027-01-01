//! Programs' files made here byte by byte: which of them load the runtime of Objective-C.
//!
//! Must not depend on: a compiler or a process.

use proptest::prelude::*;

use super::*;

/// An entry that names the library `name`, of the kind `kind`.
fn entry(kind: u32, name: &str) -> Vec<u8> {
    let long = (24 + name.len() + 1).next_multiple_of(8);
    let mut entry: Vec<u8> = [kind, u32::try_from(long).unwrap(), 24, 0, 0, 0]
        .iter()
        .flat_map(|number| number.to_le_bytes())
        .collect();
    entry.extend(name.as_bytes());
    entry.resize(long, 0);
    entry
}

/// A program for one kind of processor with `entries`.
fn program(entries: &[Vec<u8>]) -> Vec<u8> {
    let said = entries.concat();
    let count = u32::try_from(entries.len()).unwrap();
    let long = u32::try_from(said.len()).unwrap();
    let head = [ONE, 0x0100_000c, 0, 2, count, long, 0, 0];
    let mut file: Vec<u8> = (head.iter())
        .flat_map(|number| number.to_le_bytes())
        .collect();
    file.extend(said);
    file
}

/// `uses_objc` of a file with `bytes`.
fn of(bytes: &[u8]) -> bool {
    let at = std::env::temp_dir().join(format!(
        "oso-links-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&at, bytes).unwrap();
    let uses = uses_objc(&at);
    std::fs::remove_file(&at).unwrap();
    uses
}

const SYSTEM: &str = "/usr/lib/libSystem.B.dylib";
const OBJC: &str = "/usr/lib/libobjc.A.dylib";

#[test]
fn a_program_uses_objective_c_if_it_loads_its_runtime() {
    let other = entry(0x19, "__TEXT");
    for kind in LOADS {
        assert!(of(&program(&[
            other.clone(),
            entry(0xc, SYSTEM),
            entry(kind, OBJC)
        ])));
    }
    let c = program(&[other.clone(), entry(0xc, SYSTEM)]);
    assert!(!of(&c));
    // Its name in an entry of another kind, a longer name, and one cut off.
    for entries in [
        entry(0x1d, OBJC),
        entry(0xc, "/usr/lib/libobjc.A.dylib2"),
        entry(0xc, "/usr/lib/libobjc"),
    ] {
        assert!(!of(&program(&[entries])));
    }
}

#[test]
fn one_for_several_processors_does_if_one_of_them_does() {
    let parts = [program(&[entry(0xc, SYSTEM)]), program(&[entry(0xc, OBJC)])];
    let both = |parts: &[Vec<u8>]| {
        let mut file: Vec<u8> = [SEVERAL, 2].iter().flat_map(|n| n.to_be_bytes()).collect();
        let mut at = 8 + 2 * PART;
        for part in parts {
            let long = u32::try_from(part.len()).unwrap();
            let told = [1, 0, u32::try_from(at).unwrap(), long, 0];
            file.extend(told.iter().flat_map(|n| n.to_be_bytes()));
            at += part.len();
        }
        file.extend(parts.concat());
        file
    };
    assert!(of(&both(&parts)));
    assert!(!of(&both(&[parts[0].clone(), parts[0].clone()])));
}

#[test]
fn what_is_no_such_file_does_not() {
    assert!(!uses_objc(Path::new("/nothing/is/here")));
    let whole = program(&[entry(0xc, OBJC)]);
    for bytes in [
        &b""[..],
        b"#!/bin/sh\n",
        b"\x7fELF",
        &whole[..HEAD],
        &whole[..whole.len() - 1],
    ] {
        assert!(!of(bytes), "{bytes:?}");
    }
    // An entry that says that it is longer than the file, or no longer than nothing.
    for long in [u32::MAX, 0] {
        let mut wrong = whole.clone();
        wrong[HEAD + 4..HEAD + 8].copy_from_slice(&long.to_le_bytes());
        assert!(!of(&wrong));
    }
    let mut huge = whole;
    huge[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(!of(&huge));
}

proptest! {
    #[test]
    fn any_entries_are_read_to_their_end(said in prop::collection::vec(any::<u8>(), 0..200)) {
        names_it(&said);
    }
}
