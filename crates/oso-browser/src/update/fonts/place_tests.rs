//! The tests of fonts placed in a scratch folder, or none of them, and of what a crash leaves.
//!
//! Must not depend on: the network, the keychain or the person's fonts folder.

use std::cell::Cell;

use super::super::tests::{FILES, Home, bytes_of, unpacked};
use super::*;

const NAMES: [&str; 4] = [
    ".oso-font-00000000000000000000000000000001.part",
    ".oso-font-00000000000000000000000000000002.part",
    ".oso-font-00000000000000000000000000000003.part",
    ".oso-font-00000000000000000000000000000004.part",
];

/// The state a crash leaves: the record, and whatever `folder` holds then.
fn crashed(home: &Home, folder: &str) {
    let entry = Entry {
        folder: folder.to_owned(),
        names: NAMES.map(str::to_owned).to_vec(),
    };
    write_record(&home.browser, [&entry]).unwrap();
}

#[test]
fn a_font_that_was_there_with_the_same_bytes_survives_a_failure_and_a_stop() {
    let home = Home::new("same");
    let (root, package) = unpacked(&home);
    let folder = Folder::open(&home.folder).unwrap();
    fs::write(home.folder.join(FILES[1]), bytes_of(FILES[1])).unwrap();
    assert_eq!(
        folder.check_names(&package),
        Ok([false, true, false, false])
    );
    // The last font cannot be read, after two were copied.
    fs::rename(root.join(FILES[3]), root.join("away")).unwrap();
    let said = folder.place(&home.browser, &package, &root, &|| false);
    assert!(said.unwrap_err().contains("T.otf could not be written"));
    assert_eq!(home.names(), [FILES[1]]);
    assert!(home.is_clean());
    fs::rename(root.join("away"), root.join(FILES[3])).unwrap();
    // Stopped when all are copied and none is renamed yet.
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() == 4
    };
    let ended = folder.place(&home.browser, &package, &root, &stop);
    assert_eq!(ended, Ok(Placed::Stopped));
    assert_eq!(home.names(), [FILES[1]]);
    assert!(home.is_clean());
    let ended = folder.place(&home.browser, &package, &root, &|| false);
    assert_eq!(ended, Ok(Placed::All));
    assert_eq!(home.names(), FILES);
}

#[test]
fn a_name_taken_during_the_install_is_not_overwritten_and_the_others_go() {
    let home = Home::new("race");
    let (root, package) = unpacked(&home);
    let folder = Folder::open(&home.folder).unwrap();
    // The person puts a file of the third font's name there while the fonts are copied.
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        if asked.get() == 5 {
            fs::write(home.folder.join(FILES[2]), "the person's").unwrap();
        }
        false
    };
    let said = folder.place(&home.browser, &package, &root, &stop);
    let said = said.unwrap_err();
    assert!(said.contains("T-Italic.otf came while"), "{said}");
    assert_eq!(home.names(), [FILES[2]]);
    let theirs = fs::read_to_string(home.folder.join(FILES[2])).unwrap();
    assert_eq!(theirs, "the person's");
    assert!(home.is_clean());
}

#[test]
fn undoing_leaves_a_file_that_took_a_placed_font_s_name() {
    let home = Home::new("undo");
    let (root, _) = unpacked(&home);
    let folder = Folder::open(&home.folder).unwrap();
    let mut run = Run {
        folder: &folder,
        temporary: Vec::new(),
        placed: Vec::new(),
    };
    for (temporary, file) in NAMES.iter().zip(FILES).take(2) {
        let id = run.copy(&root.join(file), temporary).unwrap();
        fs::rename(home.folder.join(temporary), home.folder.join(file)).unwrap();
        run.placed.push((file, id));
    }
    // Another program saves its own file over the first.
    fs::write(home.folder.join("new"), "theirs").unwrap();
    fs::rename(home.folder.join("new"), home.folder.join(FILES[0])).unwrap();
    assert!(run.undo());
    assert_eq!(home.names(), [FILES[0]]);
}

#[test]
fn after_a_crash_only_the_recorded_names_go_and_the_rest_is_installed() {
    let home = Home::new("crash");
    let (root, package) = unpacked(&home);
    let packages = [package];
    let folder = Folder::open(&home.folder).unwrap();
    crashed(&home, "T");
    // Two fonts were placed, one was half copied, and a name is something else's.
    for file in &FILES[..2] {
        fs::write(home.folder.join(file), bytes_of(file)).unwrap();
    }
    fs::write(home.folder.join(NAMES[2]), "hal").unwrap();
    fs::create_dir(home.folder.join(NAMES[3])).unwrap();
    let other = ".oso-font-0000000000000000000000000000000f.part";
    fs::write(home.folder.join(other), "not recorded").unwrap();
    assert!(has_record(&home.browser));
    let part = Ok(vec!["T Mono Square"]);
    assert_eq!(recover(&home.browser, &home.folder, &packages), part);
    assert_eq!(home.names(), [NAMES[3], other, FILES[0], FILES[1]]);
    // It counts as unfinished until an install ends well: also after one that fails.
    assert_eq!(recover(&home.browser, &home.folder, &packages), part);
    let ended = folder.place(&home.browser, &packages[0], &root, &|| true);
    assert_eq!(ended, Ok(Placed::Stopped));
    assert_eq!(recover(&home.browser, &home.folder, &packages), part);
    assert_eq!(home.names(), [NAMES[3], other, FILES[0], FILES[1]]);
    let ended = folder.place(&home.browser, &packages[0], &root, &|| false);
    assert_eq!(ended, Ok(Placed::All));
    assert!(!has_record(&home.browser));
    assert_eq!(recover(&home.browser, &home.folder, &packages), Ok(vec![]));
}

