# 0389. LaTeX's colours, outline and indentation

- Status: Accepted (the author, 2027-01-01 and 2027-01-02). Steps 1 and 2 are built.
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
2. Indentation: two columns a level in an environment, and none in `document` (the author, 2027-01-01).

### Indentation, as built

LaTeX's authors indent by habit, as no formatter is usual, and a save may reindent a whole file. So the rules move a line only where what the file itself does leaves no doubt (`oso_core::indent::latex`):

- **An environment adds one level,** and its `\end` goes back to the line of its `\begin`. Text outside every environment stays where it is written, and what `document` holds is such text (the author, 2027-01-01 and 2027-01-02).
- **An environment whose first line stands flush with its `\begin` keeps its lines flush** (the author, 2027-01-01). The first line is the first that is neither blank nor a comment, whatever it starts with: an `\item` and a `\label` are one.
- **A line deeper than the first one stays as much deeper** (the author, 2027-01-02), so that a drawing and a command's arguments keep their shape. An `\item` stands with the first line. The cost: `TAB` does not pull back a line that stands too deep.
- **These stay as they are written** (the author, 2027-01-01): text as it stands with the line of its `\end`, as blanks there are text; lines in math over several lines; lines in braces or a `[` at a line's end that an earlier line left open; and an
  `\end` with no `\begin`. A new line there goes where the line before is.
- **A save leaves `.sty` and `.cls` files alone** (the author, 2027-01-01): they are program code laid out by hand, and a save would have moved three of four lines of LaTeX's own. `TAB`, `RET` and `C-M-\` indent there. `.tex` and `.ltx` files are reindented.
- **A second save moves nothing.** A test holds that for random files of these lines.
- **A pass starts at a sectioning command at column 0,** or at the text's start, as a save does. One that starts at a section first reads the text before it from the start, up to 64 KB, by the same rules. So `TAB` and `RET` put a line where a save does: they know
  what the document defined, what is open, and whether the section is but text as it stands. At a section past those 64 KB they know only what was defined within them. There a `\section` at column 0 in text as it stands is taken for a section: the lines after it still
  stay, as text outside every environment does, but one after a `\begin` in that text may move by `TAB`. A save does not move it.
- **Environments of text as it stands that a file defines itself** by `listings`, `fancyvrb`, `minted` or `tcolorbox` are known from there on, up to 32 in a file, in the colours too; by `TAB` and `RET` past 64 KB, if they are defined within the first 64 KB. One past that number is read as ordinary text, and a save may move its lines.

## Consequences

- **Tried on public code,** 1,066 files and 8.4 MB of the textbook OpenLogic, LaTeX's own sources and Awesome-CV, none of them in the repository: no file ends inside a formula or a title. Of 21,467 blank lines 15 cut a formula short; 13 of them stand in
  diagrams within formulas, where the drawing's package allows them.
- **Reindenting the same files,** the `.tex` ones: it moves 2.0 % of the 71,631 lines of OpenLogic, 7.2 % of Awesome-CV's 1,452 and 0.6 % of the 93,691 of LaTeX's own, and none a second time. With a level in every environment it would be 39.6 %, 43.5 % and 59.4 %, roughly
  counted.
- The reader knows the environments of math by name, so one that a document defines is read as ordinary text, and so is one of text as it stands that it defines through a macro of its own.
- `oso_core::latex`, `oso_core::indent::latex`, `Language::Latex`, `DefunKind::Section` and `Icon::Latex` join the public API, and `latex` the layer of `cabal` in `guardrails/layers.txt`.

## Alternatives considered

- **`codebook-tree-sitter-latex`:** above. A tree of the whole document, for about 6 MB in the program.
