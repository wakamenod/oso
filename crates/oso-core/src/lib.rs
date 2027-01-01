//! Editor logic with no GPU, window or OS dependency: buffers, selections,
//! the display model, the command registry and keymaps (ADR 0004).
//! Everything here is testable with plain `cargo test`.
//!
//! Must not depend on: any workspace crate (`oso-platform`, `oso-render`,
//! `oso`), wgpu, winit or OS bindings.

#![forbid(unsafe_code)]
// Panics in core logic must be real errors or justified invariants (ADR 0038).
// Tests may unwrap (`allow-unwrap-in-tests` in clippy.toml).
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod blade;
mod breakpoint;
pub mod buffer;
pub mod cabal;
pub mod command;
pub mod complete;
pub mod conflict;
pub mod csv;
pub mod date;
pub mod decode;
pub mod diagnostic;
pub mod diff;
pub mod display_map;
pub mod dotenv;
pub mod dune;
pub mod editor;
pub mod editorconfig;
pub mod frame;
pub mod graphql;
pub mod groovy;
pub mod hcl;
pub mod indent;
pub mod jump;
pub mod key;
pub mod keymap;
pub mod kill;
pub mod latex;
pub mod lexyacc;
pub mod literate;
pub mod load;
pub mod menu;
pub mod migemo;
pub mod minibuffer;
pub mod motion;
pub mod objc;
pub mod opam;
pub mod org;
pub mod perl;
pub mod project;
pub mod review;
pub mod rope;
pub mod scss;
mod search;
mod secret;
pub mod selection;
pub mod sexp;
pub mod sql;
pub mod sum_tree;
pub mod syntax;
#[cfg(test)]
mod test_time;
mod undo;
pub mod vue;
pub mod window;
pub mod word;
pub mod xml;
