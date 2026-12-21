# 0334. A diff mode for unified diff files

- Status: Accepted (the author, 2026-12-21, from pictures of a draft)
- Date: 2026-12-21

## Context

A `.diff` or `.patch` file opens as plain text in `Fundamental`: its headers, hunks, added and
removed lines all look alike, and nothing moves by hunk or file or goes from a hunk to the file
it changes.

oso already shows diffs in its own buffers: a review's panes
([ADR 0199](0199-the-reviews-diff-aligned-and-marked.md)) and a git status's hunks
([ADR 0127](0127-source-control-and-github.md)), with the faces `DiffAdded`, `DiffRemoved`,
`DiffHunkHeader` and `DiffFileHeader` and their bands, whose contrast every built-in theme's
tests hold. Those buffers are written by oso; a diff file is the person's text, highlighted by
the syntax worker ([ADR 0111](0111-tree-sitter-highlighting.md)) as Org's is
([ADR 0228](0228-org-mode-showing-org-files-and-tangling.md)): a line reader, with no grammar.

The author asked on 2026-12-21 for a mode for unified diff files, in the spirit of Emacs's
diff-mode: coloured by each line's start with no new dependency, moving by hunk and file, and
`RET` going to the source file and line a hunk refers to. Applying or reverting hunks is not
part of it.

## Decision

### Which files

- **By name:** `.diff`, `.patch` and `.rej`, ignoring ASCII case, take `Mode::Diff`, named
  `Diff` in the modeline. `M-x diff-mode` sets it by hand, reach `Look`.
- **By its first lines,** for a file whose name gives `Fundamental`, judged ordinary, read once
  its text is all in, as a picture's leading bytes are read
  ([ADR 0231](0231-images-and-pdfs.md)): a first line `diff --git `, the `From <40 hex digits>
  <date>` line `git format-patch` writes, or a first line `--- ` above a second `+++ `. A file
  that may hold secrets keeps `Fundamental`. Only these two lines are read, at most 1 KiB each.

### What a line is

`oso_core::diff` reads a diff from its first line, one pass, linear in the number of lines:

- **Inside a hunk,** as its header's counts say (`@@ -a,b +c,d @@`, a missing count being 1),
  a line is context (` `, or an empty line whose space was taken off), removed (`-`), added (`+`)
  or `\ No newline at end of file`, whatever follows its first character. So a removed
  `-- comment` is never a file's header, and a hunk that ends short ends at the first line that
  cannot be its.
- **Outside a hunk,** a file's header is a `diff ` line, git's extended header lines (`index`,
  `old mode`, `new mode`, `new file mode`, `deleted file mode`, `similarity index`,
  `dissimilarity index`, `rename from`/`to`, `copy from`/`to`, `Binary files`), `Only in`, and a
  `--- ` line right above a `+++ ` line, with that `+++ ` line. Every other line is plain: a
  commit message's `- item` before the first file, a mail's headers, `-- ` and git's version at a
  patch's end.
- Only the first 1 KiB of a line is read.

### Colours

- **A line is drawn whole in its kind's face,** with the band git status draws behind it
  (ADR 0127, step 1d): a file's header and a hunk's header in `DiffFileHeader` and
  `DiffHunkHeader` on the headers' band, added lines in `DiffAdded` on the added band, removed
  lines in `DiffRemoved` on the removed band. `\ No newline at end of file` is a comment. Context
  and plain lines keep the text's colour. No face is added: each pair is one the themes' tests
  already hold (text on its own band at 7:1 in `dark` and `light`).
- **The syntax worker colours it,** never the UI thread: `Language::Diff` has no grammar, and its
  parse is `oso_core::diff`'s pass over the whole text, as Org's (ADR 0228). Only the lines whose
  kind changed since the last pass are painted again, with those an edit touched; an edit of a
  hunk's counts recolours the lines it takes in or lets go. The size and time limits of ADR 0111
  hold, as for every language.
- Words are not refined within a line, as a review's are. A combined diff's `@@@` hunks and a
  context diff's `***` stay plain.

### Read-only, and its keys

- **A diff file opens read-only,** so that its keys can be letters. `C-x C-q`
  (`diff-toggle-read-only`, in diff mode only) lets it take typing, and again makes it
  read-only. While it takes typing, the letters type and only the `M-` keys, `C-c C-c` and
  `C-x C-q` below are the mode's. Another mode forgets it: a diff set to diff mode again is
  read-only. A diff made read-only again still saves what was typed.
- **Keys while read-only,** as Emacs's diff-mode has them:

  | Key | Command | Does |
  |---|---|---|
  | `n`, `M-n` | `diff-hunk-next` | to the next hunk's header |
  | `p`, `M-p` | `diff-hunk-prev` | to the previous hunk's header, or this one's from inside it |
  | `N`, `}`, `M-N` | `diff-file-next` | to the next file's first header line |
  | `P`, `{`, `M-P` | `diff-file-prev` | to the previous file's, or this one's from inside it |
  | `RET`, `o`, `C-c C-c` | `diff-goto-source` | the source file at the line, below |
  | `q` | `quit-window` | |
  | `SPC`, `DEL` | `scroll-up-command`, `scroll-down-command` | |
  | `<`, `>` | `beginning-of-buffer`, `end-of-buffer` | |
  | `?` | `describe-mode` | |

  A count moves that many hunks or files. With nowhere to go the cursor goes as far as there is,
  and the echo area says `No next hunk` or `No previous file`. Every cursor moves (multiple
  cursors), each from its own line. The moves read lines from the cursor outwards on the UI
  thread, at most 96 bytes of each, within a command's walk budget
  ([ADR 0058](0058-word-motion-prefix-argument-and-secret-positions.md)), as Markdown's heading moves do. Read so, with no
  pass from the first line, a removed `--- ` right above an added `+++ ` is a file's start to
  `N` and `P`, though its colours say otherwise.
