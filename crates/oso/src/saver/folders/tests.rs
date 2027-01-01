//! Tests of the folders a save makes for a snippet (ADR 0383): whose they are, and what is never made.
//!
//! Must not depend on: the app; these save into folders of their own.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::super::tests::{Scratch, job};
use super::super::{SaveError, SaveReport, run_making};

/// Saves `rust/tfn` in `config`'s folder of snippets.
fn save(config: &Path) -> SaveReport {
    let all = config.join("snippets");
    let file = all.join("rust/tfn");
    let folders = [config.to_path_buf(), all.clone(), all.join("rust")];
    run_making(job(&file, "text\n"), &folders)
}

fn scratch(test: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(test);
    let config = scratch.path().join("oso");
    fs::create_dir(&config).unwrap();
    (scratch, config)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn refused(report: &SaveReport) -> String {
    match &report.outcome {
        Err(SaveError::Io(e)) => e.to_string(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_missing_folders_are_made_for_the_person_alone() {
    let (_scratch, config) = scratch("folders-made");
    assert!(save(&config).wrote());
    let all = config.join("snippets");
    assert_eq!(fs::read_to_string(all.join("rust/tfn")).unwrap(), "text\n");
    assert_eq!((mode(&all), mode(&all.join("rust"))), (0o700, 0o700));
}

#[test]
fn a_folder_there_already_keeps_its_mode() {
    let (_scratch, config) = scratch("folders-there");
    let all = config.join("snippets");
    fs::create_dir(&all).unwrap();
    fs::set_permissions(&all, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(save(&config).wrote());
    assert_eq!((mode(&all), mode(&all.join("rust"))), (0o755, 0o700));
}

#[test]
fn through_a_link_they_are_made_where_it_leads() {
    let (scratch, config) = scratch("folders-linked");
    let linked = scratch.path().join("linked");
    symlink(&config, &linked).unwrap();
    assert!(save(&linked).wrote());
    assert!(config.join("snippets/rust/tfn").is_file());

    let (scratch, config) = self::scratch("folders-kept");
    let kept = scratch.path().join("kept");
    fs::create_dir(&kept).unwrap();
    symlink(&kept, config.join("snippets")).unwrap();
    assert!(save(&config).wrote());
    assert!(kept.join("rust/tfn").is_file());
}

#[test]
fn a_link_that_leads_nowhere_makes_nothing_and_says_so() {
    let (scratch, config) = scratch("folders-dangling");
    let gone = scratch.path().join("gone");
    symlink(&gone, config.join("snippets")).unwrap();
    assert_eq!(
        refused(&save(&config)),
        "snippets is a link that leads nowhere"
    );
    assert!(!gone.exists());

    let linked = scratch.path().join("linked");
    symlink(&gone, &linked).unwrap();
    assert_eq!(
        refused(&save(&linked)),
        "linked is a link that leads nowhere"
    );
    assert!(!gone.exists());
}

#[test]
fn config_toml_s_folder_is_made_and_none_above_it() {
    let (scratch, _) = scratch("folders-missing");
    let missing = scratch.path().join("missing");
    assert!(save(&missing).wrote());
    assert_eq!(mode(&missing), 0o700);
    assert!(missing.join("snippets/rust/tfn").is_file());

    let above = scratch.path().join("above");
    let said = refused(&save(&above.join("oso")));
    assert_eq!(said, "the folder that oso goes in does not exist");
    assert!(!above.exists());
}

#[test]
fn none_is_made_in_place_of_a_file() {
    let (_scratch, config) = scratch("folders-file");
    fs::write(config.join("snippets"), "a file").unwrap();
    assert_eq!(refused(&save(&config)), "snippets is no folder");
}
