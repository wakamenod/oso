//! The tests of `[debug]` in [`parse`](super::parse) (ADR 0371).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use super::debug::{DebugProject, DebugSettings, OwnAdapter};
use super::tests::{Fixture, messages};

/// `text` as `[debug]`, and what is said of it.
fn read(text: &str) -> (DebugSettings, Vec<String>) {
    let loaded = Fixture::new().parse(text);
    let said = messages(&loaded);
    (loaded.settings.debug, said)
}

#[test]
fn an_adapter_and_projects_are_read() {
    let (debug, said) = read(
        r#"
[debug]
lldb-dap = "~/llvm/bin/lldb-dap"
dlv = "~/go/bin/dlv"
debugpy = "~/py/bin/debugpy-adapter"
[debug.projects."~/src/shop"]
env = ["DATABASE_URL", "RUST_LOG"]
real-types = true
[debug.projects."~/src/plain"]
"#,
    );
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(debug.lldb_dap, OwnAdapter::At("~/llvm/bin/lldb-dap".into()));
    assert_eq!(debug.dlv, OwnAdapter::At("~/go/bin/dlv".into()));
    assert_eq!(
        debug.debugpy,
        OwnAdapter::At("~/py/bin/debugpy-adapter".into())
    );
    let project = |root: &str, env: &[&str], real_types| DebugProject {
        root: root.into(),
        env: env.iter().map(|&name| name.into()).collect(),
        real_types,
    };
    let shop = project("~/src/shop", &["DATABASE_URL", "RUST_LOG"], true);
    assert!(debug.projects.contains(&shop));
    assert!(debug.projects.contains(&project("~/src/plain", &[], false)));
    assert_eq!(read("").0, DebugSettings::default());
}

#[test]
fn a_mistake_is_told_and_a_bad_adapter_is_not_passed_over() {
    for (text, why) in [
        ("lldb-dap = \"lldb-dap\"", "takes an absolute path"),
        ("lldb-dap = \"./bin/lldb-dap\"", "takes an absolute path"),
        ("lldb-dap = \"//host/lldb-dap\"", "a path on this computer"),
        ("lldb-dap = true", "takes lldb-dap's path"),
    ] {
        let (debug, said) = read(&format!("[debug]\n{text}\n"));
        assert_eq!(debug.lldb_dap, OwnAdapter::Mistake, "{text}");
        assert!(said.len() == 1 && said[0].contains(why), "{text}: {said:?}");
    }
    let (debug, said) = read("[debug]\ndlv = \"dlv\"\n");
    assert_eq!(debug.dlv, OwnAdapter::Mistake);
    assert!(
        said.len() == 1 && said[0].contains("[debug] dlv"),
        "{said:?}"
    );
    let (debug, said) = read(
        "[debug]\nadapter = 1\n[debug.projects.\"~/w\"]\nreal-types = \"yes\"\nrun = 1\n\
         env = [\"PATH\", \"DYLD_INSERT_LIBRARIES\", \"LD_PRELOAD\", \"A=b\", \"GOOD\"]\n\
         [debug.projects.shop]\nreal-types = true\n",
    );
    assert_eq!(debug.lldb_dap, OwnAdapter::Found);
    let [project] = &debug.projects[..] else {
        panic!("{:?}", debug.projects);
    };
    assert_eq!(
        (&project.env[..], project.real_types),
        (&["GOOD".to_owned()][..], false)
    );
    assert_eq!(said.len(), 8, "{said:?}");
}

#[test]
fn no_more_projects_than_the_bound_are_read() {
    let tables: String = (0..70)
        .map(|n| format!("[debug.projects.\"~/w/{n}\"]\nreal-types = true\n"))
        .collect();
    let (debug, said) = read(&tables);
    assert_eq!((debug.projects.len(), said.len()), (64, 1));
}
