# 0375. Haskell

- Status: Accepted (the author, 2026-12-29), with the answers below. Step 1 is built.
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
- **The server starts when a file is opened, in a trusted project alone,** as every server. Whether oso has an entry for it is decided after a trial. That step says in `security.md` what trust then allows.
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
- **The server:** starts when a file is opened in a trusted project.
- **The icon:** the language's logo in violet, as its own.
- **The trial's programs** may be fetched, Stack among them.

## Consequences

- The mode has no colours, no outline and no indentation rules until the next steps: a new line keeps the indentation of the one before.
- A pragma just below a function, with no blank line before the next one, is marked with the next one by `C-M-h`.
- `Mode::Haskell`, `sexp::Table::Haskell` and `Icon::Haskell` join the public API.

## Alternatives considered

- **A reader of oso's own for the colours,** as Groovy has: it would also read `.lhs` and `.hsc`, and half-typed code would spoil less. It knows less of local names. It is what is left if the grammar fails.
- **Each equation a defun of its own:** simpler, but `C-M-h` would mark a part of a function, and `C-M-a` would stop many times in one.
- **Four columns a level:** the author chose two.
