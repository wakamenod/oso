//! Tests of Terraform's server in the built-in table, and of the setting that gives it `terraform` (ADR 0387).
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

#[test]
fn terraform_ls_gets_no_terraform_unless_the_person_says_so() {
    let command = format!(
        "[lsp.servers.terraform-ls]\ncommand = [\"{}\", \"serve\"]\n",
        at_opt("terraform-ls")
    );
    for (written, withheld) in [
        ("", true),
        ("[lsp.servers.terraform-ls]\nruns_terraform = false\n", true),
        (command.as_str(), true),
        ("[lsp.servers.terraform-ls]\nruns_terraform = true\n", false),
    ] {
        let (lsp, said) = parsed(written);
        assert!(said.is_empty(), "{said:?}");
        let server = lsp.for_mode(Mode::Terraform).unwrap();
        assert_eq!(server.name, "terraform-ls");
        assert_eq!(server.command[1..], ["serve"]);
        assert_eq!(server.withholds.is_some(), withheld, "{written}");
        // Its maker is never asked for a newer Terraform.
        assert_eq!(server.set, [("CHECKPOINT_DISABLE", "1")]);
        assert!(server.in_project.is_empty() && server.env.is_empty());
        assert!(server.root_alone && server.options.is_none());
    }
    let others = parsed("").0.servers;
    for entry in others.iter().filter(|entry| entry.name != "terraform-ls") {
        assert!(entry.withholds.is_none() && !entry.root_alone);
        assert!(
            entry
                .set
                .iter()
                .all(|(name, _)| *name != "CHECKPOINT_DISABLE")
        );
    }
}

#[test]
fn the_setting_is_that_server_s_alone_and_takes_a_switch() {
    let (_, said) = parsed("[lsp.servers.taplo]\nruns_terraform = true\n");
    assert!(
        said.join("\n")
            .contains("unknown name \"runs_terraform\" in [lsp.servers.taplo]")
    );
    let (lsp, said) = parsed("[lsp.servers.terraform-ls]\nruns_terraform = \"yes\"\n");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(lsp.for_mode(Mode::Terraform).unwrap().withholds.is_some());
}
