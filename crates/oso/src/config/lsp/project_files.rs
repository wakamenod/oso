//! The servers of a project's own files: a Justfile's and a Dockerfile's.
//!
//! Must not depend on: what the parent must not; it is a part of its table.

use oso_core::buffer::Mode;

use super::builtin::{entry, told};
use super::{AlsoIn, Entry};

/// just-lsp for Justfiles (ADR 0349). Its command that runs a recipe is never sent: oso asks the
/// person and runs `just` itself.
pub(super) fn just_lsp() -> Entry {
    Entry {
        // Where `cargo install` puts it.
        also_in: AlsoIn::CargoBin,
        // It reads the files a justfile imports, and its settings, again only once told.
        watches: true,
        snippets: true,
        ..entry("just-lsp", &[Mode::Just], &["just-lsp"])
    }
}

/// docker-langserver for Dockerfiles (ADR 0349). It is never asked for completions in a `FROM`, where
/// it would look the image up on the network: the app holds that for every server.
pub(super) fn docker_langserver() -> Entry {
    told(entry(
        "docker-langserver",
        &[Mode::Dockerfile],
        &["docker-langserver", "--stdio"],
    ))
}
