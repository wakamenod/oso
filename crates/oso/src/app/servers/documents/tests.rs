//! Tests of which file is named to a server as the one that starts it (ADR 0356).
//!
//! Must not depend on: the window system, a server or the file system.

use std::path::PathBuf;
use std::time::SystemTime;

use oso_core::buffer::{Baseline, FileStamp};
use oso_core::display_map::TabWidth;
use oso_core::load::decode_all;

use super::*;

#[test]
fn objective_c_is_named_by_its_file() {
    for (name, language) in [
        ("Tide.m", "objective-c"),
        ("TIDE.M", "objective-c"),
        ("Tide.mm", "objective-cpp"),
        ("Tide.h", "objective-cpp"),
    ] {
        let path = std::path::Path::new(name);
        assert_eq!(language_id(Mode::ObjectiveC, path), language, "{name}");
    }
}

#[test]
fn an_ocaml_interface_is_named_apart() {
    for (name, language) in [
        ("tide.ml", "ocaml"),
        ("tide.mli", "ocaml.interface"),
        ("TIDE.MLI", "ocaml.interface"),
        (".ocamlinit", "ocaml"),
    ] {
        let path = std::path::Path::new(name);
        assert_eq!(language_id(Mode::Ocaml, path), language, "{name}");
    }
}

/// A buffer visiting `name` in a project, loaded, its file on the disk if `there`.
fn visited(name: &str, there: bool) -> Buffer {
    let root = if cfg!(windows) { "C:/w" } else { "/w" };
    let path = PathBuf::from(format!("{root}/{name}"));
    let mut buffer = Buffer::visiting(path.clone());
    buffer.judge_secret(Some(std::slice::from_ref(&path)));
    buffer.apply_load(decode_all(b"class App {}\n", TabWidth::default()));
    buffer.set_baseline(Baseline {
        location: path,
        file: there.then_some(FileStamp {
            modified: SystemTime::UNIX_EPOCH,
            len: 13,
            mode: 0o644,
            identity: None,
        }),
    });
    buffer
}

#[test]
fn a_server_is_told_only_of_a_file_on_the_disk_that_it_may_have() {
    let named = uri_to_start_from(&visited("App.java", true));
    assert!(named.is_some_and(|uri| uri.ends_with("/w/App.java")));
    let new = visited("App.java", false);
    assert_eq!(uri_to_start_from(&new), None, "one not saved yet");
    assert!(
        uri_to_send(&new).is_some(),
        "though its text goes to the server"
    );
    let secret = visited(".env", true);
    assert!(secret.is_secret());
    assert_eq!(uri_to_start_from(&secret), None);
}
