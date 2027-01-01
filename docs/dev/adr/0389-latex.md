# 0389. LaTeX's colours, outline and indentation

- Status: Accepted (the author, 2027-01-01). Step 1 is built.
- Date: 2027-01-01

## Context

`Mode::Latex` has been there since [ADR 0138](0138-language-servers.md), for its language server, `texlab`, with comments, moves by section and environment, and no colours. The author asked for the rest on 2027-01-01.

**The published grammar,** `codebook-tree-sitter-latex` 0.6.1 (MIT, of 2025-12-23), is a package of another project than the grammar's own. Its parser is 940,000 lines of C, about 6 MB in the program, and its open reports name `\verb` and
`expl3`. It was looked at and not run.

**TeX has no fixed syntax:** a macro may change it. What helps a reader is flat: commands, environments, math, comments, and text that is taken as it stands.

## Decision

- **Colours and outline by a reader of oso's own,** `oso_core::latex`, over the line reader that SQL and Groovy have. It adds no dependency and follows no macro.
  - **Math:** `$…$`, `$$…$$`, `\(…\)`, `\[…\]` and the environments of `amsmath`. `\text{…}` in it is text. Math between signs ends with the braces it stands in, and at a blank line at the latest, as in TeX; so one being typed spoils its own paragraph at most.
  - **Text as it stands:** `verbatim`, `lstlisting`, `minted`, `comment` and `filecontents`, to the `\end` of that name; `\verb|…|`, `\lstinline` and `\mintinline`. Nothing in it is a command or a comment.
  - **What a command names,** a label, a source, a file, a package or an address, is told by the command: one that ends in `ref`, holds `cite`, or is among a few. An address may have a `%`.
  - **`@` is a letter** of a command's name, as in packages, and `_` and `:` are between `\ExplSyntaxOn` and `\ExplSyntaxOff`.
  - **An argument is looked for to its end on its line,** and no farther than 1 KB, so that a line costs its length.
- **Math is drawn as a constant, not as a string.** The moves by expression take what is drawn as a string for one, and would pass over the brackets in a formula.
- **The outline** has the parts, chapters and sections, down to subparagraphs, by their titles. Each goes to the next one of its kind or a wider one. A section command that a macro redefines is none.
- **Fences and Org blocks** tagged `latex` or `tex`.
- **The icon** is a sigma in green, drawn by oso, in place of the document (the author, 2027-01-01, by pictures; [ADR 0355](0355-marks-and-icons.md)).

### Steps

1. Colours, outline, fences and the icon.
2. Indentation: two columns a level in an environment, and none in `document` (the author, 2027-01-01). Until then `RET` keeps the column of the line above.

## Consequences

- **Tried on public code,** 1,066 files and 8.4 MB of the textbook OpenLogic, LaTeX's own sources and Awesome-CV, none of them in the repository: no file ends inside a formula or a title. Of 21,467 blank lines 15 cut a formula short; 13 of them stand in
  diagrams within formulas, where the drawing's package allows them.
- The reader knows the environments of math and of text as it stands by name, so one that a document defines is read as ordinary text.
- `oso_core::latex`, `Language::Latex`, `DefunKind::Section` and `Icon::Latex` join the public API, and `latex` the layer of `cabal` in `guardrails/layers.txt`.

## Alternatives considered

- **`codebook-tree-sitter-latex`:** above. A tree of the whole document, for about ten times the size of any other grammar oso has.
