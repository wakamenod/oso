# 0392. The indentation of a file, from its own text

- Status: Accepted (the author, 2027-01-02)
- Date: 2027-01-02

## Context

[ADR 0115](0115-indentation.md) takes a buffer's indentation from EditorConfig, else from
`[modes.<mode>]`, else from the mode's default, and decided "No guessing from the file's text". With
`[save] indent = "all"` ([ADR 0216](0216-reindent-on-save.md)) a file written at another width than
its mode's is then moved whole by its first save, where no EditorConfig speaks for it.

Counted over 6,390 files, public ones and the repository's own, 1.72 million lines in 22 languages,
with every line reindented by the modes' rules: 393,953 lines move at the modes' defaults, 264,619 at the
width this ADR reads, and 217,597 at the best width for each file, which no reading can beat.
Perl was counted apart, in 597 of the files macOS brings, 198,714 lines: 60,636 move at the default,
23,775 at the width read, and 23,756 at the best.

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
  move either, was left for later, and is read since step 4. Markdown's depth comes from its
  markers, and other modes' lines follow the line before.
- **`M-x set-indentation`** sets a size or `tab` for one buffer while it is open, over every other
  source. That and a save turn a file to another width.

### How the text is read

- **Its first 64 KiB, in whole lines.** Blank lines and lines that start a comment do not count.
- **Tabs are tried** where more indented lines start with one than with spaces. Else the steps in
  from a line to the next are counted, and the two commonest of 2, 3, 4 and 8 columns are tried.
- **The mode's rules decide.** What is tried is taken only if the lines they move at it are
  fewer than two thirds of those they move at the setting the file would take otherwise, and the one that moves the
  fewest wins. Else nothing is read.
- **On a thread of its own,** once the file's whole text is in and it is judged: at a visit, a revert,
  a file read again as it changed on disk, and a restart that brings unsaved text over. A command in
  the buffer before the answer, and a mode set by hand, read it at once, as `TAB` runs the rules. It
  does not change while the text is edited.
- **Never in a buffer that may hold secrets** or is not judged yet: agents may run
  `describe-indentation` and read `*Messages*`, and would learn something of the text.
- **`describe-indentation` says so:** "indent size 4 (read from the text)".

### Cost

`text_perf -- indent-from-text`, release build, Apple M-series laptop, with other builds running, one reading:

| Rust file | p50 | p99 |
|---|---|---|
| 64 KiB, right as it is | 0.8 ms | 1.1 ms |
| 64 KiB, at another width | 1.3 ms | 2.4 ms |
| 100 MiB, at another width | 1.6 ms | 5.7 ms |

### Step 2, as built

Built on 2027-01-02.

- **After the load, not on its thread,** as this ADR first had it: only then are the file's mode, which
  a shebang can give, and whether it may hold secrets known. A reload, a restart and a change of the
  configuration take the same way. The readings asked for at one time share one thread, and with
  none no thread starts.
- **No thread where the answer could not matter:** EditorConfig gives the size, the mode's rules
  reindent no line or its formatter allows one width, the file is withheld, or `from-text` is off.
- **No file gets two widths.** Every command settles the reading of its buffer before it runs, on the
  UI thread, if the answer is still to come; the thread's then counts for nothing. So `TAB`, `RET`, a
  typed closer, a save and the format a save asks a server for all go by the same width. It costs
  one command, once after a load, a reading: at most 3.6 ms in any of 6,987 files and 0.02 ms in the
  middle one, on a busy Mac, where a key may take 8.
- **A late answer lands nowhere else.** Each reading has a number, and only the newest one of a buffer
  is taken. A killed buffer, another mode, a second reload and `from-text = false` drop the older.
- **What was read stays when a secret is yanked in later:** it was read from ordinary text. A file that
  may hold secrets when it is read again keeps the answer from before, and is not read.