- The moves are reach `Look`; `diff-goto-source` and `diff-toggle-read-only` are `Person`:
  the one opens a file a path in the text names, as `git-visit` does, and the other lets a file
  take typing, as `dired-toggle-read-only` does.
- **Trailing whitespace is not marked** in a diff: the space git writes before an empty context
  line would be marked on every one (the author's choice, 2026-12-21).

### Going to the source: `diff-goto-source`

- **The side:** on a removed line, the old file (`---`) at its old line; on any other line of a
  hunk, the new file (`+++`) at its new line; on a header, the new file at the hunk's first line,
  or the file's first. A side whose path is `/dev/null` gives the other. `C-u RET` takes the
  other side.
- **The line** is the hunk's start on that side plus the lines of that side above the cursor in
  the hunk; **the column** is the cursor's, less the line's first character.
- **The path** comes from the file's `---` or `+++` line, cut at a tab and with git's quotes taken
  off, else from `rename to`/`copy to`, else from `diff --git a/X b/X` when both halves agree.
- **Where it is looked for:** a relative path against the diff file's directory, then its
  project's root; at each, with a first `a/` or `b/` taken off first (git's), then as written,
  then with its first directory taken off (`-p1`). A `..` in it is followed, and an absolute
  path is looked for as written and nowhere else (the author's choice, 2026-12-21): a diff made
  with `diff -u /etc/a /etc/b` goes to its file. The first that is a regular file opens, in the
  window the diff is in, at the line, once the look ends and only while that window still shows
  the diff. The look runs on a thread of its own, as a session's `RET` on a path does
  ([ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md)), at most four at once,
  and never touches a path on another computer or a device, nor one a link leads there.
- **When none is there,** nothing opens and the echo area says so, naming the path as the diff
  writes it and where it looked: `No file b/src/screen.rs in /w/weather/patches or /w/weather`,
  or `No file /etc/hosts`.
- It only reads a path the diff names and opens it as `C-x C-f` would, in a window the person
  sees; it takes the person's key, so no agent opens a file by a diff it wrote.

### The agent channel

A diff's buffer may be shown to an agent: its keys only move and visit, as Help's
([ADR 0247](0247-help-in-another-window.md)). `diff-goto-source` stays the person's.

## Where it lives

- **`oso-core`:** `diff` (new): the line reader, a hunk's header, a header's path and the first
  lines' test, and `diff::source`, where a line comes from; `motion::diff`, the moves;
  `Mode::Diff`; the first lines read with a picture's leading bytes (`buffer/naming.rs`);
  `ReadOnly::Diff`, a diff not yet let take typing; `Editor::request_first_visit`, a visit of
  the first of several places the host looks at; a diff's bands beside a git status's
  (`editor/reviews/cells.rs`), and no trailing whitespace marked (`editor/aids.rs`).
- **`oso-syntax`:** `Language::Diff`, with no grammar; `document/diff.rs`, its pass and painting,
  as `document/org.rs`.
- **`oso`:** `commands/diff.rs` (the moves, `diff-goto-source` and `diff-toggle-read-only`),
  `bindings/diff.rs` (the two keymaps), `app/diff_visits.rs` (the look on a thread), and
  `diff-mode` in `commands/modes.rs`.
- **No new crate, crate edge or dependency.** `oso-core` gains a public module, `diff`, on the
  layer of `org` and `syntax` (`guardrails/layers.txt`); its public API gains `Mode::Diff`, the
  `diff` module's items, the moves, `FirstVisit` and a `ReadOnly` variant; `oso-syntax`'s gains
  `Language::Diff`.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- **[ADR 0111](0111-tree-sitter-highlighting.md), "Languages and modes":** "The mode comes from
  the file's name only" holds, as amended by ADR 0192 and ADR 0231, but for a file whose name
  gives `Fundamental`: its first two lines may give diff mode, as above. A language may have no
  grammar and a line reader, as Org has.
- **[ADR 0127](0127-source-control-and-github.md), step 1d:** the bands of a status's hunks are drawn behind
  a diff file's lines too, and behind its file's headers.

## Consequences

- A patch reads as a review's and a status's diffs do, in every theme, with no new colour to
  check.
- A patch can be read with one hand: `n`, `p`, `N`, `P`, `RET`, `q`.
- Editing a diff file takes `C-x C-q` first; a patch is rarely edited by hand.
- A text whose first lines look like a diff but are not one (a Markdown note quoting one, named
  `.txt`) opens in diff mode; `M-x fundamental-mode` takes it back.

## Alternatives considered

- **A tree-sitter grammar for diffs:** a new dependency, and a grammar reads a line as its start
  says anyway; the counts that tell a removed `-- comment` from a header are no grammar's.
- **Each line by its start alone, no pass:** simpler, but a commit message's `- item` would be
  red, and a removed `-- comment` above an added `++ x` would read as a file's header.
- **Writable by default, with only `M-` keys:** Emacs's default, but the person mostly reads a
  patch, and letters move with one hand.
- **The diff's colours with no bands:** the header faces are only held to their contrast on the
  headers' band, and a review and a status draw bands; the same look in all three.
- **Absolute paths and `..` refused,** kept to the diff's directory and project: a patch someone
  sent could not then open another file of the person's by a key. The author chose to open them
  as written (2026-12-21): the key is the person's, the file opens where they see it, and a
  diff of files outside a project is common.
- **`C-x C-q` as the global `read-only-mode`:** oso has none yet; the toggle is diff mode's own.
- **Trailing whitespace marked as elsewhere:** an empty context line's space would be marked on
  every one.
