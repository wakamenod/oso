//! terraform-ls for Terraform's files (ADR 0387, step 3), which gets no `terraform` unless the person says so.
//!
//! Must not depend on: what the parent must not; it is a part of its table.
//!
//! - `terraform` would contact the project's remote backend with the person's credentials as soon as a file opens, start
//!   the project's providers, and print lines of a broken `.tfvars` that the server then logs. The trial of 2027-01-01
//!   saw each. Without it the server knows the providers it brings itself.
//! - The setting is read from the person's configuration, as all of `[lsp.servers]`: a project cannot turn it on.

use oso_core::buffer::Mode;

use super::builtin::entry;
use super::{Entry, Withheld};

/// The entry's name, which alone takes [`SETTING`].
pub(super) const NAME: &str = "terraform-ls";

/// The key under `[lsp.servers.terraform-ls]` that gives the server the person's `terraform`.
pub(super) const SETTING: &str = "runs_terraform";

pub(super) fn terraform_ls() -> Entry {
    Entry {
        // It takes none of the client's sections: its settings come with `initialize`.
        section: None,
        // It fills in blocks as snippets: seen in the trial.
        snippets: true,
        root_alone: true,
        withholds: Some(Withheld {
            note: "it gets no terraform, and knows the providers it brings itself: runs_terraform = true under \
                   [lsp.servers.terraform-ls] gives it one",
            on_windows: "on Windows terraform-ls would find a terraform whatever oso does: it starts with runs_terraform = true \
                         under [lsp.servers.terraform-ls], and not without",
            by_a_stand_in: "as a version manager's does, which may give the server a terraform whatever oso does: name the \
                            program itself, command = [\"/path/to/terraform-ls\", \"serve\"] under \
                            [lsp.servers.terraform-ls]",
        }),
        // Terraform would ask its maker for a newer version at each start.
        set: &[("CHECKPOINT_DISABLE", "1")],
        ..entry(NAME, &[Mode::Terraform], &[NAME, "serve"])
    }
}
