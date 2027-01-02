//! Tests of C#'s server in the built-in table, which is off until the person turns it on (ADR 0390).
//!
//! Must not depend on: the file system, as the tests beside it.

use serde_json::json;

use super::*;
use crate::config::AlsoIn;

#[test]
fn it_is_off_until_enabled_says_otherwise() {
    let command = format!(
        "[lsp.servers.roslyn-language-server]\ncommand = [\"{}\", \"--stdio\"]\n",
        at_opt("roslyn-language-server")
    );
    let table = "[lsp.servers.roslyn-language-server]\n";
    for (written, off) in [
        (String::new(), true),
        (command.clone(), true),
        (format!("{table}options = {{ a = 1 }}\n"), true),
        (format!("{table}enabled = true\n"), false),
        (format!("{command}enabled = true\n"), false),
    ] {
        let (lsp, said) = parsed(&written);
        assert!(said.is_empty(), "{said:?}");
        let server = lsp.for_mode(Mode::CSharp).unwrap();
        assert_eq!(server.name, "roslyn-language-server");
        assert_eq!(server.off.is_some(), off, "{written}");
    }
    let (lsp, _) = parsed(&format!("{table}enabled = false\n"));
    assert!(lsp.for_mode(Mode::CSharp).is_none());
}

#[test]
fn no_other_entry_is_off_and_none_can_be_made_so() {
    let (lsp, said) = parsed("[lsp.servers.mine]\ncommand = [\"mine\"]\nmodes = [\"perl\"]\n");
    assert!(said.is_empty(), "{said:?}");
    let off: Vec<&str> = (lsp.servers.iter())
        .filter(|entry| entry.off.is_some())
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(off, ["roslyn-language-server"]);
    let (_, said) = parsed("[lsp.servers.taplo]\noff = true\n");
    assert!(!said.is_empty(), "no key for it");
}

/// A server of the person's own for C# needs no word of oso's.
#[test]
fn a_server_of_the_person_s_own_takes_its_place() {
    let (lsp, said) = parsed("[lsp.servers.mine]\ncommand = [\"mine\"]\nmodes = [\"csharp\"]\n");
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(lsp.for_mode(Mode::CSharp).unwrap().name, "mine");
    assert!(lsp.servers.iter().all(|entry| entry.off.is_none()));
}

/// Its telemetry and its restore are off, it loads projects, and it never outlives oso.
#[test]
fn it_is_told_what_the_decision_says() {
    let (lsp, _) = parsed("[lsp.servers.roslyn-language-server]\nenabled = true\n");
    let server = lsp.for_mode(Mode::CSharp).unwrap();
    assert_eq!(
        server.command,
        [
            "roslyn-language-server",
            "--stdio",
            "--telemetryLevel",
            "off"
        ]
    );
    assert!(server.in_project.is_empty(), "never the project's own");
    assert_eq!(server.also_in, AlsoIn::DotnetTools);
    assert_eq!(server.env, ["DOTNET_ROOT"]);
    let set = [
        ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
        ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
    ];
    assert_eq!(server.set, set);
    // What `initialize` carries, and what it asks for by name.
    let options = server.options.clone().unwrap();
    assert_eq!(options["autoLoadProjects"], json!(500));
    let asked = json!({"items": [
        {"section": "projects.dotnet_enable_automatic_restore"},
        {"section": "csharp|completion.dotnet_provide_regex_completions"},
    ]});
    let answer = oso_lsp::protocol::answer_for(
        "workspace/configuration",
        &asked,
        server.section.as_deref(),
        &options,
    );
    assert_eq!(answer.unwrap(), json!([false, null]));
    // The person's own settings win.
    let (lsp, _) = parsed(
        "[lsp.servers.roslyn-language-server]\nenabled = true\noptions = { dotnet_enable_automatic_restore = true }\n",
    );
    let options = lsp.for_mode(Mode::CSharp).unwrap().options.clone().unwrap();
    assert_eq!(options["dotnet_enable_automatic_restore"], json!(true));
    assert_eq!(options["autoLoadProjects"], json!(500));
}

/// The echo area cuts a line at its width, and the file's name is what the person needs.
#[test]
fn its_words_fit_and_say_how_to_turn_it_on_and_off() {
    let (lsp, _) = parsed("");
    let off = lsp.for_mode(Mode::CSharp).unwrap().off.unwrap();
    assert!(
        off.says.len() <= 80 && off.says.contains("daily-use.md"),
        "{}",
        off.says
    );
    let more = off.more.join("\n");
    for part in [
        "enabled = true under [lsp.servers.roslyn-language-server]",
        "enabled = false",
        "serial number",
        "any program",
    ] {
        assert!(more.contains(part), "{part}");
    }
}
