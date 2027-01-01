//! The mode commands of a project's own files: what builds it, sets it up or says what it needs, as a `Makefile`, a
//! `.env`, a Terraform file or a GraphQL schema.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

use super::set_mode;

/// As [`super::COMMANDS`]: they change how a buffer is shown, never its text.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "cabal-mode",
        doc: "Set the current buffer's major mode to Cabal, that of a `.cabal` file and of `cabal.project`.\n\nIts sections, fields and comments are coloured, and `M-g i` lists the sections. The comment and defun commands know them.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: cabal_mode,
        state: None,
    },
    Command {
        name: "dune-mode",
        doc: "Set the current buffer's major mode to Dune, that of `dune`, `dune-project` and `dune-workspace`.\n\nIts stanzas, fields and comments are coloured, and `M-g i` lists the stanzas. The comment, pair, expression and defun commands know the language. A line in a list goes one column in from its bracket, as `dune format` writes, whatever the configuration says.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: dune_mode,
        state: None,
    },
    Command {
        name: "opam-mode",
        doc: "Set the current buffer's major mode to opam, that of `opam` and `*.opam`.\n\nIts sections, strings and comments are coloured, and `M-g i` lists the sections and the top fields. The comment, pair, expression and defun commands know the language; `TAB` and `RET` indent.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: opam_mode,
        state: None,
    },
    Command {
        name: "dotenv-mode",
        doc: "Set the current buffer's major mode to Dotenv, that of `.env` files.\n\nNames, values and comments are coloured as they are drawn, each line by itself, and nothing keeps the colours. The comment, pair and expression commands know the files. Whether a file may hold secrets goes by its name, whatever its mode is.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: dotenv_mode,
        state: None,
    },
    Command {
        name: "terraform-mode",
        doc: "Set the current buffer's major mode to Terraform, that of `.tf`, `.tofu`, `.tfvars` and `.hcl` files.\n\nBlocks, labels, attributes, strings and the code in them are coloured, and `M-g i` lists the outer blocks. A `.tfvars` file may hold secrets, so its text stays plain. The comment, pair, expression and defun commands know the language; `TAB` and `RET` indent.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: terraform_mode,
        state: None,
    },
    Command {
        name: "graphql-mode",
        doc: "Set the current buffer's major mode to GraphQL, that of `.graphql`, `.graphqls` and `.gql` files.\n\nTypes, fields, arguments, variables, directives and values are coloured, and `M-g i` lists the definitions. The comment, pair, expression and defun commands know the language; `TAB` and `RET` indent.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: graphql_mode,
        state: None,
    },
    Command {
        name: "makefile-mode",
        doc: "Set the current buffer's major mode to Makefile.\n\nIts text is highlighted as a Makefile, and the shell commands in it as Bash. Setting it again in a buffer whose highlighting stopped tries again.\n\nA recipe line keeps the TAB it must start with: `RET` after a rule starts one, `TAB` puts back a missing one, and `tab-to-tab-stop` inserts a TAB.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `make`, as `#!/usr/bin/make -f` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: makefile_mode,
        state: None,
    },
    Command {
        name: "dockerfile-mode",
        doc: "Set the current buffer's major mode to Dockerfile.\n\nIts text is highlighted as a Dockerfile, and the shell commands in it as Bash. Setting it again in a buffer whose highlighting stopped tries again.\n\n`Dockerfile`, `Containerfile` and names that start with either and a dot are visited in it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: dockerfile_mode,
        state: None,
    },
    Command {
        name: "just-mode",
        doc: "Set the current buffer's major mode to Justfile.\n\nIts text is highlighted as a Justfile, and its recipes as Bash, or in the language their `#!` line names. Setting it again in a buffer whose highlighting stopped tries again.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `just`, as `#!/usr/bin/env -S just --justfile` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: just_mode,
        state: None,
    },
];

fn cabal_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Cabal)
}

fn dune_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Dune)
}

fn opam_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Opam)
}

fn dotenv_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Dotenv)
}

fn terraform_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Terraform)
}

fn makefile_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Makefile)
}

fn dockerfile_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Dockerfile)
}

fn just_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Just)
}

fn graphql_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Graphql)
}
