//! Commands that set a buffer's major mode, which names its language, and turn highlighting on
//! and off for every buffer (ADR 0111). Of the modes of ADR 0138, Go, TypeScript, TSX and
//! JavaScript have a grammar (ADR 0147); LaTeX and OCaml (ADR 0378) have none yet; PHP (ADR 0366) and Haskell (ADR 0375) have one; XML has a reader of its own (ADR 0362), and a Vue file's parts have their languages' (ADR 0367). HTML, CSS, JSON and YAML
//! have theirs (ADR 0157), and C, C++, Ruby and Bash (ADR 0192), Dart (ADR 0343), Swift (ADR
//! 0346), Python (ADR 0347), Java (ADR 0356), Kotlin (ADR 0359), Groovy (ADR 0363), Objective-C (ADR 0364), and Dockerfiles, Makefiles and Justfiles (ADR 0349).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.
//!
//! - A mode command changes the current buffer only, and refuses an internal one, whose mode
//!   decides its keys. Setting the mode it has again gives highlighting that stopped another try.
//! - Nothing here parses: the syntax worker takes the buffer up after the command.
//! - A mode command gives the buffer the mode's indent size and style (ADR 0115).

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::Editor;

/// The command that turns highlighting on and off in every buffer.
pub const FONT_LOCK: &str = "global-font-lock-mode";

