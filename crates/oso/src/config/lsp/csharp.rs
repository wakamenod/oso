//! roslyn-language-server for C#'s files (ADR 0390, step 4), which is off until the person turns it on.
//!
//! Must not depend on: what the parent must not; it is a part of its table.
//!
//! - **Off,** as trusting a project says that one trusts its code, not that one agrees to what the server's maker collects.
//!   The trial of 2027-01-02 saw it store the Mac's and the disk's serial number, and look up an address at each start, with
//!   its telemetry off. Its source has no option against that.
//! - Without `autoLoadProjects` it loads no project, and gives nothing of use. Its restore would go to the addresses that
//!   the project names, as soon as a file is open.
//! - Never with `--daemon-mode`, in which it outlives oso.

use oso_core::buffer::Mode;
use serde_json::json;

use super::builtin::entry;
use super::{AlsoIn, Entry, Off};

/// The entry's name.
pub(super) const NAME: &str = "roslyn-language-server";

/// How many projects it loads at most where there is no single solution: its own number.
const MOST_PROJECTS: u32 = 500;

pub(super) fn roslyn_language_server() -> Entry {
    Entry {
        also_in: AlsoIn::DotnetTools,
        // Where .NET is, for one that is not where its programs look for it.
        env: vec!["DOTNET_ROOT".to_owned()],
        // It reads the first from `initialize`, and asks `workspace/configuration` for the second as
        // `projects.dotnet_enable_automatic_restore`. oso sends the same table for both.
        section: Some("projects".to_owned()),
        options: Some(json!({
            "autoLoadProjects": MOST_PROJECTS,
            "dotnet_enable_automatic_restore": false,
        })),
        // `dotnet`, which it starts, would else send its own telemetry, and make a certificate in the login keychain at its
        // first start.
        set: &[
            ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
            ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
        ],
        off: Some(Off {
            says: "C#'s server is installed but off: daily-use.md says how to turn it on",
            more: &[
                "off until you turn it on in your config.toml: enabled = true under [lsp.servers.roslyn-language-server]",
                "in a project you trust it runs the project's build steps as soon as a file is open, and a step may start any \
                 program",
                "when oso was tried with it, its telemetry turned off, it stored the Mac's and the disk's serial number in a \
                 file in the home, and looked up an address on the network at each start",
                "enabled = false says nothing more of it",
            ],
        }),
        ..entry(
            NAME,
            &[Mode::CSharp],
            &[NAME, "--stdio", "--telemetryLevel", "off"],
        )
    }
}
