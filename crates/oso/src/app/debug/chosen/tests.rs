//! What a program gets of the person's settings, and what is said of it.
//!
//! Must not depend on: oso's own environment or configuration.

use std::fs;
use std::os::unix::ffi::OsStringExt as _;

use super::*;
use crate::config::DebugProject;

fn chosen(env: &[&str], real_types: bool) -> Chosen {
    Chosen {
        own_adapter: false,
        env: env.iter().map(|&name| name.to_owned()).collect(),
        real_types,
    }
}

/// Variables: one of text, one that is not UTF-8, and no other.
fn of(name: &str) -> Option<OsString> {
    match name {
        "URL" => Some("db://secret=1".into()),
        "BYTES" => Some(OsString::from_vec(vec![b'a', 0xff])),
        _ => None,
    }
}

fn plain() -> Launch {
    Launch::lldb(Path::new("/w/prog"), &[], Path::new("/w")).unwrap()
}

#[test]
fn a_program_gets_the_named_variables_that_oso_has_and_no_value_is_said() {
    let env = chosen(&["URL", "BYTES", "NONE"], false);
    assert!(env.applied(plain(), None, of) == plain().with_variable("URL", "db://secret=1"));
    let said = env.said(of);
    assert_eq!(
        said,
        [
            "Of your shell's variables only these are passed to it: URL",
            "Not passed, as oso does not have them: NONE",
            "Not passed, as they are not UTF-8: BYTES",
        ]
    );
    assert!(!format!("{env:?}{:?}", said).contains("secret"));
    assert_eq!(env.inherited(of), ["URL"]);
    // One that oso sets itself is oso's.
    assert!(env.applied(plain(), Some("URL"), of) == plain());
}

#[test]
fn with_nothing_chosen_the_start_is_as_ever_and_real_types_are_told_of() {
    let none = Chosen::default();
    assert!(none.applied(plain(), None, of) == plain());
    assert_eq!(
        none.said(of),
        ["The variables of your shell are not passed to it."]
    );
    let real = chosen(&[], true);
    assert!(real.applied(plain(), None, of) == plain().with_real_types());
    assert!(plain() != plain().with_real_types());
    assert_eq!(real.said(of)[1], REAL_TYPES);
}

#[test]
fn a_project_s_entry_is_for_that_project_alone() {
    let dir = std::env::temp_dir().join(format!("oso-debug-chosen-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for name in ["shop", "other"] {
        fs::create_dir_all(dir.join(name)).unwrap();
    }
    let settings = Settings {
        debug: DebugSettings {
            lldb_dap: OwnAdapter::At("/opt/lldb-dap".into()),
            dlv: OwnAdapter::Found,
            debugpy: OwnAdapter::Found,
            projects: vec![DebugProject {
                root: dir.join("shop").to_str().unwrap().into(),
                env: vec!["URL".into()],
                real_types: true,
            }],
        },
        trusted: Vec::new(),
    };
    let own_adapter = true;
    let shop = Chosen {
        own_adapter,
        ..chosen(&["URL"], true)
    };
    assert_eq!(settings.of(&dir.join("shop"), Adapter::Lldb), shop);
    let other = Chosen {
        own_adapter,
        ..Chosen::default()
    };
    assert_eq!(settings.of(&dir.join("other"), Adapter::Lldb), other);
    // A Go program has its own adapter, which looks for no real types.
    assert_eq!(
        settings.of(&dir.join("shop"), Adapter::Delve),
        chosen(&["URL"], false)
    );
    fs::remove_dir_all(&dir).unwrap();
}