/// The commands for modes and highlighting. They change how a buffer is shown, never its text.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "rust-mode",
        doc: "Set the current buffer's major mode to Rust.\n\nIts text is highlighted as Rust source. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: rust_mode,
        state: None,
    },
    Command {
        name: "markdown-mode",
        doc: "Set the current buffer's major mode to Markdown.\n\nIts text is highlighted as Markdown. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: markdown_mode,
        state: None,
    },
    Command {
        name: "toml-mode",
        doc: "Set the current buffer's major mode to TOML.\n\nIts text is highlighted as TOML. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toml_mode,
        state: None,
    },
    Command {
        name: "go-mode",
        doc: "Set the current buffer's major mode to Go.\n\nIts text is highlighted as Go source. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: go_mode,
        state: None,
    },
    Command {
        name: "typescript-mode",
        doc: "Set the current buffer's major mode to TypeScript.\n\nIts text is highlighted as TypeScript source. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: typescript_mode,
        state: None,
    },
    Command {
        name: "tsx-mode",
        doc: "Set the current buffer's major mode to TSX.\n\nIts text is highlighted as TSX source. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: tsx_mode,
        state: None,
    },
    Command {
        name: "javascript-mode",
        doc: "Set the current buffer's major mode to JavaScript.\n\nIts text is highlighted as JavaScript source. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: javascript_mode,
        state: None,
    },
    Command {
        name: "html-mode",
        doc: "Set the current buffer's major mode to HTML.\n\nIts text is highlighted as HTML, and the code in its `<script>` and `<style>` elements as JavaScript, JSON or CSS. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: html_mode,
        state: None,
    },
    Command {
        name: "xml-mode",
        doc: "Set the current buffer's major mode to XML.\n\nIt has no highlighting yet.\n\nA file whose name gives no mode is visited in it when it starts with an XML declaration, `<?xml`, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: xml_mode,
        state: None,
    },
    Command {
        name: "vue-mode",
        doc: "Set the current buffer's major mode to Vue, for a single-file component.\n\nThe template, each script and each style have their language's highlighting. Comments, pairs and moves by expression follow the part of the file the cursor is in: the template, a script or a style.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: vue_mode,
        state: None,
    },
    Command {
        name: "php-mode",
        doc: "Set the current buffer's major mode to PHP, alone or in the HTML it writes.\n\nThe PHP is highlighted, and the HTML around it is not yet. Comments and pairs follow the part of the file the cursor is in: PHP, or the HTML around it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: php_mode,
        state: None,
    },
    Command {
        name: "blade-mode",
        doc: "Set the current buffer's major mode to Blade, for a Laravel template.\n\nIts HTML and its `<?php` blocks are highlighted, its directives and echoes not yet. Comments and pairs follow the part of the file the cursor is in: PHP, or the HTML around it. Moves by expression go over a directive to its end, as from `@if` to its `@endif`.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: blade_mode,
        state: None,
    },
    Command {
        name: "css-mode",
        doc: "Set the current buffer's major mode to CSS.\n\nIts text is highlighted as CSS. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: css_mode,
        state: None,
    },
    Command {
        name: "json-mode",
        doc: "Set the current buffer's major mode to JSON.\n\nIts text is highlighted as JSON, comments too. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: json_mode,
        state: None,
    },
    Command {
        name: "yaml-mode",
        doc: "Set the current buffer's major mode to YAML.\n\nIts text is highlighted as YAML. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: yaml_mode,
        state: None,
    },
    Command {
        name: "c-mode",
        doc: "Set the current buffer's major mode to C.\n\nIts text is highlighted as C source. Setting it again in a buffer whose highlighting stopped tries again. A `.h` file opens in C++ mode; this mode reads a C header as C. In a trusted project clangd follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: c_mode,
        state: None,
    },
    Command {
        name: "cpp-mode",
        doc: "Set the current buffer's major mode to C++.\n\nIts text is highlighted as C++ source. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project clangd follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: cpp_mode,
        state: None,
    },
    Command {
        name: "ruby-mode",
        doc: "Set the current buffer's major mode to Ruby.\n\nIts text is highlighted as Ruby. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `ruby`, `jruby` or `truffleruby`, as `#!/usr/bin/env ruby` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: ruby_mode,
        state: None,
    },
    Command {
        name: "bash-mode",
        doc: "Set the current buffer's major mode to Bash.\n\nIts text is highlighted as Bash, zsh's files too. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project bash-language-server follows it once the buffer is visited again or `lsp-start` runs, but not a zsh file (`.zsh`, `.zshrc` and zsh's other start-up files, or a script whose `#!` line runs zsh), which ShellCheck refuses.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `bash`, `sh`, `dash`, `ksh` or `zsh`, as `#!/bin/sh` or `#!/usr/bin/env bash` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: bash_mode,
        state: None,
    },
    Command {
        name: "dart-mode",
        doc: "Set the current buffer's major mode to Dart.\n\nIts text is highlighted as Dart. Setting it again in a buffer whose highlighting stopped tries again.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `dart`, as `#!/usr/bin/env dart` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: dart_mode,
        state: None,
    },
    Command {
        name: "python-mode",
        doc: "Set the current buffer's major mode to Python.\n\nIts text is highlighted as Python. Setting it again in a buffer whose highlighting stopped tries again.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `python`, as `#!/usr/bin/env python3` does, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: python_mode,
        state: None,
    },
    Command {
        name: "java-mode",
        doc: "Set the current buffer's major mode to Java.\n\nIts text is highlighted as Java. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: java_mode,
        state: None,
    },
    Command {
        name: "kotlin-mode",
        doc: "Set the current buffer's major mode to Kotlin.\n\nIts text is highlighted as Kotlin. Setting it again in a buffer whose highlighting stopped tries again.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: kotlin_mode,
        state: None,
    },
    Command {
        name: "groovy-mode",
        doc: "Set the current buffer's major mode to Groovy, that of Gradle's `build.gradle` and of a `Jenkinsfile` too.\n\nIts text is highlighted as Groovy. Setting it again in a buffer whose highlighting stopped tries again.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `groovy`, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: groovy_mode,
        state: None,
    },
    Command {
        name: "objc-mode",
        doc: "Set the current buffer's major mode to Objective-C, that of Objective-C++ too.\n\nIts text is highlighted as Objective-C, and the comment, pair, expression and defun commands know the language.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: objc_mode,
        state: None,
    },
    Command {
        name: "haskell-mode",
        doc: "Set the current buffer's major mode to Haskell.\n\nThe comment, pair, expression and defun commands know the language: a function's signature and all its equations are one defun.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `runghc`, `runhaskell`, `stack` or `cabal`, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: haskell_mode,
        state: None,
    },
    Command {
        name: "literate-haskell-mode",
        doc: "Set the current buffer's major mode to Literate Haskell, that of a `.lhs` file.\n\nThe code, on lines that start with `>` or between `\\begin{code}` and `\\end{code}`, has Haskell's colours, outline and keys; the text around it is plain. RET on a line with a `>` starts another, and indentation counts from behind the `>`. Setting it again in a buffer whose highlighting stopped starts it afresh, even in a read-only one.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: literate_haskell_mode,
        state: None,
    },
    Command {
        name: "ocaml-mode",
        doc: "Set the current buffer's major mode to OCaml, that of implementations and interfaces.\n\nThe comment, pair, expression and defun commands know the language: `begin`, `struct`, `sig`, `object` and `do` are brackets with their `end` or `done`, and each `let`, `and`, `type`, `val` or `module` of a structure or a signature is a defun.\n\nA file whose name has no extension and gives no mode is visited in it when its first line runs `ocaml` or `ocamlrun`, unless it may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: ocaml_mode,
        state: None,
    },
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
        name: "scss-mode",
        doc: "Set the current buffer's major mode to SCSS.\n\nSelectors, properties, variables, mixins and functions are coloured, and `M-g i` lists the mixins, the functions and the rules of the two outer levels. The comment, pair, expression and defun commands know the language. `RET` keeps the column of the line above.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: scss_mode,
        state: None,
    },
    Command {
        name: "ocamllex-mode",
        doc: "Set the current buffer's major mode to ocamllex, that of a lexer in a `.mll` file.\n\nThe OCaml in its braces has OCaml's colours, each piece read by itself, and `M-g i` lists the rules and the named patterns. The comment, pair and expression commands know the language. `RET` keeps the column of the line above. Setting it again in a buffer whose highlighting stopped starts it afresh, even in a read-only one.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: ocamllex_mode,
        state: None,
    },
    Command {
        name: "menhir-mode",
        doc: "Set the current buffer's major mode to Menhir, that of a parser in a `.mly` file, for menhir or ocamlyacc.\n\nThe OCaml in its braces has OCaml's colours, each piece read by itself, with `$1` and `$startpos` in a colour of their own, and `M-g i` lists the rules. The comment, pair and expression commands know the language. `RET` keeps the column of the line above. Setting it again in a buffer whose highlighting stopped starts it afresh, even in a read-only one.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: menhir_mode,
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
    Command {
        name: "sql-mode",
        doc: "Set the current buffer's major mode to SQL.\n\n`sql-set-dialect` says which SQL it is.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: sql_mode,
        state: None,
    },
    Command {
        name: "csv-mode",
        doc: "Set the current buffer's major mode to CSV, that of `.csv`, `.tsv` and `.tab` files.\n\nThe first row, which names the columns, is bold, and numbers have a colour. What parts the fields is guessed from the first rows, and the header shows it where it is no comma, as `CSV[semicolon]`; `csv-set-separator` says it by hand. A save removes no blanks at the ends of lines, as they belong to the fields.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: csv_mode,
        state: None,
    },
    Command {
        name: "latex-mode",
        doc: "Set the current buffer's major mode to LaTeX.\n\nIt has no highlighting yet. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: latex_mode,
        state: None,
    },
    Command {
        name: "swift-mode",
        doc: "Set the current buffer's major mode to Swift.\n\nIts text is highlighted as Swift. Setting it again in a buffer whose highlighting stopped tries again. In a trusted project its language server follows it once the buffer is visited again or `lsp-start` runs.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: swift_mode,
        state: None,
    },
    Command {
        name: "diff-mode",
        doc: "Set the current buffer's major mode to Diff.\n\nEach line of a unified diff is coloured by what it is: a file's header, a hunk's header, an added, a removed or a context line.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: diff_mode,
        state: None,
    },
    Command {
        name: "fundamental-mode",
        doc: "Set the current buffer's major mode to Fundamental.\n\nIts text is not highlighted.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: fundamental_mode,
        state: None,
    },
    Command {
        name: FONT_LOCK,
        doc: "Toggle highlighting in every buffer.\n\nA positive prefix argument turns it on, zero or a negative one off.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: global_font_lock_mode,
        state: Some(font_lock_on),
    },
];