- **A width has to fit clearly better,** where step 1 took any that moved one line fewer. In a file out
  of place throughout, one line that stood by chance at two columns set the width, and `C-M-\` put the
  whole file at two: three of its lines move at two columns, and four at four. So now it counts only if
  the lines it moves are **fewer than two thirds of the lines the rules move without it**, both counted
  over the 64 KiB read. Such a file goes to its mode's setting.

  Two thirds, by what a first save then moves in the 6,390 files. The rows of step 1 and of the rule
  are the reader's own counts; the others a script's, from the same runs of the rules, which gives
  those two exactly:

  | Lines moved, of those moved without it | Files read | Lines moved | Files worse |
  |---|---|---|---|
  | any fewer (step 1) | 723 | 263,273 | 2, by 470 lines |
  | at most three quarters | 680 | 263,672 | 0 |
  | **fewer than two thirds** | 665 | 264,619 | 0 |
  | at most a half | 647 | 267,274 | 0 |
  | at most a third | 616 | 271,187 | 0 |

  Three quarters would still take the file above, which stands at just that. From a half down, files
  with a width of their own are lost: C and C++ whose braces stand elsewhere than oso's rules put them,
  so that many lines move at any width.
- **What that costs:** 1,346 lines more, in files no longer read. They are mostly C and C++ of that kind,
  which go to the mode's setting as before this ADR, and the two copies of one generated script that
  were worse for being read.
- **Small files** decide by few lines. One indented line sets the width, as nothing in the file speaks
  against it, and so does one of two. Of three, two have to be right at it.
- **After `C-x C-w`** a file is read if nothing was found in its text before, as the EditorConfig of its
  new place may give no size where the old one did.
- **A change of `[modes.<mode>]`** gives the new setting to files whose text did not say. What was found
  stays, though it was compared with the setting before, until the file is read again.

### Step 3, as built

Built on 2027-01-02.

- **`M-x set-indentation`** takes 1 to 32, `tab`, or `auto` for what the other sources say. It goes over
  all of them, for the buffer while it is open: also through a reload, another mode and `C-x C-w`.
- **It moves no line,** and says what does: "Indented by 4 spaces, set by hand. C-x h C-M-\ moves the
  lines to it".
- **Its prompt shows what is in force,** and where it came from, as the row selected. An empty answer
  leaves it so. The row `auto` says what that would give, also while something is set by hand.
- **Agents may not run it** (`Person`): they have no need of it, and through it the person's next save
  could move a whole file that they did not ask to be moved.
- **Refused** in dune files, which have one width, `tab` in YAML, and anything in an internal buffer.
- **A restart of oso forgets it,** as it forgets a mode set by hand.

### Step 4, as built: YAML

Built on 2027-01-02, the author's choice. For `RET` and `TAB`, as in a compose file indented by four.

- **No save moves a YAML line, as before,** whatever `[save] indent` says, and `C-M-\` refuses it: in YAML
  a line's indentation is what it means.
- **A reader of its own counts** how far the first line under a key stands in from it, past the key's
  `- ` markers. List items say it only in a file where no mapping stands under a key, as many put the
  `- ` at the key's own column. The text of block scalars, quoted texts over lines, lines inside open
  `[` or `{`, blank lines and comments do not count. All documents of the 64 KiB count together.
- **The check is `RET`:** a width counts only if `RET` puts fewer than two thirds as many of those lines
  elsewhere by it as by the setting taken otherwise.
- **Counted over 487 files:** 418 go in by two and 6 by four, where `RET` puts 105 of 188 lines right and
  not 61. In 63 no mapping stands under a key; one of them has its lists at four.
- **`TAB` also stops at the columns of the lines around** (the author's choice): in a file of four the
  keys of a list's item stand between the levels, as `ports` at 6 under a `- name` at 4. In a file of
  two those columns are levels already: of 29,051 lines of such files 3 have a stop more, in a file
  whose list stands one column in. This amends
  [ADR 0164](0164-indenting-the-web-languages-and-go.md).
- **Cost:** at most 0.4 ms to read, and 0.5 ms for `TAB` at 1000 cursors, in texts of up to 2.5 MiB made
  to be odd: deep, unclosed, one line, blank. Past a command's budget `TAB` has the levels alone.
- **After a key whose block is a list,** `RET` goes the mappings' width in, though some files put the `- `
  less far: it cannot know which comes. `TAB` goes on from there.
- **A server that formats YAML is told the width read,** four where it was told two: a save with `[save]
  format` on, or `lsp-format-buffer`, then asks for such a file's own width.

## Consequences

- A file keeps its own width in `TAB`, `RET`, a save and a language server's format.
- **A person's older files keep their older width too.** Setting `[modes.<mode>]` no longer brings
  them to the new one as each is saved; it decides new files, and files whose text does not say.
- Two files of one language in a project without EditorConfig may have two widths, each its own.
- None of the 6,390 files moves more lines than before, and a second visit's save moves nothing in any
  of them.
- It does not make every first save small. Even at each file's best width 30 % of the lines of C and
  44 % of those of C++ move, as other brace styles differ from the rules'.
- A file that may hold secrets, as a `.tfvars`, is saved as before.

## Changes to accepted ADRs

Amended on 2027-01-02, the author's decision:

- **ADR 0115,** "No guessing from the file's text (Q16): a file with no EditorConfig takes the
  configuration's or the default setting. Detecting a file's indentation [...] can come later": it
  has come, as above.
- **ADR 0164,** `TAB` in YAML: "the deepest the line before allows, then each level out to 0": and the
  columns of the lines around, as step 4 says.

## Alternatives considered

- **Any fewer lines, or another share than two thirds:** see step 2, as built.
- **After `[modes.<mode>]`:** a mode with a size set would still move other people's files whole.
- **Only for the save:** a line typed at one width would be saved at another.
- **The first indented line's width, or the commonest step, unchecked:** simpler, but 135 and 48 of
  the files then move more lines than without it, by 16,742 and 10,523 lines in all.
- **Only the commonest step, checked:** after the first save of two of the files, lines that go on
  with a statement outnumbered the levels, so the next visit read nothing and moved them back.
- **The whole text:** counting alone takes 54 to 76 ms in 16 MiB, where the first 64 KiB take 0.3.
