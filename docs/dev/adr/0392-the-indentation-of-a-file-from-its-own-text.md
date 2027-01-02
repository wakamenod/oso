# 0392. The indentation of a file, from its own text

- Status: Accepted (the author, 2027-01-02)
- Date: 2027-01-02

## Context

[ADR 0115](0115-indentation.md) takes a buffer's indentation from EditorConfig, else from
`[modes.<mode>]`, else from the mode's default, and decided "No guessing from the file's text". With
`[save] indent = "all"` ([ADR 0216](0216-reindent-on-save.md)) a file written at another width than
its mode's is then moved whole by its first save, where no EditorConfig speaks for it.

Counted over 6,390 files, public ones and the repository's own, 1.72 million lines in 22 languages,
with every line reindented by the modes' rules: 393,953 lines move at the modes' defaults, 263,273 at the
width this ADR reads, and 217,597 at the best width for each file, which no reading can beat.
Perl was counted apart, in 597 of the files macOS brings, 198,714 lines: 60,636 move at the default,
23,756 at the width read, and no fewer at the best.

## Decision

The author's choices, 2027-01-02.

- **The order is EditorConfig, the file's own text, `[modes.<mode>]`, the mode's default.** What the
  configuration says is how the person likes to write; the text says how this file is written.
- **Size and style are read together** and used as a pair. Where EditorConfig gives a size, the text
  is not read. Where it gives only a style, the text's size counts if its style is the same.
- **The tab width is not read.** A file with tabs does not say how wide they are. A level of a file
  with tabs is one tab, as wide as it is shown.
- **On for everybody;** `[indent] from-text = false` turns it off.
- **In the modes whose rules reindent lines,** but for Go, Dart and dune, whose formatters allow one
  width. Haskell's rules move no line, so nothing is ever read there. YAML, whose lines no rules
  move either, is left for later. Markdown's depth comes from its markers, and other modes' lines
  follow the line before.
- **`M-x set-indentation`** sets a size or `tab` for one buffer while it is open, over every other
  source. That and a save turn a file to another width.

### How the text is read

- **Its first 64 KiB, in whole lines.** Blank lines and lines that start a comment do not count.
- **Tabs are tried** where more indented lines start with one than with spaces. Else the steps in
  from a line to the next are counted, and the two commonest of 2, 3, 4 and 8 columns are tried.
- **The mode's rules decide.** What is tried is taken only if they move fewer of those lines at it
  than at the setting the file would take otherwise, and the one that moves the fewest wins. At a
  tie nothing is read.
- **On the thread that loads the file,** once its text is in: at a visit, a revert, a file read again
  as it changed on disk, and a restart that brings unsaved text over. A mode set by hand reads it at
  once, as `TAB` runs the rules. It does not change while the text is edited.
- **Never in a buffer that may hold secrets** or is not judged yet: agents may run
  `describe-indentation` and read `*Messages*`, and would learn something of the text.
- **`describe-indentation` says so:** "indent size 4 (read from the text)".

### Cost

`text_perf -- indent-from-text`, release build, Apple M-series laptop, with other builds running:

| Rust file | p50 | p99 |
|---|---|---|
| 64 KiB, right as it is | 0.8 ms | 1.1 ms |
| 64 KiB, at another width | 1.3 ms | 2.4 ms |
| 100 MiB, at another width | 1.6 ms | 5.7 ms |

## Consequences

- A file keeps its own width in `TAB`, `RET`, a save and a language server's format.
- **A person's older files keep their older width too.** Setting `[modes.<mode>]` no longer brings
  them to the new one as each is saved; it decides new files, and files whose text does not say.
- Two files of one language in a project without EditorConfig may have two widths, each its own.
- 2 of the 6,390 files move more lines than before, both copies of one generated script of more than
  64 KiB. A second visit's save moves nothing in any of them.
- It does not make every first save small. Even at each file's best width 30 % of the lines of C and
  44 % of those of C++ move, as other brace styles differ from the rules'.
- A file that may hold secrets, as a `.tfvars`, is saved as before.

## Changes to accepted ADRs

Amended on 2027-01-02, the author's decision:

- **ADR 0115,** "No guessing from the file's text (Q16): a file with no EditorConfig takes the
  configuration's or the default setting. Detecting a file's indentation [...] can come later": it
  has come, as above.

## Alternatives considered

- **After `[modes.<mode>]`:** a mode with a size set would still move other people's files whole.
- **Only for the save:** a line typed at one width would be saved at another.
- **The first indented line's width, or the commonest step, unchecked:** simpler, but 135 and 48 of
  the files then move more lines than without it, by 16,742 and 10,523 lines in all.
- **Only the commonest step, checked:** after the first save of two of the files, lines that go on
  with a statement outnumbered the levels, so the next visit read nothing and moved them back.
- **The whole text:** counting alone takes 54 to 76 ms in 16 MiB, where the first 64 KiB take 0.3.