fn diff_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Diff)
}

fn rust_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Rust)
}

fn markdown_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Markdown)
}

fn toml_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Toml)
}

fn go_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Go)
}

fn typescript_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::TypeScript)
}

fn tsx_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Tsx)
}

fn javascript_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::JavaScript)
}

fn html_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Html)
}

fn xml_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Xml)
}

fn vue_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Vue)
}

fn blade_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Blade)
}

fn php_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Php)
}

fn css_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Css)
}

fn json_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Json)
}

fn yaml_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Yaml)
}

fn c_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::C)
}

fn cpp_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Cpp)
}

fn ruby_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Ruby)
}

fn bash_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Bash)
}

fn dart_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Dart)
}

fn python_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Python)
}

fn java_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Java)
}

fn kotlin_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Kotlin)
}

fn groovy_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Groovy)
}

fn objc_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::ObjectiveC)
}

fn haskell_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Haskell)
}

fn literate_haskell_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::LiterateHaskell)
}

fn ocaml_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Ocaml)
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

fn scss_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Scss)
}

fn ocamllex_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Ocamllex)
}

fn menhir_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Menhir)
}

fn cabal_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Cabal)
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

fn sql_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Sql)
}

fn csv_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Csv)
}

fn latex_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Latex)
}

fn swift_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Swift)
}

fn fundamental_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set_mode(ctx, Mode::Fundamental)
}

/// Sets the current buffer's mode, and says so; the modeline names it.
fn set_mode(ctx: &mut Ctx<'_>, mode: Mode) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    // The mode's indent size and style under what EditorConfig gives the file (ADR 0115); the
    // tab width stays the one it is shown with.
    if !ctx.editor.set_buffer_mode(id, mode) {
        return Err(CommandError::new("This buffer's mode cannot change"));
    }
    ctx.editor.done(format!("{} mode", mode.name()));
    ctx.request_redraw();
    Ok(())
}

/// Turns highlighting on or off as Emacs's minor modes read their argument: none toggles, a
/// positive one turns it on and zero or a negative one off. Says what it is now.
fn global_font_lock_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let was = ctx.editor.font_lock();
    let now = super::minor_mode_on(args, was);
    ctx.editor.set_font_lock(now);
    ctx.editor
        .done(super::minor_mode_said("Global Font-Lock", now));
    if now != was {
        ctx.request_redraw();
    }
    Ok(())
}

/// Whether buffers are highlighted, for a menu's `[x]` (ADR 0117).
fn font_lock_on(editor: &Editor) -> bool {
    editor.font_lock()
}

#[cfg(test)]
mod tests;
