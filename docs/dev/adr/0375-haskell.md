# 0375. Haskell

- Status: Accepted (the author, 2026-12-29), with the answers below. Steps 1 to 4 are built.
- Date: 2026-12-29

## Context

The author asked on 2026-12-29 for Haskell: colours by tree-sitter, and a language server. A `.hs` file opened in Fundamental mode.

Some things in Haskell do not fit oso's rules as they are:

- **The indentation is the program's structure,** and a line often has several right places.
- **A mark means more than one thing.** `--` starts a comment, but `-->` and `|--` are operators. `{- -}` nests. A `'` may stand around a character, end a name (`foldl'`) or
  promote a constructor (`'Just`).
- **A function is several declarations:** its signature, and an equation for each case.

What is said here of the grammar and the server was read in their sources on 2026-12-29, before either was run.

- **`tree-sitter-haskell` 0.24.1** (MIT) has 20 MB of C made by tree-sitter and a scanner of 3,471 lines written by hand. An open report says that it hangs on an unfinished `data` or type at the
  end of a file, which is what a person types.
- **`haskell-language-server` 2.15.0.0** (Apache-2.0) is the only server looked at. It finds out about a project by running its build, and checking a file can run code in it. No setting that stops this was found.

## Decision

- **`Mode::Haskell`,** `Haskell` in the modeline, `haskell` in the configuration and the protocol, for `.hs`, `.hs-boot` and `.hsc`, and for a script whose first line runs `runghc`, `runhaskell`,
  `stack` or `cabal`. `haskell-mode` sets it by hand (reach `Look`). There is no new key.
  - `.lhs` stays Fundamental until step 7, as its prose would be read as code, and `.cabal` and `cabal.project` until step 6. `.ghci` stays so.
- **Comments:** `M-;` writes `-- `. Two or more dashes start a comment if no operator's character is beside them. A `{-# … #-}` is a comment to the motions.
- **Pairs:** `(`, `[`, `{`, `"` and `` ` ``, not `'`.
- **Moves by expression** know a character (`'('`, `'\''`) from a name's `'`, which is part of the name.
- **Moves by defun** stop at a declaration at the line's start: `data`, `newtype`, `type`, `class`, `instance`, `deriving`, `foreign`, `pattern`, and what names a function or an operator.
  - **A signature and all equations of its name are one defun,** with the comments, pragmas and blank lines between them. An operator counts by its name wherever it is written: `(<+>) ::`, `a <+> b =`.
  - A declaration ends before the next line at the line's start that is not one of its own.
  - Until step 2, a block comment's text at the line's start that looks like a declaration (`b = 2`) is taken for one, as is a string's.
- **Two columns a level.** `[modes.haskell]` and EditorConfig change it.
- **`TAB` goes through the places a line may take, deepest first,** as in Python ([ADR 0347](0347-python.md)). No line that has text is moved by itself, nor by `C-M-\`.
- **`DEL` in the indentation goes one place outwards, as in Python.** ADR 0347's answer to its Q7 (the author, 2026-12-23) said "in Python only".
  This widens it to Haskell, and to no other language (the author, 2026-12-29).
- **Colours by the tree-sitter grammar, if it passes a trial:** the report above, long comments and declarations, the files of GHC's `base`, and its size. If it does not, the author is asked again.
- **The server starts when a file is opened, in a trusted project alone,** as every server. oso has an entry for it since step 4, after a trial. `security.md` says what trust then allows.
- **Runs and tests** as [ADR 0361](0361-running-builds-and-tests.md) has them, for Cabal and Stack.

### Steps

1. The mode, names, comments, pairs, moves and the icon.
2. Colours, the outline, and fences and Org blocks tagged `haskell` or `hs`, which [ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) leaves plain.
3. `RET`, `TAB` and `DEL`.
4. The server.
5. Runs and tests.
6. A small mode for `.cabal` and `cabal.project`.
7. `.lhs`.

## Answers

All by the author, 2026-12-29.

- **Colours:** the tree-sitter grammar if the trial passes.
- **Width:** two columns.
- **`.cabal` files:** a small mode, later.
- **The server:** starts when a file is opened in a trusted project. After the trial: oso has an entry for it, though it takes 1.3 GB for each worktree and runs the project's code.
- **Style hints:** on, as the server has them. We recommended off, as 79 of them came with one file of `containers`, in the same list as errors; the author chose on. `docs/user/daily-use.md` says how to turn them off.
- **The icon:** the language's logo in violet, as its own.
- **The trial's programs** may be fetched, Stack among them.

## Consequences

- A pragma just below a function, with no blank line before the next one, is marked with the next one by `C-M-h`.
- `Mode::Haskell`, `sexp::Table::Haskell`, `Icon::Haskell` and `Language::Haskell` join the public API.

## Step 2 as built (2026-12-29)

- **The grammar passed its trial.** The report above did not come true in 0.24.1. 931 files of the libraries GHC comes with, 8.7 MB, were read without an error.
  It was tried on macOS (arm64) alone. A report of a crash on Linux (arm64), upstream's #144, is not checked by us.
- **oso builds it from its own copy** (`patches/tree-sitter-haskell`), with one change to the scanner: a type is read at most 4,096 characters ahead for its `=>` or an operator.
  The scanner is asked again at each token of the type, and read all that follows each time. A context longer than that is read as an error, and what is near it may get wrong colours or none.
- **The program is 3.9 MB bigger** by it: 68.0 MB for 64.1, a release build on macOS (arm64).
- **Where a parse takes too long,** oso's time limits stop it, and the text stays plain.
- **A key makes the parser read about half of the file again,** more than in other languages: 10 ms for a file of 160 KB, on the worker.
- **From `#else` or `#elif` to `#endif`** nothing is read, and the text is plain.
- **A name bound without parameters** is a function's at the top, in a class and in an instance, and plain in a `let` or a `where`.
- **The outline** has types, classes, instances and functions; a signature and its equations are one, as by the lines, up to 1,024 declarations and comments to each side. A function longer than that
  is shown in parts.
