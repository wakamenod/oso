//! The `spaces` file: what is written is read back, a bad line is left out, another
//! instance's spaces are kept, the caps hold, and a file that may not be read is not replaced.
//! Its fuzz target: any bytes, and lines made from the format's parts, parse within the caps,
//! and what parses is written back the same (`PROPTEST_CASES=200000` for a long run).
//!
//! Must not depend on: `app`; these use a scratch directory of their own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use proptest::prelude::*;

use super::{FILE, Kept, MAX_SPACES, line, parse, parse_line, read, write};

/// The spaces alone of what `parse` reads.
fn parse_spaces(bytes: &[u8]) -> Vec<Stored> {
    parse(bytes).0
}
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::{Member, SpaceId, Stored};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "oso-spaces-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// oso's own directory in it, as the state directory gives it.
    fn oso(&self) -> PathBuf {
        self.0.join("oso")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn space(n: u8) -> Stored {
    Stored::of_repository(
        id(n),
        format!("space-{n}"),
        Member::at(Path::new("/src/oso")),
        1_794_512_815_000,
    )
}

/// What the file holds, which must have been read.
fn held(scratch: &Scratch) -> Vec<Stored> {
    match read(&scratch.oso()) {
        Kept::Read(spaces, _) => spaces,
        other => panic!("not read: {other:?}"),
    }
}

fn known(ids: &[u8]) -> HashSet<SpaceId> {
    ids.iter().map(|n| id(*n)).collect()
}

#[test]
fn what_is_written_is_read_back_and_no_file_is_none() {
    let scratch = Scratch::new("round");
    assert_eq!(
        read(&scratch.oso()),
        Kept::Missing,
        "no file: made from the sessions"
    );
    let mut full = space(1);
    full.description = "Login error message, ".repeat(20);
    full.display = "ログイン 👨\u{200D}👩\u{200D}👧".into();
    full.issue = "#123".into();
    full.members.push(Member {
        root: PathBuf::from("/src/front"),
        identity: Some(oso_core::project::DirIdentity::Device {
            device: 7,
            inode: 42,
        }),
        device: None,
    });
    full.directory = Some(PathBuf::from("/home/me/spaces/space-1"));
    full.directory_identity = Some(oso_core::project::DirIdentity::Device {
        device: 7,
        inode: 43,
    });
    full.archived = true;
    full.orchestrator = Some(SessionId::from_random([3; 16]));
    full.earlier = vec![SessionId::from_random([4; 16])];
    full.worktrees = vec![PathBuf::from("/src/oso/.claude/worktrees/x")];
    full.made_by = Some(crate::sessions::spaces::stored::MadeBy {
        name: "oso-2".into(),
        id: SessionId::from_random([5; 16]),
    });
    full.permanent = true;
    let spaces = [full, space(2)];
    write(&scratch.oso(), &spaces, &[], &known(&[1, 2])).unwrap();
    assert_eq!(
        read(&scratch.oso()),
        Kept::Read(spaces.to_vec(), Vec::new())
    );
    write(&scratch.oso(), &[], &[], &known(&[1, 2])).unwrap();
    assert_eq!(
        read(&scratch.oso()),
        Kept::Read(Vec::new(), Vec::new()),
        "an empty file is kept spaces"
    );
}

/// The session that made a space is read back only whole: a name that is plain text within its
/// bytes and an id oso writes; a line with any other `made_by` is no space (ADR 0265).
#[test]
fn a_space_s_maker_is_read_only_whole() {
    let line = |made_by: &str| {
        format!(
            r#"{{"id":"{}","name":"fix","created":1,"changed":2,"made_by":{made_by}}}"#,
            id(1).as_str()
        )
    };
    let maker = SessionId::from_random([5; 16]);
    let whole = line(&format!(r#"{{"name":"oso-2","id":"{}"}}"#, maker.as_str()));
    let back = parse_spaces(whole.as_bytes());
    let made_by = back[0].made_by.as_ref().unwrap();
    assert_eq!((made_by.name.as_str(), &made_by.id), ("oso-2", &maker));
    assert_eq!(parse_spaces(line("null").as_bytes())[0].made_by, None);
    let wrong = [
        r#""oso-2""#.to_owned(),
        r#"{"name":"oso-2"}"#.to_owned(),
        r#"{"name":"oso-2","id":"x"}"#.to_owned(),
        format!(r#"{{"name":"","id":"{}"}}"#, maker.as_str()),
        format!(r#"{{"name":"a\u202eb","id":"{}"}}"#, maker.as_str()),
        format!(
            r#"{{"name":"{}","id":"{}"}}"#,
            "n".repeat(256),
            maker.as_str()
        ),
    ];
    for made_by in wrong {
        assert!(
            parse_spaces(line(&made_by).as_bytes()).is_empty(),
            "{made_by}"
        );
    }
}

#[test]
fn another_instances_spaces_are_kept_and_ours_replace_theirs() {
    let scratch = Scratch::new("theirs");
    write(&scratch.oso(), &[space(1), space(2)], &[], &known(&[1, 2])).unwrap();
    let mut changed = space(2);
    changed.display = "renamed".into();
    // This instance knows 2 and 3, not 1.
    write(
        &scratch.oso(),
        &[changed.clone(), space(3)],
        &[],
        &known(&[2, 3]),
    )
    .unwrap();
    let back = held(&scratch);
    assert_eq!(back, [changed, space(3), space(1)]);
    // A space this instance knew and no longer has goes.
    write(&scratch.oso(), &[space(3)], &[], &known(&[1, 2, 3])).unwrap();
    assert_eq!(held(&scratch), [space(3)]);
}

#[test]
fn a_description_is_also_written_as_a_title_an_older_build_reads() {
    let mut long = space(1);
    long.description = "é".repeat(300);
    let written = line(&long).unwrap();
    let value: serde_json::Value = serde_json::from_str(&written).unwrap();
    let title = value["title"].as_str().unwrap();
    assert_eq!(
        title.len(),
        200,
        "within what a build before ADR 0159 reads"
    );
    assert_eq!(parse_line(written.as_bytes()), Some(long));
    // A line an older build wrote: its title is the description, and it has no display name.
    let old = format!(
        r#"{{"id":"{}","name":"fix","title":"Fix it","created":1,"changed":2}}"#,
        id(2).as_str()
    );
    let parsed = parse_line(old.as_bytes()).unwrap();
    assert_eq!(
        (parsed.description.as_str(), parsed.label()),
        ("Fix it", "fix")
    );
    // A display name that was not cleaned is cleaned, not refused: the space is kept.
    let forged = format!(
        r#"{{"id":"{}","name":"fix","display":"a\u202eb","created":1,"changed":2}}"#,
        id(3).as_str()
    );
    assert_eq!(parse_line(forged.as_bytes()).unwrap().display, "ab");
}

/// ADR 0204: a volume's identity is written under its own key and, with the device it was read
/// on, as the device and inode a build before ADR 0204 reads, which counts no more where both
/// are; a line such a build wrote reads as it did.
#[test]
fn a_volumes_identity_is_also_written_as_the_device_and_inode_an_older_build_reads() {
    use oso_core::project::DirIdentity;
    let uuid: [u8; 16] = std::array::from_fn(|at| u8::try_from(at).unwrap());
    let on_volume = |inode| DirIdentity::Volume {
        volume: uuid,
        inode,
    };
    let mut space = space(1);
    space.members.push(Member {
        root: PathBuf::from("/src/front"),
        identity: Some(on_volume(42)),
        device: Some(16_777_232),
    });
    space.members.push(Member {
        root: PathBuf::from("/src/back"),
        identity: Some(on_volume(44)),
        device: None,
    });
    space.directory = Some(PathBuf::from("/home/me/spaces/space-1"));
    space.directory_identity = Some(on_volume(43));
    space.directory_device = Some(16_777_232);
    let written = line(&space).unwrap();
    let value: serde_json::Value = serde_json::from_str(&written).unwrap();
    let volume = serde_json::json!({"uuid": "00010203-0405-0607-0809-0a0b0c0d0e0f", "inode": 43});
    assert_eq!(value["directory_volume"], volume);
    assert_eq!(
        value["directory_identity"],
        serde_json::json!([16_777_232, 43])
    );
    let front = &value["members"][1];
    assert_eq!(front["identity"], serde_json::json!([16_777_232, 42]));
    assert_eq!(front["volume"]["inode"], 42);
    assert!(
        value["members"][2].get("identity").is_none(),
        "no device known"
    );
    assert_eq!(parse_line(written.as_bytes()), Some(space.clone()));
    // What a build before ADR 0204 writes back of it: the device and inode alone.
    let mut old = value.clone();
    old.as_object_mut().unwrap().remove("directory_volume");
    let parsed = parse_line(old.to_string().as_bytes()).unwrap();
    let device = DirIdentity::Device {
        device: 16_777_232,
        inode: 43,
    };
    assert_eq!(
        (parsed.directory_identity, parsed.directory_device),
        (Some(device), None)
    );
    // A volume of another shape is no space.
    for bad in [
        serde_json::json!({"uuid": "00010203-0405-0607-0809-0a0b0c0d0e0f"}),
        serde_json::json!({"uuid": "00010203", "inode": 43}),
        serde_json::json!({"uuid": "00010203-0405-0607-0809-0a0b0c0d0e0f", "inode": -1}),
        serde_json::json!({"uuid": "00010203-0405-0607-0809-0a0b0c0d0e0f", "inode": 1, "x": 1}),
        serde_json::json!([1, 2]),
    ] {
        let mut forged = value.clone();
        forged["directory_volume"] = bad.clone();
        assert_eq!(parse_line(forged.to_string().as_bytes()), None, "{bad}");
    }
}

/// ADR 0285: a birth time is written under its own key beside the device and inode, which a
/// build before it reads alone; a line such a build wrote back reads as a device and inode.
#[test]
fn a_birth_time_is_written_beside_the_device_and_inode_an_older_build_reads() {
    use oso_core::project::DirIdentity;
    let born = |inode, born| DirIdentity::Born {
        device: 2049,
        inode,
        born,
    };
    let mut space = space(1);
    space.members.push(Member {
        root: PathBuf::from("/src/front"),
        identity: Some(born(42, 1_765_512_000_123_456_789)),
        device: None,
    });
    space.directory = Some(PathBuf::from("/home/me/spaces/space-1"));
    space.directory_identity = Some(born(43, 7));
    let written = line(&space).unwrap();
    let value: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(value["directory_identity"], serde_json::json!([2049, 43]));
    assert_eq!(value["directory_born"], serde_json::json!(7));
    let front = &value["members"][1];
    assert_eq!(front["identity"], serde_json::json!([2049, 42]));
    assert_eq!(
        front["born"],
        serde_json::json!(1_765_512_000_123_456_789_u64)
    );
    assert!(value.get("directory_volume").is_none());
    assert_eq!(parse_line(written.as_bytes()), Some(space.clone()));
    // What a build before ADR 0285 writes back of it: the device and inode alone.
    let mut old = value.clone();
    old.as_object_mut().unwrap().remove("directory_born");
    let parsed = parse_line(old.to_string().as_bytes()).unwrap();
    let device = DirIdentity::Device {
        device: 2049,
        inode: 43,
    };
    assert_eq!(
        (parsed.directory_identity, parsed.directory_device),
        (Some(device), None)
    );
    // A birth time of another shape, or beside a volume, is no space.
    for bad in [
        serde_json::json!(-1),
        serde_json::json!("7"),
        serde_json::json!(1.5),
        serde_json::json!([7]),
    ] {
        let mut forged = value.clone();
        forged["directory_born"] = bad.clone();
        assert_eq!(parse_line(forged.to_string().as_bytes()), None, "{bad}");
    }
    let mut forged = value.clone();
    forged["directory_volume"] =
        serde_json::json!({"uuid": "00010203-0405-0607-0809-0a0b0c0d0e0f", "inode": 43});
    assert_eq!(parse_line(forged.to_string().as_bytes()), None);
}

#[test]
fn a_bad_line_is_left_out_and_the_rest_read() {
    let good = format!(
        r#"{{"id":"{}","name":"ok","members":[{{"root":"/r"}}],"created":1,"changed":2}}"#,
        id(1).as_str()
    );
    let bad = [
        format!(
            r#"{{"id":"{}","name":"Not A Slug","created":1,"changed":2}}"#,
            id(2).as_str()
        ),
        format!(
            r#"{{"id":"{}","name":"rel","members":[{{"root":"r"}}],"created":1,"changed":2}}"#,
            id(3).as_str()
        ),
        format!(
            r#"{{"id":"{}","name":"t","title":"a\u001bb","created":1,"changed":2}}"#,
            id(4).as_str()
        ),
        r#"{"id":"short","name":"x","created":1,"changed":2}"#.to_owned(),
        format!(r#"{{"id":"{}","name":"n","created":1}}"#, id(5).as_str()),
        format!(
            r#"{{"id":"{}","name":"i","directory_identity":[1],"created":1,"changed":2}}"#,
            id(6).as_str()
        ),
        "not json".to_owned(),
    ];
    for line in &bad {
        assert_eq!(parse_line(line.as_bytes()), None, "{line}");
    }
    let parsed = parse_line(good.as_bytes()).unwrap();
    assert_eq!(parsed.members, [Member::at(Path::new("/r"))]);
    assert_eq!((parsed.description.as_str(), parsed.archived), ("", false));
    let scratch = Scratch::new("bad");
    let dir = oso_platform::privacy::PrivateDir::open(scratch.oso()).unwrap();
    let text = format!("{}\n{good}\n", bad.join("\n"));
    std::fs::write(dir.path().join(FILE), text).unwrap();
    let back = held(&scratch);
    assert_eq!(back.len(), 1);
}

#[test]
fn at_most_the_cap_is_written() {
    let scratch = Scratch::new("cap");
    let many: Vec<Stored> = (0..=MAX_SPACES)
        .map(|n| {
            let mut bytes = [0u8; 16];
            bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
            Stored::of_repository(
                SpaceId::from_random(bytes),
                format!("s{n}"),
                Member::at(Path::new("/r")),
                1,
            )
        })
        .collect();
    write(&scratch.oso(), &many, &[], &HashSet::new()).unwrap();
    assert_eq!(held(&scratch).len(), MAX_SPACES);
}

#[test]
fn a_file_that_may_not_be_read_is_not_replaced() {
    let scratch = Scratch::new("refused");
    let dir = oso_platform::privacy::PrivateDir::open(scratch.oso()).unwrap();
    let file = dir.path().join(FILE);
    std::fs::write(&file, "x".repeat(600 * 1024)).unwrap();
    assert_eq!(
        read(&scratch.oso()),
        Kept::Refused,
        "refused, and not made again"
    );
    assert!(write(&scratch.oso(), &[space(1)], &[], &known(&[1])).is_err());
    assert_eq!(std::fs::metadata(&file).unwrap().len(), 600 * 1024);
}

/// A value the format might hold, or not: strings of every kind, numbers, paths, ids.
fn field() -> impl Strategy<Value = serde_json::Value> {
    use serde_json::json;
    prop_oneof![
        any::<String>().prop_map(|text| json!(text)),
        "[a-z0-9-]{0,60}".prop_map(|text| json!(text)),
        "/[ -~]{0,40}".prop_map(|text| json!(text)),
        "[0-9a-f]{30,34}".prop_map(|text| json!(text)),
        any::<u64>().prop_map(|n| json!(n)),
        any::<bool>().prop_map(|b| json!(b)),
        Just(json!(null)),
        prop::collection::vec("/[a-z/]{0,20}", 0..20).prop_map(|paths| json!(paths)),
        prop::collection::vec(any::<u64>(), 0..3).prop_map(|pair| json!(pair)),
    ]
}

/// A line made from the format's keys, each with some value.
fn made_line() -> impl Strategy<Value = String> {
    let keys = [
        "id",
        "name",
        "title",
        "description",
        "display",
        "issue",
        "members",
        "directory",
        "directory_identity",
        "directory_volume",
        "directory_born",
        "archived",
        "orchestrator",
        "earlier",
        "worktrees",
        "created",
        "changed",
        "made_by",
    ];
    prop::collection::vec((prop::sample::select(keys.to_vec()), field()), 0..14).prop_map(|pairs| {
        let object: serde_json::Map<String, serde_json::Value> = pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        serde_json::Value::Object(object).to_string()
    })
}

fn check_parsed(bytes: &[u8]) -> Result<(), TestCaseError> {
    let spaces = parse_spaces(bytes);
    prop_assert!(spaces.len() <= MAX_SPACES);
    for space in &spaces {
        prop_assert!(space.name.len() <= crate::sessions::spaces::stored::MAX_NAME);
        prop_assert!(
            space
                .description
                .chars()
                .all(crate::sessions::spaces::stored::is_plain)
        );
        prop_assert_eq!(
            crate::sessions::spaces::stored::clean_display(&space.display),
            space.display.clone()
        );
        let written = line(space).expect("a parsed space is written");
        let back = parse_line(written.as_bytes());
        prop_assert_eq!(back.as_ref(), Some(space));
    }
    Ok(())
}

proptest! {
    #[test]
    fn any_bytes_as_the_spaces_file_are_refused_or_read(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        check_parsed(&bytes)?;
    }

    #[test]
    fn made_lines_are_refused_or_read_back_the_same(lines in prop::collection::vec(made_line(), 0..8)) {
        check_parsed(lines.join("\n").as_bytes())?;
    }
}

#[test]
fn of_a_space_both_instances_have_the_one_changed_last_is_kept() {
    let scratch = Scratch::new("newer");
    let mut theirs = space(1);
    theirs.changed += 10;
    theirs.display = "theirs".into();
    write(&scratch.oso(), &[theirs.clone()], &[], &known(&[1])).unwrap();
    // A stale copy does not bring back what the other changed.
    write(&scratch.oso(), &[space(1)], &[], &known(&[1])).unwrap();
    assert_eq!(held(&scratch), [theirs.clone()]);
    let mut ours = theirs;
    ours.changed += 1;
    ours.display = "ours".into();
    write(&scratch.oso(), &[ours.clone()], &[], &known(&[1])).unwrap();
    assert_eq!(held(&scratch), [ours]);
}

#[test]
fn a_space_too_large_for_the_file_is_left_out_and_the_rest_kept() {
    let scratch = Scratch::new("large");
    let mut large = space(1);
    let long = format!("/{}", "w".repeat(4000));
    large.worktrees = (0..150)
        .map(|n| PathBuf::from(format!("{long}{n}")))
        .collect();
    write(&scratch.oso(), &[large, space(2)], &[], &known(&[1, 2])).unwrap();
    assert_eq!(held(&scratch), [space(2)]);
}

/// A permanent mark is written only when set, read back, and a line whose mark is not a
/// boolean is no space (ADR 0275).
#[test]
fn a_permanent_mark_is_written_only_when_set() {
    let plain = line(&space(1)).unwrap();
    assert!(!plain.contains("permanent"), "{plain}");
    let mut marked = space(1);
    marked.permanent = true;
    let text = line(&marked).unwrap();
    assert!(text.contains("\"permanent\":true"), "{text}");
    assert!(parse_spaces(text.as_bytes())[0].permanent);
    assert!(!parse_spaces(plain.as_bytes())[0].permanent);
    let wrong = text.replace("\"permanent\":true", "\"permanent\":\"yes\"");
    assert!(parse_spaces(wrong.as_bytes()).is_empty());
}

/// A deleted space's line keeps its slug and drops the space, from this instance's write and
/// from another's that still has it (ADR 0275, Q8-3).
#[test]
fn a_deleted_space_stays_out_and_keeps_its_slug() {
    use crate::sessions::spaces::deleted::Deleted;
    let scratch = Scratch::new("deleted");
    write(&scratch.oso(), &[space(1), space(2)], &[], &known(&[1, 2])).unwrap();
    let gone = Deleted {
        id: space(1).id,
        slug: space(1).name,
        on: 5,
    };
    write(
        &scratch.oso(),
        &[space(2)],
        std::slice::from_ref(&gone),
        &known(&[1, 2]),
    )
    .unwrap();
    assert_eq!(
        read(&scratch.oso()),
        Kept::Read(vec![space(2)], vec![gone.clone()])
    );
    // Another instance still has it, and knows of no deletion: it does not come back.
    write(&scratch.oso(), &[space(1), space(2)], &[], &known(&[1, 2])).unwrap();
    assert_eq!(read(&scratch.oso()), Kept::Read(vec![space(2)], vec![gone]));
    // A line that is half a deleted space's holds nothing.
    let (spaces, deleted) = parse(br#"{"deleted":"x","slug":"a","on":1}"#);
    assert!(spaces.is_empty() && deleted.is_empty());
}
