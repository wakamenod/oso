//! Tests of XML's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0362, step 5: the one on `PATH`, never the project's, with no variable of oso's environment and
/// started so that it fetches nothing.
#[test]
fn lemminx_is_started_so_that_it_fetches_nothing() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let xml = lsp.for_mode(Mode::Xml).unwrap();
    assert_eq!(xml.name, "lemminx");
    assert_eq!(xml.modes, [Mode::Xml]);
    assert_eq!(
        xml.command,
        [
            "lemminx",
            "-Dhttp.proxyHost=127.0.0.1",
            "-Dhttp.proxyPort=9",
            "-Dhttps.proxyHost=127.0.0.1",
            "-Dhttps.proxyPort=9",
            "-Dhttp.nonProxyHosts=",
        ]
    );
    assert!(xml.in_project.is_empty() && xml.env.is_empty());
    assert_eq!(xml.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert_eq!(xml.section.as_deref(), Some("xml"));
    assert!(xml.settings_by_section);
    assert_eq!(xml.options, Some(ours()));
}

fn ours() -> serde_json::Value {
    json!({
        "downloadExternalResources": {"enabled": false},
        "validation": {"resolveExternalEntities": false},
        "useCache": true,
    })
}

/// The person's options are merged key by key: oso's three stay, unless one is named itself.
#[test]
fn the_person_s_options_keep_lemminx_s_three() {
    let options = |toml: &str| {
        let (lsp, said) = parsed(toml);
        assert!(said.is_empty(), "{said:?}");
        let xml = lsp.for_mode(Mode::Xml).unwrap();
        assert_eq!(xml.command.len(), 6, "options change no argument");
        xml.options.clone().unwrap()
    };
    let mut expected = ours();
    expected["format"] = json!({"splitAttributes": "preserve"});
    expected["validation"]["noGrammar"] = json!("ignore");
    expected["downloadExternalResources"]["other"] = json!(1);
    let toml = "[lsp.servers.lemminx.options]\n\
                format = { splitAttributes = \"preserve\" }\n\
                validation = { noGrammar = \"ignore\" }\n\
                downloadExternalResources = { other = 1 }\n";
    assert_eq!(options(toml), expected);
    let mut asked = ours();
    asked["downloadExternalResources"]["enabled"] = json!(true);
    let toml = "[lsp.servers.lemminx.options.downloadExternalResources]\nenabled = true\n";
    assert_eq!(options(toml), asked);
}

/// A command of the person's own replaces oso's, its arguments too, as daily-use.md says.
#[test]
fn a_command_of_the_person_s_replaces_lemminx_s_arguments() {
    let (lsp, said) = parsed("[lsp.servers.lemminx]\ncommand = [\"lemminx\"]\n");
    assert!(said.is_empty(), "{said:?}");
    let xml = lsp.for_mode(Mode::Xml).unwrap();
    assert_eq!(xml.command, ["lemminx"]);
    assert_eq!(xml.options, Some(ours()));
}