- **An edit between two equations** makes them one function or two, though neither changed: a piece of the text also looks at the functions beside it.

## Step 3 as built (2026-12-29)

- **Rules by hand, as every mode's** (`oso_core::indent::haskell`): they follow the blocks by the column of their first item, as the language does, and the open brackets.
- **`RET`:** one level in after what opens something (`do`, `of`, `where`, `let`, `\case`, `then`, `else`, `in`, `=`, `->`, `<-`); after an operator on with the line; otherwise to the column of the block's
  items. After a file's `module … where` it is column 0. Text after the cursor goes on with its item, so that a split line means what it did.
- **In a bracket,** a line goes under the line before if one started in it, and otherwise under what comes first.
- **`TAB`'s places:** one level in from the line before and from the item, the line before's column, each open block's column, where the text after the last `=`, `<-` or `->` starts, the bracket's, and 0.
  The deepest comes first, but `where`, `then`, `else`, `deriving`, `|` and `=` have a likelier one that does.
- **No line with text is moved** by `RET`, a typed closer, `C-M-\` or a save. A `where` typed at the wrong place stays there until `TAB`.
- **Not followed:** `if |`, and a block that ends in the middle of a line by GHC's rule for errors, but for one in a bracket. `TAB` has then a place too many or too few.
- **In Org blocks** of Haskell, `RET` and `TAB` go by the same rules; `TAB` there gives the first place.

## Step 4 as built (2026-12-29)

- **The entry** is `haskell-language-server-wrapper --lsp`, from `PATH` alone. This differs from the design, which had `~/.ghcup/bin` after it: the wrapper looks for `ghc` and for the server's build for it on `PATH`,
  which is oso's own, so one found elsewhere would find neither.
- **Its settings:** `checkProject = false`, so that only open files are checked, for less memory; and `plugin.eval.globalOn = false`, as it offers to run the code in a comment.
- **Not for `.hsc`,** which is no Haskell until `hsc2hs` has read it. `.hs-boot` is served.
- **When no build of the server fits the project's GHC,** the wrapper says so in a question with a button to try again. oso shows its text and takes none of its choices, as for every server
  ([ADR 0138](0138-language-servers.md)); after a mend, `M-x lsp-restart` tries again.
- **The trial** was on macOS (arm64) with 2.15.0.0 and GHC 9.12.4, in a sandbox with no network:
  - Errors, the outline, `M-.` and descriptions worked with Cabal, and errors, the outline and `M-.` with Stack.
  - Memory: 1.3 GB for a file of four lines, 1.7 GB at most for `containers`, and 5.5 GB for a moment with the programs it ran.
  - Template Haskell and a command in `hie.yaml` ran on opening a file, with no question. No setting that stops it was found.
  - It left no program behind when it was asked to end.
  - In oso itself, with a file of its own `hie.yaml`: a type error and a style hint were shown, `M-.` on a library's function said that there is no definition, and with no build of the server for the GHC, oso showed the server's words.

## Step 5 as built (2026-12-30)

- **Runs and tests** are as [ADR 0361](0361-running-builds-and-tests.md), step 7c, tells them. With a `stack.yaml` and a `cabal.project`, Stack runs (the author, 2026-12-29);
  `[run]` in `config.toml` says otherwise for a project or for the language.
- **oso reads a `.cabal` file by a small reader of its own,** for the name, the test suites and what they are built with. It never runs a tool to ask, as that would run the project's code.
- **`cabal` and `stack` get the variables that say where the compilers, the packages and the settings are,** as the server does.

## Step 6 as built (2026-12-30)

- **`Mode::Cabal`** is for `.cabal`, `cabal.project` and `cabal.project.` with any ending that oso does not know. `package.yaml` and `stack.yaml` stay YAML.
- **`oso_core::cabal` reads it line by line,** as `oso_core::groovy` reads Groovy, with no grammar: comments, sections with their names, fields, conditions and texts in quotes have colours. What a field's value
  says has none, and nothing says that a field is unknown.
- **A line further in than its field is the field's value,** also where it looks like a field or a section, as in a `description`.
- **The outline lists the sections,** as `test-suite spec`, each to its last line that is no comment.
- **`RET` keeps the indentation of the line before,** and `TAB` has no rule of its own. As `--` after a value is a part of the value, `M-;` on a line with text comments the line itself.
- **Two readers of `.cabal` files** are in oso: this one tells what a line is, and that of the tests' commands (step 5) what a package has. The second also takes a project's `packages` and what `common` sections give.
- **Its files have Haskell's icon** (the author, 2026-12-30), `cabal.project` too.
- `Mode::Cabal`, `sexp::Table::Cabal`, `oso_core::cabal` and `Language::Cabal` join the public API, and `cabal` the layer of `groovy` in `guardrails/layers.txt`.

## Step 7 as built (2026-12-30)

- **`Mode::LiterateHaskell`** is for `.lhs` and `.lhs-boot`: `Literate Haskell` in the modeline, `literate-haskell` in the configuration, and `literate-haskell-mode` sets it by hand (reach `Look`).
- **`oso_core::literate` finds the code,** line by line: behind a `>` at a line's start and the one blank after it, and between `\begin{code}` and `\end{code}`. All of it is one text for Haskell's grammar, as a
  program is, so prose may stand between a function's equations. The compiler reads a `>` as a blank, so in a file with both forms a block's code is indented by two (tried with GHC 9.12.4): such a block is read past those two. Prose is plain. That a blank line must part prose from a `>` is the compiler's to say.
- **At most 4,000 pieces of code** are told apart, as each costs the parse a little; a line with a `>` is one. What follows them is plain.
- **A line's indentation starts behind its `>`,** for `RET`, `TAB`, `DEL`, typed closers, `C-M-\`, `C-x TAB`, `M-m`, `M-^` and the comments. The rules are Haskell's, over the code alone. In prose `TAB` goes to the tab stops.
- **`RET` on a line with a `>` starts another with it,** an empty one too; `DEL` takes it away. With the cursor before the `>`, the line goes down as it is.
- **Limits.** A `>` at the start of a line in a `\begin{code}` block is taken for a mark by the keys, but not by the colours. A tab behind a `>` is indentation, unless the first line of code has one, but the colours count it two columns too far. In a block, the rules
  look 64 KiB back for its start; further in, a line keeps its indentation. With no highlighting, `C-M-a` finds no function. In a block indented by two, `RET` after a whole declaration offers column 0.
- **Chosen by the author, 2026-12-30:** the `>` drawn as a comment, `\begin{code}` and `\end{code}` as keywords, and prose plain; `RET`'s new `>`; the tab stops for `TAB` in prose; that `M-;` says there that there is no comment syntax; the 4,000 pieces; and Haskell's icon.
- **Their tests run** as a `.hs` file's do (step 5), and agents get their outline.
- **The server gets these files too** (tried on 2026-12-30 with 2.15.0.0: errors, outline, `M-.` and what it says of a name are in the right places).
- `Mode::LiterateHaskell`, `sexp::Table::Literate`, `oso_core::literate`, `indent::literate` and `Language::Literate` join the public API, and `literate` the layer of `cabal` in `guardrails/layers.txt`.

## Alternatives considered

- **A reader of oso's own for the colours,** as Groovy has: it would also read `.lhs` and `.hsc`, and half-typed code would spoil less. It knows less of local names. It is what is left if the grammar fails.
- **Each equation a defun of its own:** simpler, but `C-M-h` would mark a part of a function, and `C-M-a` would stop many times in one.
- **Four columns a level:** the author chose two.