/// Another package, `U`, whose fonts hold the same bytes as `package`'s under other names.
fn another(home: &Home, package: &Package, root: &Path) -> (PathBuf, Package) {
    const OTHERS: [&str; 4] = ["U-Bold.otf", "U-BoldItalic.otf", "U-Italic.otf", "U.otf"];
    let other = home.path("made/U");
    fs::create_dir_all(&other).unwrap();
    let fonts = std::array::from_fn(|at| {
        let font = &package.fonts[at];
        fs::copy(root.join(font.file), other.join(OTHERS[at])).unwrap();
        Font {
            file: OTHERS[at],
            size: font.size,
            sha256: font.sha256,
        }
    });
    let package = Package {
        family: "U Mono Square",
        folder: "U",
        asset: 78,
        size: 0,
        sha256: "",
        fonts,
    };
    (other, package)
}

#[test]
fn a_family_cut_short_stays_unfinished_while_another_is_installed_stopped_or_cut_short() {
    let home = Home::new("two");
    let (root, first) = unpacked(&home);
    let (other_root, second) = another(&home, &first, &root);
    let packages = [first, second];
    let folder = Folder::open(&home.folder).unwrap();
    crashed(&home, "T");
    for file in &FILES[..2] {
        fs::write(home.folder.join(file), bytes_of(file)).unwrap();
    }
    let unfinished = || recover(&home.browser, &home.folder, &packages).unwrap();
    assert_eq!(unfinished(), ["T Mono Square"]);
    // Without a look first, as `place` alone must keep it too.
    for stop in [true, false] {
        let ended = folder.place(&home.browser, &packages[1], &other_root, &|| stop);
        let expected = if stop { Placed::Stopped } else { Placed::All };
        assert_eq!(ended, Ok(expected));
        assert_eq!(unfinished(), ["T Mono Square"], "stopped: {stop}");
    }
    // Both cut short: each is named, and each goes when its own install ends well.
    fs::remove_file(home.folder.join("U.otf")).unwrap();
    let mut entries = read_record(&home.browser).unwrap();
    entries.push(Entry::new("U").unwrap());
    write_record(&home.browser, &entries).unwrap();
    fs::write(home.folder.join(&entries[1].names[0]), "hal").unwrap();
    assert_eq!(unfinished(), ["T Mono Square", "U Mono Square"]);
    assert!(!home.folder.join(&entries[1].names[0]).exists());
    let ended = folder.place(&home.browser, &packages[0], &root, &|| false);
    assert_eq!(ended, Ok(Placed::All));
    assert_eq!(unfinished(), ["U Mono Square"]);
    let ended = folder.place(&home.browser, &packages[1], &other_root, &|| false);
    assert_eq!(ended, Ok(Placed::All));
    assert!(home.is_clean(), "no record is left");
}

#[test]
fn a_record_with_nothing_or_everything_placed_goes() {
    let home = Home::new("ended");
    let (_, package) = unpacked(&home);
    let packages = [package];
    // No fonts folder at all.
    crashed(&home, "T");
    assert_eq!(recover(&home.browser, &home.folder, &packages), Ok(vec![]));
    assert!(!has_record(&home.browser));
    // The crash came after the last rename.
    fs::create_dir(&home.folder).unwrap();
    for file in FILES {
        fs::write(home.folder.join(file), bytes_of(file)).unwrap();
    }
    crashed(&home, "T");
    assert_eq!(recover(&home.browser, &home.folder, &packages), Ok(vec![]));
    assert!(!has_record(&home.browser));
    assert_eq!(home.names(), FILES);
}

#[test]
fn a_record_that_names_anything_else_removes_nothing() {
    let home = Home::new("forged");
    let (_, package) = unpacked(&home);
    let packages = [package];
    fs::create_dir(&home.folder).unwrap();
    fs::write(home.folder.join("Mine.otf"), "x").unwrap();
    let good = [HEAD, "T", NAMES[0], NAMES[1], NAMES[2], NAMES[3]];
    for (at, line) in [
        (5, "Mine.otf"),
        (5, "../browser/lock"),
        (5, ".oso-font-0000000000000000000000000000000F.part"),
        (5, ".oso-font-01.part"),
        (0, "oso-font-install 2"),
        (5, ".oso-font-00000000000000000000000000000004.part\nU"),
    ] {
        let mut lines = good;
        lines[at] = line;
        fs::write(home.browser.join(RECORD), format!("{}\n", lines.join("\n"))).unwrap();
        let said = recover(&home.browser, &home.folder, &packages).unwrap_err();
        assert!(said.contains("not as oso writes it"), "{line}: {said}");
    }
    assert_eq!(home.names(), ["Mine.otf"]);
}

#[test]
fn a_linked_folder_is_used_if_the_person_owns_what_it_leads_to() {
    let home = Home::new("linked");
    let (root, package) = unpacked(&home);
    let real = home.path("elsewhere");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &home.folder).unwrap();
    let folder = Folder::open(&home.folder).unwrap();
    let ended = folder.place(&home.browser, &package, &root, &|| false);
    assert_eq!(ended, Ok(Placed::All));
    assert!(real.join(FILES[0]).is_file());
    // The system's own folder of fonts belongs to root.
    let said = Folder::open(Path::new("/System/Library/Fonts")).unwrap_err();
    assert!(said.contains("another user's folder"), "{said}");
}

#[test]
fn too_little_space_stops_it() {
    let home = Home::new("space");
    let (_, mut package) = unpacked(&home);
    let folder = Folder::open(&home.folder).unwrap();
    assert_eq!(folder.check_free(&package), Ok(()));
    package.fonts[0].size = u64::MAX / 4;
    let said = folder.check_free(&package).unwrap_err();
    assert!(said.contains("too little space"), "{said}");
}
