# 0228. Org mode: showing .org files and tangling

- Status: Accepted, amended by 0240, 0246, 0348 (a src block in SQL, which has no grammar) and 0351
  (the colours of emphasis, bullets, markers and code, and level 2's size); the colours of heading
  levels 2 to 6 in `dark` and `light`, as amended (2026-12-29)
- Date: 2026-12-05

## Context

The roadmap lists an "org subset" after M4, and `open-questions.md` asks for the exact command
subset for Org. [ADR 0006](0006-display-model.md) designed FoldMap and InlayMap with Org as
their first user, but neither is built: `display-model.md` says there are no placeholder layers.

The author keeps their editor configuration as literate Org files and tangles them into the
files programs read: Emacs's init files, shell and window-manager configs, a keyboard
remapper's JSON and oso's own `config.toml`. Their Emacs, read for this ADR (its settings, Org
9.8.10, org-modern and modus-themes 5.3.0, none of it copied, ADR 0020), does this:

- **Display:** headings coloured by level, normal weight, level 1 a little taller; the body
  indented virtually by level (org-indent); the last star drawn as a level bullet and leading
  stars as blanks (org-modern); emphasis markers hidden; links shown by their description;
  `#+` keyword lines and drawers dim, the title in its own colour; src blocks highlighted in
  their own language on a slightly lighter background; list bullets replaced; tables drawn with
  rules. Files open with headings only (`content`), drawers folded, and `TAB` / `S-TAB` cycle.
  Text is monospace, as in oso.
- **Tangle:** `org-babel-tangle` writes each block to the file its `:tangle` header names, and
  an after-save hook tangles the files of one directory on every save. The files use file-level
  `#+PROPERTY: header-args`, block-level `:tangle`, `:mkdirp`, `:tangle-mode`, `:shebang` and,
  in one file, `:noweb yes` assembling a JSON file from named blocks, two levels deep, with
  indented references. Target paths are absolute or under `~`, some with spaces, some in oso's
  configuration directory.
- **What the config files hold:** about 155 src blocks, most of them Emacs Lisp, then shell,
  TOML, JSON, Lua and JavaScript; the largest body is 17.6 KB, six are over 8 KiB. Headings
  to level 3, one property drawer a file, keywords, lists, a few tables, links and emphasis.
  No TODO keywords, tags, timestamps or footnotes.

What oso has: no Org mode and no `.org` extension; no Emacs Lisp or Lua grammar; nested
grammars for Markdown fences and HTML elements (ADR 0111 step 7,
[ADR 0157](0157-highlighting-html-css-json-and-yaml.md)) driven by a tree-sitter host, with a
16 KiB cap; one `Heading`, `Link` and `Markup` class with no levels, and no strike-through; a
safe save pipeline ([ADR 0059](0059-safe-save-and-the-exit-guard.md)); and `Reach::Person`,
which the agent channel never runs ([ADR 0085](0085-agent-channel-and-oso-mcp.md)).

The plan behind this ADR was written outside the repo from the author's files; its eleven
questions were answered by the author on 2026-12-05, through the space's orchestrator.

## Decision

The author's choices of 2026-12-05 are marked "(the author)". The public surface in "Public
items" was approved by the author as written; a later step that changes its shape goes back to
the author through the orchestrator.

### 1. A mode and a parser of oso's own

- **`.org` opens in `Mode::Org`.** Opening one executes nothing: display reads `#+STARTUP` for
  visibility only; there is no `#+SETUPFILE` or `#+INCLUDE` fetching, no `#+BIND`, no babel
  evaluation and no Lisp.
- **A hand-written, line-oriented parser in a new public module `oso_core::org`,** pure
  functions over the rope, written from Org's syntax document and its observed behaviour, with
  no Org Lisp copied. Highlighting, the outline (folding and heading motion) and tangle share
  it. It is linear in the text and bounded on crafted input (a 10 MB line, 100k stars, unclosed
  blocks, a million bullets).
- **Not tree-sitter-org** (below): Org's structure is lines (headings at column 0,
  `#+begin_…`/`#+end_…`, `:DRAWER:`/`:END:`, `|` tables, bullets), and inline markup would need
  hand rules anyway.

### 2. Highlighting

- **On the syntax worker, as an engine of oso-syntax with no tree-sitter grammar**
  (`Language::Org`), under ADR 0111's limits: pieces, slices, the 2 s budget, the
  too-slow failure. ADR 0147's rule holds: a text with a line longer than 16 KiB is not
  highlighted, as in every grammar.
- **Src blocks are parsed with oso's grammars** through `document/nested`, which is given byte
  ranges from Org's parser rather than tree-sitter nodes. A piece widens to the whole of each
  block it meets, as for a fence (step 4 bounds it to one block past a piece's own bytes: see
  "Step 4 as built"). The block's language word picks a grammar by a fixed alias
  table, ignoring ASCII case: `sh`, `shell` and `bash` are Bash; `js` JavaScript; `toml`,
  `json`, `yaml`, `html` and the other compiled-in names themselves; `emacs-lisp` and `elisp`
  Emacs Lisp and `lua` Lua once their grammars land (5). Any other word stays plain, and so does
  `markdown`, as in ADR 0111. Nothing reads a block's content to guess its language.
- **Org's own cap, `org::MAX_SRC_BYTES` = 64 KiB,** delimiter lines included (the author:
  the 17.6 KB JSON block must be highlighted). Markdown fences and HTML elements keep
  `MAX_FENCE_BYTES`, 16 KiB. A block over the cap stays plain, its delimiter lines still in the
  meta face. ADR 0111 step 7 turned down 64 KiB for fences, as about 5 ms a block brings a slow
  machine near a slice; so step 4 measures crafted 64 KiB bodies in every grammar a block can
  name, many blocks at the cap in one view and typing inside one, and **drops the cap to
  32 KiB if the worst of them does not stay within the slice and time budgets at 64 KiB**
  (32 KiB still holds 17.6 KB with 1.8× headroom). The measurement and the number chosen are
  recorded here as step 4's as-built section. (Step 4 set 32 KiB: see "Step 4 as built".)
- **Literal `<<name>>` text in a block with no `:noweb`** is code like any other and is
  highlighted as its grammar reads it.

### 3. Faces

- **New highlight classes,** each a `Face` in all three themes under the contrast check:
  `OrgHeading(level)` for levels 1 to 8; `OrgMeta` for keyword lines, drawers, block delimiters
  and header args; `OrgTitle`; `OrgProperty` for a drawer's keys; `Verbatim` and `Code`;
  `Strong`, `Emphasis`, `Underline` and `Strike`; `Bullet`, `Table`, `Todo`, `Done`, `Tag`,
  `Date` and `Checkbox`. `Link` and `Markup` are reused.
- **Colours are oso's palettes, with Org's shapes** (the author): what Emacs colours, dims,
  underlines or hides is matched; no hex value comes from the author's theme or another
  ([ADR 0027](0027-theme.md), [ADR 0089](0089-built-in-themes-switched-at-run-time.md)).
  Heading levels take distinct hues, normal weight, and **level 1 is bold** in place of a taller
  row (the author). Stars are dim. (Amended by ADR 0246, PR 6: level 1 is now drawn 1.2 times
  larger, at normal weight, as the author's face is.)
- **oso-render gains a strike-through attribute** for `Strike`. Until it drew (step 13), struck
  text was dim; it is now in the text's colour with a line through it, as Emacs's
  `:strike-through t`.

### 4. The look, in stages

1. **Faces,** with markers, stars, brackets and link targets shown in a dim face.
2. **Folding,** once FoldMap is built: `org-cycle` (`TAB` on a heading; elsewhere `TAB`
   indents as now), `org-global-cycle` (`S-TAB`), `content` visibility at open with drawers
   folded unless `#+STARTUP` says otherwise, ` ▼` after a folded heading, isearch revealing a
   match inside a fold, and heading motion on `C-c C-n`, `C-c C-p`, `C-c C-f`, `C-c C-b` and
   `C-c C-u`.
3. **Same-width replacements,** a display character per cell, so no layout changes: the last
   star as the level bullet and leading stars as blanks; `-` and `+` bullets as `◦` and `*` as
   `•`; table rules in box drawing. Copy yields the original text.
4. **Concealment through InlayMap:** emphasis markers, link brackets and targets (a link shows
   its description) and `#+` are hidden, **except on a line that holds a cursor,** where the text
   shows as typed (the author); with several cursors, each cursor's line. Org-indent's virtual
   indentation came with it in the first plan; it is now step 12a, built before step 11 through
   line prefixes ([ADR 0237](0237-line-prefixes-org-indent-mode.md)), as it needs no InlayMap.
5. **Last** (the author): the src block background band, which needs a second decoration layer
   under the syntax runs, and taller level-1 rows once variable row heights are built.

FoldMap and InlayMap may get ADRs of their own when they are built. Checkbox icons are not
drawn, as oso's fonts lack the author's icon font.

### 5. Emacs Lisp and Lua

- **`tree-sitter-elisp =1.7.2`** (MIT, no external scanner) and **`tree-sitter-lua =0.5.0`**
  (MIT, a small C scanner, read before it is added) are added (the author), each through the
  add-dependency steps with `just deny` and `just audit`, with oso's own queries.
- They give `Language::Elisp` and `Language::Lua`, and `Mode::EmacsLisp` (`.el`; `.el.gz` is
  not opened as Lisp) and `Mode::Lua` (`.lua`). Org blocks and Markdown fences name them.
- Haskell, XML, diff and conf blocks stay plain. (Haskell's are coloured since
  [ADR 0375](0375-haskell.md), step 2.)

### 6. Tangle: what is supported

Matched byte for byte with Org 9.8.10's `org-babel-tangle`:

- **`:tangle`** `no` or a path: absolute, `~/…`, or relative to the Org file's directory, a
  value running to the next white space followed by `:`, so spaces are allowed.
- **Header precedence,** low to high: Org's defaults; `#+PROPERTY: header-args` then
  `header-args:LANG`, with the `+` forms appending; the enclosing subtrees' `:header-args:` and
  `:header-args:LANG:` properties, outward to inward; the `#+begin_src` line; `#+HEADER:` lines.
  (Corrected in step 5: see "Step 5 as built".)
- **`:mkdirp`** `yes`, `no` or absent. **`:padline no`.**
- **`:tangle-mode`** as literals, never evaluated: `oNNN`, `rwxr-xr-x`, chmod symbolic notation
  based on `0644`, and the exact shape `(identity #oNNN)`. **`:shebang`** gives `0755` without
  `:tangle-mode`, as Emacs does.
- **`:noweb`** `yes`, `tangle`, `no` and `strip-tangle`: `#+NAME:` and `:noweb-ref` targets,
  `:noweb-prefix` (default yes) and `:noweb-sep`, and a referenced block expanded again by its
  own `:noweb`.
- **Bodies:** comma unescaping on lines starting with optional indentation and `,*`, `,#+`,
  `,,*` or `,,#+`; common indentation removed, a tab counting 8; leading and trailing blank
  space trimmed. A file is its blocks in document order, each but the first after a padline,
  the shebang before the first that has one, each body followed by a line break.
- **Skipped:** blocks under a `COMMENT` heading or in an `:ARCHIVE:` subtree.
- **Scope:** the whole file (`C-c C-v t`, also `C-c C-v C-t`); with `C-u` the block at point; with
  `C-u C-u` the blocks of point's target, as in Emacs.

### 7. Tangle: what is refused, ignored or different

**Refused** with the file's line, and then **nothing is written**:

- `:comments` other than `no`; `:var`, `:prologue` and `:epilogue`; `<<name(args)>>`; any
  Lisp-looking header value other than `(identity #oNNN)`; `:tangle yes`, which needs an
  extension table (a fixed one can come later).
- **An unresolved noweb reference** (the author). Emacs writes `""` silently; a correct file
  gives the same bytes either way.
- **Noweb cycles and runaway expansion:** bounded by depth (64), by total output (64 MiB per
  run) and by the number of targets (256 per file).
- **A target that is a directory, not a regular file (a FIFO, a device) or the Org file itself.**
- **A read-only target** (the author). Emacs deletes and re-creates it; oso does not override
  protection silently.

**Ignored,** as evaluation and export only: `:results`, `:exports`, `:eval`, `:session`,
`:cache`, `:hlines` and `:lexical`.

### 8. Tangle: writing the targets

- **The bytes are Emacs's:** same content, same final newline, and the coding Emacs would
  write: UTF-8 and LF unless the target's text names another (see "Codings as built"), so a
  file tangled from either editor does not churn the programs that watch it.
- **Planned whole first.** The plan for every target is computed before anything is written;
  any refusal writes nothing. Then each target is written, and a write error on one does not
  stop the others; every outcome is reported.
- **An unchanged target is not touched:** no write, its mtime and mode kept.
- **A changed target is replaced without asking,** as Emacs does, through ADR 0059's safe
  save rather than Emacs's in-place write, on the saver's side, never the UI thread: a symlink
  is followed and its target written; an existing file keeps its mode, owner and ACLs unless
  `:tangle-mode` or `:shebang` sets the mode; a new file takes the umask's mode; `:mkdirp`
  makes the missing directories. **Hard links break** (the author), as ADR 0059 accepts. A
  program that rewrites its own file between tangles loses that change, as in Emacs: the report
  names the target as written.
- **A buffer visiting a target** reloads by [ADR 0083](0083-reloading-files-changed-on-disk.md)'s
  rules; a modified one is not overwritten: that target is skipped and reported as a conflict.

### 9. Tangle: reach and the one-time question

- **`org-babel-tangle` is `Reach::Person`.** The agent channel never runs it, and `oso mcp` gets
  no tangle tool.
- **Any `.org` file may tangle,** by command and after the person's saves, with no directory
  list (the author), and may write any path it names, outside the project and in oso's
  configuration directory included: agents may never save there
  ([ADR 0108](0108-the-user-configuration-file.md)), the person may.
- **The safeguard is one question per file and target set** (the author):
  - The first time a file would tangle, oso plans it, then asks `Tangle FILE into these N files?
    (y or n)` with the whole target set listed in a window popped up below the selected one,
    as Emacs's `dired-mark-pop-up` lists marked files (the author, 2026-12-06; see step 6 as
    built).
  - `y` writes and remembers the file with its target set. `n` writes nothing and remembers
    nothing, so the next attempt asks again.
  - A later tangle with the same set asks nothing. One whose **set changed** (a target added,
    removed or renamed) asks again, listing the new set and marking what is new.
  - **A buffer the agent channel edited since its last tangle asks again** (the author, Q11),
    even with the set unchanged: the question says an agent changed the file and lists the
    targets. Edits the person types do not ask. Without this, an agent's `change` to a block of
    an approved file would reach its targets on the person's next save.
  - **A file changed outside oso since its last tangle asks again** (the author, 2026-12-05),
    as an agent's edit does: the buffer was read again from disk (a revert, or an auto-revert
    after a `git pull`, a sync or an agent's shell wrote it), or the file on disk differs from
    what oso last saved or read. The question says the file changed outside oso and lists the
    targets. Without this, text that came in from disk would reach an approved file's targets
    on the person's next save.
  - The set is the plan's resolved absolute paths: `~` expanded, relative paths joined to the
    Org file's directory, normalized lexically and not through symlinks, sorted, each once. It
    is always the whole file's, even for `C-u` and `C-u C-u`, so a partial run never widens what
    was approved; but when only the scope can tangle, see "Step 6 as built".
  - A refusal (7) comes before the question: a file that cannot tangle asks nothing.
- **The question opens only from the command,** as [ADR
  0072](0072-floating-windows-the-minibuffer-and-questions.md) has every question do, never
  when a save finishes (the author kept this reading; ADR 0072 is not amended). A save tangles
  only an approved set with nothing to ask again. A save that would need the question (a new
  file, a changed set, an agent's edit, a change outside oso) writes no target, and the echo
  area says why and which key asks: `Not tangled: NAME's targets need a yes; C-c C-v t asks`,
  `Not tangled: an agent changed NAME; C-c C-v t asks`, or `Not tangled: NAME changed outside
  oso; C-c C-v t asks`.
- **What is remembered,** in the tip crate, as `browser/agent-sites` is (ADR 0206, "An agent
  asks for a site off its list"):
  - `org/tangle-files` under the state directory, mode `0600`, never in `config.toml`, which the
    author tangles from an Org file of their own;
  - each record is the Org file's canonical path and its target set; a symlinked path matches,
    as the author's Emacs hook compares by true name, and a sync tool replacing the file (a new
    inode) keeps the record, though the change it brings asks again (above);
  - read once, on a thread of its own; each change applied to what the file holds by then and
    written whole through a `.part`, so another instance's records stay; a file it could not
    read is never replaced; the UI thread never waits;
  - at most 1,000 files, 256 targets a file and 256 KiB read in all; a path holding a line break
    or a tab, or longer than 4 KiB, is never remembered, so its file asks each time;
  - withheld from agents: the channel's `open` and `save` refuse it, and a buffer visiting it is
    withheld.
- **`org-tangle-forget`** (`Person`) reads one remembered Org file, with the list as its
  completion and the current buffer's file as the default, and forgets it; its answer command,
  `org-tangle-forget-file`, is internal, as `browser-agent-site-forget`'s is.

### 10. Tangle after a save

- **Every `.org` file the person saves,** `C-x s` and the exit guard's saves included. Never the
  agent channel's saves, emergency saves ([ADR 0062](0062-emergency-save-and-the-panic-hook.md))
  or saves carried over a restart ([ADR 0055](0055-oso-dev-never-loses-unsaved-text.md),
  [ADR 0090](0090-oso-dev-carries-unsaved-text.md)).
- **After the save completes,** the saved text is planned and, if its set is approved and
  neither an agent nor a change outside oso touched it since its last tangle, its targets are
  written on the saver's side. Otherwise nothing is written and the echo area says so (9).
- **The save never depends on the tangle:** a refusal, a failed write or an unapproved set
  leaves the Org file saved, and the echo area reports it after the save's own message.
- **A file with no block whose target is other than `no` does nothing and says nothing,** so
  ordinary notes are unaffected; it costs one parse on the saving side.
- A buffer that may hold secrets tangles like any other (the person's choice), but is never
  parsed for display.

### 11. Reporting

- **Echo area:** `Tangled 12 blocks to 3 files (1 unchanged)`; a refusal as `Tangle refused:
  REASON (line N)`; the counts and the first error when some writes fail; after a save, the
  save's message first.
- **`*Tangle*`,** an internal buffer of the latest run: a row a target with its path, block
  count, `written`, `unchanged`, `created` or `failed: …`, and its mode when set. `RET` visits
  the target. It holds no file text.

### 12. Checking parity

- **Golden fixtures:** synthetic Org files, nothing from the author's, with their expected
  tangled bytes made once with Emacs's Org 9.8.10 and committed as data, covering every rule in
  6 and 7; a README says how they were made. CI needs no Emacs.
- **A local parity check, not in CI:** a dev-only mode plans a set of Org files into memory and
  compares each target with the file on disk, reporting equal or different per target, never
  the content.

### Public items

Approved by the author as written (2026-12-05).

- **oso-core:**
  - `buffer::Mode::Org`, `Mode::EmacsLisp` and `Mode::Lua`.
  - A public module `org` (a `guardrails/layers.txt` entry): `org::Element`, the kind of a line
    (`Heading { level, todo, tags }`, `Keyword`, `BlockBegin`, `BlockEnd`, `DrawerBegin`,
    `DrawerEnd`, `Property`, `ListItem`, `TableRow`, `Comment`, `Text`);
    `org::lines(&Rope, Range) -> impl Iterator<Item = (Range, Element)>`; `org::inline`, the
    emphasis, verbatim, code and link spans of a line; `org::Outline`, headings, src blocks with
    their language, drawers; `org::MAX_SRC_BYTES`.
  - `org::tangle`: `plan(&Rope, source: &Path, home: &Path, scope: Scope) -> Result<Plan,
    Refusal>`; `Plan { targets: Vec<Target> }` with `Plan::target_set() -> TargetSet`;
    `Target { path, bytes, mode: Option<u32>, mkdirp, blocks }`; `Scope { File, Block(offset),
    TargetOf(offset) }`; `TargetSet`, sorted, deduplicated absolute paths; `Refusal { line,
    reason }` with a `Reason` enum.
  - `org::header`, `HeaderArgs` parsing and precedence, public only if the tip crate needs it.
  - `syntax::Highlight`'s new variants (3).
  - The display map's fold API (`fold(range, placeholder)`, `unfold`, `folds_in`, `is_folded`)
    and a buffer's fold set; later an InlayMap (replace and insert) with a per-line reveal set,
    and a same-width replacement decoration. Their exact shape may be settled by ADRs of their
    own.
  - Commands: `org-cycle`, `org-global-cycle`, `org-next-visible-heading`,
    `org-previous-visible-heading`, `org-forward-heading-same-level`,
    `org-backward-heading-same-level` and `outline-up-heading`, all `Look`; `org-babel-tangle`
    and `org-tangle-forget`, `Person`, with the internal `org-tangle-forget-file`.
  - No configuration key for tangle. Possibly `[org] startup-folded`.
- **oso-syntax:** `Language::Org`, an engine with no tree-sitter grammar; `Language::Elisp` and
  `Language::Lua`.
- **oso-render:** the faces and theme entries for the new classes; strike-through; the ` ▼`
  fold placeholder.
- **oso, the tip crate (no library API):** the remembered record, the tangle job on the saver's
  side, the question's window that lists targets, tangle after the person's saves, `*Tangle*`.

No new crate or crate edge. The new public module `org` is decided here (ADR 0038).

#### Step 2 as built: the shapes of `org`

The items above left their types open; step 2 gave them these, approved through the
orchestrator (2026-12-05). Offsets are bytes; those of `Element` and `Outline` are in the rope.

- `MAX_SRC_BYTES: usize = 64 * 1024`, set to `32 * 1024` by step 4.
- `Element::Heading { level: usize, todo: Option<Range<usize>>, tags: Option<Range<usize>> }`:
  `todo` is Org's default `TODO` or `DONE` (`#+TODO` lines are not read), and `tags` the
  `:a:b:` at the line's end, colons included. The other variants hold nothing.
- `lines(&Rope, Range<usize>) -> impl Iterator<Item = (Range<usize>, Element)>`: each line once,
  without its line break. The line the range starts in is read as outside every block and
  drawer; from there a line's kind depends only on the text, as the ends of blocks and drawers
  are looked for past the range, up to the next heading. A block or drawer with no end before
  the next heading, or before the end of the block it is in, is text, as in Org. Src, example,
  export, comment and verse blocks hold text lines; other blocks hold Org. A drawer holds no
  drawer, and `:PROPERTIES:` holds `Property` lines.
- `inline(&str) -> Vec<(Range<usize>, Inline)>`, ranges in the line, markers and brackets
  included, in the order spans start; `Inline` is `Strong`, `Emphasis`, `Underline`, `Strike`,
  `Verbatim`, `Code` or `Link { target: Range<usize>, description: Option<Range<usize>> }`.
  Emphasis follows Org's rules for what may come before and after a marker. Spans of emphasis
  may hold others; verbatim, code and links hold none. Links are `[[target]]`,
  `[[target][description]]` and plain `http://` and `https://` addresses.
- `Outline { headings: Vec<Headline>, src_blocks: Vec<SrcBlock>, drawers: Vec<Range<usize>> }`
  from `Outline::new(&Rope)`, with `Headline { line: Range<usize>, level: usize }` and
  `SrcBlock { range, body, language: Option<Range<usize>> }`. A `SrcBlock`'s `range` runs from
  its `#+begin_src` line's start to its `#+end_src` line's end, which is what `MAX_SRC_BYTES`
  measures. `body` is the lines between, and `language` the word after `#+begin_src`.
- Only `Mode::Org` (`.org`, ignoring ASCII case) came with this step. `Mode::EmacsLisp` and
  `Mode::Lua` come with their grammars in step 8. An Org buffer is highlighted from step 3. It indents as Fundamental does and pairs quotes as prose. It has no comment markers yet:
  Org's comment is `# ` or a `#` alone, and a plain `#` marker would read `#+` keyword and
  block lines as comments and uncomment them. Commenting needs two things ADR 0224's comments
  lack: a marker that requires the space after it, and an `M-;` that comments whole lines, as
  Org has no comment at a line's end. Both are left for later.
- Every function is linear in the text. Each search for an end reads on from where the last
  one stopped, through an index of the closing lines and headings it passed. A line's markup
  is found by a cursor per marker that only moves forward. The tests count this work rather
  than time it: a 10 MB line, 100,000 stars, 100,000 unclosed blocks of one name and of
  distinct names, nested blocks, a million bullets, and random text.
- For step 3: one `lines` call reads on to the next heading for a block's end, or to the end of
  a text with none, so the worker must not call it once a piece over a document without headings.
  It reads a document's blocks from one `Outline` a revision, or a whole pass. The index of
  ends it keeps is a few times the size of the text it read. A line's `inline` spans can number
  one every few bytes, which the 16 KiB line rule bounds.

#### Step 3 as built: highlighting

Approved through the orchestrator (2026-12-05).

- `Highlight::OrgHeading(u8)` carries the level, 1 and up; a level past 8 takes level
  `(level - 1) % 8 + 1`'s face, as Org's faces cycle. The other classes are as listed in (3).
- The engine reads the whole text once a revision with `org::lines`, never once a piece: the
  pass is the "parse", timed against ADR 0111's first and later limits, and over them the
  document fails as too slow, as a grammar's does. Its table of lines is mapped through each
  edit, and only the lines whose kind changed, or that entered or left a raw block, are
  highlighted again. A piece reads its lines in one read and paints from the table and
  `org::inline`. On crafted 2 MiB texts a pass takes about 9 ms and painting all of it about
  14 ms in a release build; the tests count the lines read a pass rather than time them.
- Raw blocks' bodies (src, example, export, comment, verse) are plain until step 4; their
  delimiter lines are `OrgMeta`.
- Markers are dim: stars, emphasis markers, link brackets and targets of described links,
  keyword names, drawers and block delimiters are `OrgMeta`. Dates are `<YYYY-MM-DD ...>` and
  `[YYYY-MM-DD ...]` outside verbatim, code and links.
- Faces: level 1 is the main text colour, bold (since ADR 0246's PR 6, at normal weight and 1.2
  times larger); `Strong` and `Todo` are bold, `Emphasis` italic,
  `Underline` underlined. Fonts' styles show in a "styled" view, which until now only a
  session's transcript was; an Org buffer is one now. `OrgMeta`, `Done` and `Tag` are dim
  (`Strike` was too, until step 13 drew it struck), in the prompt's colour, and are held to 4.5:1 on
  every background a text row can have; the rest are held to the syntax classes' contrast.
- Levels 2 to 8 take a palette token of their own, `OrgLevel(n)`. In `dark` and `light`, levels
  2 to 6 are oso's own colours, as amended: made from each theme's gold, accent, function pink,
  added green and error red, about as strong on the background as the colours before them.
  **This undoes the author's earlier wish for their Emacs's heading colours** (the author,
  2026-12-29; proposed by the session that built it). Until then these levels were modus-vivendi's and
  modus-operandi's `outline-2` to `outline-6`, and the modus themes are GPL, so that ADR 0027's
  rule that none of their palette data is copied did not hold. In `dark`, levels 4 and 6 are
  nearer each other than they were, 0.066 for 0.103.
  Level 1 is the text's colour. Levels 7 and 8
  are the terminal colours cyan and bright magenta, made to read at 7:1. In `dusk`, levels 2 to
  7 are its terminal colours yellow, blue, magenta, green, red and cyan made lighter, and level
  8 a pale yellow, as its bright magenta lightened to 7:1 is the same colour as level 4. Tests
  hold each level at least 0.04 apart in OKLab from the levels beside it, 8 from 1 included;
  `dusk`'s pale levels 3 and 4 are the closest, 0.047.
- Highlighted text stands 0.10 apart in OKLab from an escape's label, and so does every heading
  level in every theme, as amended (2026-12-29): the three exceptions that the earlier colours
  needed, `dark`'s levels 2 and 6 and `light`'s level 2, are gone. In those two
  the nearest are now 0.101, `dark`'s level 4 and `light`'s level 2. The levels keep 0.05 from a question and the marks.
- The key benchmark gains `syntax_org_*`, typing in the middle of a 1 MiB synthetic `.org`,
  reported and not gated.

#### Step 4 as built: src blocks in their languages

Approved through the orchestrator (2026-12-06).

- **The cap is 32 KiB** (`org::MAX_SRC_BYTES = 32 * 1024`), the fallback above: at 64 KiB plain
  code outlasts half a slice in some grammars (below). The 17.6 KB JSON block is highlighted.
- **The blocks.** The pass that reads an Org text (step 3) also notes each src block whose
  language word names a grammar, its range as `MAX_SRC_BYTES` measures it and its body. The
  word is read by a copy, in oso-syntax, of the rule `org::Outline` reads it with, which is
  private to oso-core; a property test and fixed cases (CRLF lines, blocks on consecutive
  lines, a last block with no line break) hold the two to the same blocks. `document/nested`
  now parses a list of byte ranges with points, rather than a node: Markdown's and HTML's nodes
  give theirs as before, and an Org block its body, none for an empty one (given none,
  tree-sitter would read the whole text). The block's grammar paints a layer over Org's, and
  the blocks go where fences go, so one whose word changes, that grows past the cap or that a
  typed `#+end_src` cuts short loses its old colours outside the edited line. A block's
  grammar's query is compiled when a block of it is first met. Nothing inside a body is read as
  Org, a literal `<<name>>` included, and nothing is unescaped (a `,*` line stays as it is).
- **A piece holds one block, or the blocks within its own bytes.** A piece that starts inside a
  block within the cap, or at one that runs past its end, is that block's whole lines alone; a
  piece that meets a block starting later and running past its end ends at that block's first
  line, and the next piece starts there. So no piece parses more than one block's code past
  its own 16 KiB, which the measures below assume, and a piece of many small blocks is no
  larger than a piece, and still shrinks when it is slow. Widening to every block a piece met,
  as a Markdown piece does to its fences, let two neighbouring blocks at the cap and the text
  between share one piece, as the review found.
- **The words**, ignoring ASCII case, at most 16 bytes, from Org's `org-src-lang-modes` and the
  `<word>-mode` Emacs opens otherwise: `emacs-lisp` and `elisp` are Emacs Lisp; `sh`, `shell`,
  `bash` and `zsh` Bash (Org opens all four in `sh-mode`; its other shells, `csh`, `fish` and
  the rest, are not POSIX ones); `toml`, `json`, `lua`, `yaml`, `html`, `css`, `c`, `ruby`,
  `rust`, `go` and `tsx` themselves; `js` and `javascript` JavaScript; `ts` and `typescript`
  TypeScript; `c++` and `cpp` C++. `markdown` and any other word stay plain. The table is Org's
  own, apart from a fence's: a fence's other spellings (`rs`, `golang`, `yml`, `jsonc`, `mjs`)
  name no Emacs mode, and stay plain in a block.
- **Measured** in a release build (`src_block_cost.rs`'s ignored `measure`), on the author's Mac
  while other builds ran (a load average near 17), with the wall clock, so the times are high
  if anything; plain code is the least of five runs, and each block is parsed and highlighted
  in one call:

  | Plain code, one block | 64 KiB | 32 KiB |
  |---|---|---|
  | Ruby | 16.4 ms | 8.1 ms |
  | Bash | 15.1 ms | 7.2 ms |
  | YAML | 14.9 ms | 7.3 ms |
  | Lua, JavaScript | 13.4 ms | 6.4, 6.8 ms |
  | JSON | 12.5 ms | 6.1 ms |
  | TSX, C++, Rust | 10.6–11.6 ms | 5.3–5.8 ms |
  | TypeScript, TOML, Emacs Lisp, Go | 9.4–9.8 ms | 4.2–5.2 ms |
  | C, CSS, HTML | 7.9–8.2 ms | 3.9–4.1 ms |

  The cost is linear in the block, and a key typed inside one costs the block again, as the
  block is parsed again whole; so does a key at the start of the line after its `#+end_src`,
  as an edit's piece takes in the line before, as for a fence. Sixteen blocks of Rust at the cap in one view took 8 slices and
  158 ms in all at 64 KiB, 4 slices and 69 ms at 32 KiB, no slice past 20.3 ms.
- **Why not 64 KiB: the half-slice rule.** A piece that the slice stops after it ran half a slice
  fails the document as too slow when it was widened past the size pieces shrink to (ADR
  0111), and a block's piece may start with only half a slice left. So a 64 KiB block of
  plain Ruby, Bash or YAML (15 to 16 ms) can make a whole Org file plain, depending on where in
  a slice its piece starts; under the load above, plain Ruby, Go and HTML blocks and sixteen
  Rust blocks did. At 32 KiB the slowest plain block is 8.1 ms.
- **Crafted bodies** (52 openers of every grammar, each alone and in pairs of the worst five,
  72 bodies a grammar and size) fail as too slow in their first slice in every grammar at 64
  and at 32 KiB, as they do in a Markdown fence at 16 KiB and in a file of that text: the parse
  stays linear (64 KiB of `[` as JSON in 7.7 ms), but the highlight query costs the square of
  the nesting's depth, which the slices and the too-slow failure bound (ADR 0111). Lowering the
  cap does not make crafted text highlight; it bounds what plain code costs.
- **Tests:** each word with its grammar, case and header arguments, an indented block, the words
  that stay plain and other raw blocks, the 17.6 KB JSON block, the cap counted with both
  delimiter lines, a literal `<<f>>`, an empty block, a CRLF block, blocks on consecutive
  lines and a last block, a typed `#+end_src` that returns the rest to Org, edits in and around
  a block against a fresh document (a comment opened, the word changed or removed, either
  delimiter removed, a heading inside, a block above, a block grown past the cap), the range a
  piece paints around two blocks, a property test of random edits against a fresh document and
  one of the table's blocks against `Outline`'s; and on a thread of 1 MiB, an eighth of the
  worker's stack, crafted bodies at the cap in every grammar, on one line and in lines of
  4 KiB, sixteen blocks at the cap and 256 KiB of tiny blocks, within the limits and with no
  call past 1 s (5 s in a debug build). The e2e flow that opens an `.org` checks that its `sh`
  block's comment is highlighted.

#### Step 5 as built: `org::tangle`

Approved through the orchestrator (2026-12-05). Checked against `emacs -Q --batch` with Org
9.8.10: the golden fixtures in `crates/oso-core/src/org/tangle/fixtures/` (synthetic files,
regenerated by `regen.sh`), and a few hundred random synthetic files compared locally.

- **Shapes.** `Plan` with `targets() -> &[Target]` and `target_set()`, both read only so the
  set cannot go stale; `Target`'s fields public;
  `TargetSet` with `paths()`, `contains()`, `len()`, `is_empty()` and `FromIterator<PathBuf>`;
  `Refusal { line, reason }`, `line` counted from 1; `MAX_NOWEB_DEPTH`, `MAX_OUTPUT` and
  `MAX_TARGETS` public. `Reason` is `Comments`, `Var`, `Prologue`, `Epilogue`, `NowebCall`,
  `Lisp`, `TangleYes`, `Unresolved`, `Ambiguous`, `HeadingReference`, `NowebCycle`,
  `NowebDepth`, `Output`, `Targets`, `TargetIsSource`, `Directory`, `Path`, `Mode`, `Number`,
  `Escape`, `CodeReferences`, `CarriageReturn`, `SetupFile`, `TodoKeywords`, `LocalVariables`,
  `Coding`, `StrayBlockLine`, `NotInBlock` and `Skipped`, each with a short `Display`.
- **Precedence, as Org 9.8.10 applies it,** which corrects section 6 in two places:
  - (a) `#+HEADER:` lines win over the `#+begin_src` line, not the other way round.
  - (b) A subtree's `:header-args:` without `+` replaces what it inherits, `#+PROPERTY`
    included: inheritance stops at the nearest level with a plain value, and the `+` values
    from there inward are appended. `header-args:LANG` is inherited the same way on its own,
    and applied after the plain `header-args` whatever levels each comes from.

  The file's property drawer counts only if no line but blank lines and comments comes
  before it. Header keys are case-sensitive, and a joined value of `nil` means none.
- **Bodies and noweb.** One or more commas before `*` or `#+` lose one. Indentation removal
  counts the Unicode spaces Emacs counts. After noweb expansion, indentation is removed again
  and the body trimmed; `-i` keeps the indentation and trims only leading blank lines.
  `strip-tangle` strips references only at the top level. A name matches ignoring case. A
  `#+NAME` under a `COMMENT` heading is not found. `:noweb-ref` blocks under a `COMMENT`
  heading are left out; archived ones are kept.
- **Refused as well as section 7's list,** each with its `Reason`:
  - Lisp anywhere in a block's arguments, even a value later overridden, as Org evaluates it
    while reading them.
  - A number, or a string escape other than `\n`, `\t`, `\\` and `\"`, where text is
    needed.
  - The `-r` switch.
  - A reference that both a `#+NAME` and a `:noweb-ref` match: Emacs's answer depends on the
    order it looked them up in. A reference that matches a heading's `ID` or `CUSTOM_ID`.
  - `~user`, a leading `//`, and `..` above the root.
  - A carriage return, unless every line break is CRLF.
  - `#+SETUPFILE`, and `#+TODO` keywords when a heading holds `COMMENT`.
  - File-local variables: a `-*-` line naming more than the mode and coding, or a Local
    Variables block.
  - A coding other than UTF-8. On the Org file, a `-*-` cookie or an XML declaration names
    it. On a target, the places Emacs reads when it writes one name it: a first-line `-*-`
    cookie (the second line after `#!`), a Local Variables block, an XML declaration, an HTML
    `<meta charset>`. The author chose to write targets in the coding they name (2026-12-05):
    see "Codings as built", which replaces this refusal for targets.
  - A `#+begin_src` or `#+end_src` line that Babel would pair differently from Org's parser.
  - With `C-u`, a block under a `COMMENT` heading or archived. Emacs tangles it, but it is not
    in the file's target set that the person approves.
- **Line breaks** (the author, 2026-12-05). A file whose every line break is CRLF, with no
  other carriage return, is read with LF, as Emacs reads it, and its targets get LF.
- **Different from Emacs.** `emacs -Q` loads `ob-emacs-lisp` alone of the language back ends.
  Others, such as `ob-C`, change a body when Emacs expands it. oso matches `-Q`. Symbolic
  `:tangle-mode` with no class (`+x`) is refused, as it takes the umask.
- **Costs.** The tests count the work, not the time. Each block's expansion and each
  reference's are made once. Names and IDs are indexed. Inherited properties are memoized by
  heading and name. Every byte built counts against `MAX_OUTPUT`. The cost tests cover:
  - references doubling 40 times;
  - nesting past 64;
  - a 50-block cycle;
  - 3,000 references to 3,000 blocks;
  - 3,000 headings under a 3,000-property drawer;
  - a 400-level outline;
  - random documents.
- **A read-only check on real tangled files** in a scratch directory, with Emacs's writes
  redirected there: every file that `plan` did not refuse gave Emacs's targets, bytes and modes.

#### Codings as built: targets in the coding they name

Approved through the orchestrator (2026-12-06), with `encoding_rs` 0.8.44 in `oso-core`
(default features off, `alloc` only, no SIMD). Checked against `emacs -Q --batch` on Emacs
32.0.50 with Org 9.8.10, on synthetic files only.

- **Scope** (the author): the Japanese codings and their aliases (`euc-jp`,
  `japanese-iso-8bit`, `euc-japan`, `euc-japan-1990`; `shift_jis`, `sjis`,
  `japanese-shift-jis`; `cp932`, `japanese-cp932`; `iso-2022-jp`, `junet`), Latin-1
  (`latin-1`, `iso-latin-1`, `iso-8859-1`) by oso's own code, and UTF-8 (`utf-8`,
  `mule-utf-8`, `cp65001`, `utf-8-with-signature`). Each takes `-unix`, `-dos` (CRLF) or
  `-mac` (CR); without one, LF. Any other name is refused as unmapped, with `Reason::Coding`.
- **Where Emacs finds the name,** first found winning, as `find-auto-coding` reads it:
  1. the target's file name, for names Emacs writes as they are whatever the text says (an
     image, an archive, `RMAIL`, `.editorconfig`): a declaration there is refused;
  2. `coding:` in the `-*-` line, on the first line or the second after `#!` or `'\"`, when it
     ends in the first 1,024 characters; Emacs's pattern takes the last after a `;` and any key
     ending in `coding`;
  3. a Local Variables block in the last 3,072 characters, read with the header's prefix and
     suffix up to its `End:`;
  4. an XML declaration's `encoding`, lower-cased;
  5. an HTML `<meta charset>`, lower-cased, in a text starting with `<html` or `<!doctype
     html`, up to `</head>` or else ten lines.

  A name in places 2 and 3 is matched as written (`EUC-JP` is not a coding there). A UTF-8
  name in XML or HTML keeps the new file's UTF-8 with LF.
- **Refused, where Emacs would ask, err or read more than this does:** a character the coding
  cannot hold; `unibyte:` or `enable-character-translation:`; a byte order mark or `;ELC` at
  the start; an XML declaration without `encoding` in a text with an escape or a NUL, which
  Emacs guesses from the bytes; a Shift_JIS name in XML or HTML, which Emacs 32 drops through
  an error in its own `coding-system-equal` check, so writing UTF-8 would copy a bug; a
  `charset=`, end of declaration or white space Emacs's wider patterns might read differently;
  the characters Emacs's case folding matches to ASCII letters (`İ`, `ı`, `ſ`, `K`) in a place
  it reads.
- **Characters where the encoders differ.** WHATWG's tables are not Emacs's. Refused: in
  EUC-JP, Shift_JIS and ISO-2022-JP, the NEC and IBM characters in JIS rows 13 and 89 to 92,
  and the look-alikes WHATWG maps (U+2015, U+2225, U+FF0D, U+FF5E, U+FFE0 to U+FFE2); U+00A5
  and U+203E, which Emacs writes through JIS-Roman escapes; U+0080 in Shift_JIS and CP932;
  U+2212 in CP932; in ISO-2022-JP, halfwidth katakana, which WHATWG writes full width. What
  Emacs writes and WHATWG does not (JIS X 0212, CP932's user-defined area) is refused too. A
  development-only test compares every code point with tables made by `emacs -Q`
  (`fixtures/coding-tables.el`; the tables are not committed): each is written as Emacs writes
  it or refused. Refused but writable by Emacs: 6,088 of 13,152 in EUC-JP, 6 of 7,070 in
  Shift_JIS, 1,880 of 9,397 in CP932, 52 of 7,050 in ISO-2022-JP, none in Latin-1.
- **File handlers.** A target Emacs hands to a file handler rather than writing the bytes is
  refused with `Reason::Path`: a compressed name (`.gz`, `.bz2`, `.xz`, `.zst` and the
  others `jka-compr` knows), `.gpg`, which it encrypts, and a remote or quoted path (`/host:`,
  `/-:`, `/:`). Step 5 planned these as plain files.
- **Unchanged:** an Org file that names a coding other than UTF-8 is still refused.

#### Step 8 as built: Emacs Lisp and Lua

Approved through the orchestrator (2026-12-05).

- **The crates.** `tree-sitter-elisp =1.7.2`: MIT, ABI 15, a 215 KB `parser.c` and no external
  scanner; its `build.rs` compiles that file only. `tree-sitter-lua =0.5.0`: MIT by its
  manifest, though the package holds no `LICENSE`, ABI 15, a 356 KB `parser.c` and a 4.5 KB
  `scanner.c`. Both depend only on `cc` and `tree-sitter-language`, already locked; `deny.toml`
  keeps them inside oso-syntax.
- **Lua's scanner.** It keeps two bytes, a long bracket's level and an unused end character,
  and serializes exactly those. The level is a `u8`, so 256 or more `=` wrap: wrong colours,
  nothing worse, left as it is. But a long string or comment with no closer made it read to
  the text's end and fail, and as error recovery asks for every token at every place, it did
  that again from each one: crafted text cost the square of its length (64 KiB of `[=` took
  5.6 s to parse, of `@ ` 2.0 s, 383 ms at a fence's 16 KiB; Bash, Ruby and Rust take at most
  12 ms on the same). Lua is built from oso's copy in `patches/tree-sitter-lua`, which changes
  two things: an unclosed long bracket's text runs to the end, as Lua reads it, and the scanner
  answers nothing at once in error recovery, the one state where a string's and a comment's
  text are wanted together. Every crafted case is then linear (64 KiB of `[=` in 0.17 ms, of
  `@ ` in 22 ms), and a valid script's tree is the same as before. Upstream's `LICENSE.md` is
  added to the copy. No issue is opened upstream; that is the author's call.
- **Modes.** `Mode::EmacsLisp` for `.el` (the modeline says `ELisp`) and `Mode::Lua` for
  `.lua`, ignoring ASCII case; `.el.gz`, `.elc` and `.eld` stay Fundamental. No mode command and
  no shebang reads Lua. Both indent two spaces a level, with Fundamental's rules, the line
  before's indentation: a placeholder until Lisp's own indentation, as Emacs's
  `lisp-indent-function`, is built. `M-;` comments with `;;` and `--`. `"` pairs in both, and
  `'` in Lua only, as Lisp's quote closes nothing.
- **Motion.** `sexp::Table::Lisp` and `sexp::Table::Lua`. In Lisp a symbol takes
  `- + * / < > = ! ? $ % & : ^ ~ . @` and `\`, so `use-package` and `string=` are one sexp, and with
  no highlights a line's `;` comment and `"` strings are lexed, past `?;` and `?"`; a defun is a
  `(` at the line's start, as Emacs finds one. In Lua strings take `"` and `'`, comments
  `--` and `--[[ ]]` on one line, and a defun is a `function` line, after `local` or `global`,
  ending before the next of its level, as Ruby's.
- **Queries.** oso's own. Emacs Lisp's grammar knows only its special forms, so the head of a
  list is a keyword by name too (`when`, `dolist`, `use-package`, `leaf`, `add-hook`, the
  definers) or by prefix (`cl-def`, `define-`, `with-`), as Emacs's Lisp mode colours them;
  `:keywords`, `nil`, `t`, numbers and characters are constants, `&optional` a type, a
  definition's name a function or a property, and a required or provided feature a constant.
  Lua's colours keywords, the functions declared and called, fields, constants and labels.
  The definitions queries find Lisp's top-level `defun`, `defmacro`, `defvar`, `defconst`,
  `defcustom` and their kin, and Lua's functions declared or assigned, `:` ones as methods. A
  definitions query may capture `@_name`s that only a predicate reads.
- **Fences.** `emacs-lisp` and `elisp` name Emacs Lisp, and `lua` Lua; `lisp` names nothing.
- **Cost.** The tests count the bytes the parser asks for, in chunks of 64, rather than time it.
  Over crafted texts of 64 KiB, an Org block's cap, the copy reads Lua at most 3.1 times its
  length (a plain script 2.1 times; 0.5.0 as published read 64 KiB of `@ ` 16,000 times, 1 GiB),
  and Emacs Lisp at most 2.0 times; the tests allow 8. In a release build the slowest Lua parse
  is 21 ms, and Emacs Lisp's is 108 ms for 64 KiB of `]= `, which scales linearly (25 ms at
  16 KiB) and is parsed in the worker's slices.

#### Step 6 as built: `org-babel-tangle`

- **`C-u` and `C-u C-u` tangle as in Emacs** (the author, 2026-12-06). When the whole file
  plans, the scope writes its targets and the question lists the whole file's set, as above.
  When the whole file is refused but the scope can tangle on its own, the scope is tangled:
  `plan` plans it again with no look at the blocks it leaves out, except for their `:tangle`,
  which tells which blocks share a target, and the noweb references its own blocks make; the
  checks on the whole file still apply. The question then lists only the scope's targets, says
  in one line why the rest cannot tangle, `The rest of FILE cannot tangle: REASON (line N); this
  yes is not remembered`, and its `y` writes but remembers nothing, so it asks each time. A
  refusal in the scope itself still refuses, and so does every check on the scope's own targets,
  as for a whole file: in the plan, a path Emacs reads differently (compressed, `.gpg`, remote or
  quoted), a directory, the Org file itself and the coding; on disk, a directory, a file that is
  not regular, a read-only one and the Org file itself through a link or a second name. Only the
  refusals of the rest of the file are set aside. This adds `Plan::rest_refused() ->
  Option<&Refusal>` (approved 2026-12-06), and
  `Plan::target_set()` is then the scope's set. Such a yes writes the targets and records
  nothing in the remembered sets; a test checks both.
- **The question** is a prompt, `Tangle FILE into these N files?` (`into this file?` for one,
  `Tangle part of FILE` for a scope alone). Its targets are listed in `*Tangle targets*`,
  withheld from agents, a path a row, `~` for the home directory, and `+ ` before each path the
  remembered set does not hold, wrapped where long, after the line on why the rest of the file
  cannot tangle when only a part can. A buffer float would be hidden under the prompt ([ADR
  0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)), so the list is in a window popped up below the selected one, as
  Emacs's `dired-mark-pop-up` shows the files marked (the author, 2026-12-06). As there, probed
  in `emacs -Q`: it is split off the selected window alone, which stays selected with point
  where it was, and no other window changes; it is as tall as the list with its modeline, as
  `fit-window-to-buffer` fits it, never smaller than a split leaves, nor so tall that the
  selected window keeps less than its smallest. Keys go to the question. When the question
  ends, by `y`, `n`, `C-g` or being cancelled, the window goes and the tree comes back as it
  was, every window's cells and the selected one's scroll with it, as `quit-restore-window`
  puts it back; if the windows changed meanwhile, only the list's window goes. With no room
  to split the selected window, the list goes where Emacs's `display-buffer` puts it then, as
  probed in frames of 6, 10, 30 and 100 lines and of 80, 170 and 200 columns: the window below
  the selected one; else a new window split off the largest window, or else off the one used
  least recently, as `split-window-sensibly` splits one, below it and fitted if it has 80 rows
  (`split-height-threshold`), at its right and half as wide if it has 160 columns
  (`split-width-threshold`), at its right first when the frame is wider than it is tall, a
  cell counted half as wide as it is tall (`split-window-preferred-direction`'s `longest`);
  else the window used least recently, one as wide as the tree first and the selected one
  last, as `get-lru-window` picks it. That window and the selected one are evened while the
  question is open, as Emacs's `display-buffer-use-some-window` evens them under
  `even-window-sizes`' default, `t`: when they are the only two windows of a run and the
  selected one is the larger, it gives the other half the difference, rounded toward zero
  (3 and 7 rows become 5 and 5, 50 and 30 columns 40 and 40); the window below is never
  evened. Once the question ends, a window shown in place shows its buffer again with its
  point and scroll, and both windows take back their cells. Emacs puts evened widths back but
  leaves evened heights as they are, as probed; oso puts both back, as the author chose the
  layout as it was once the question is answered (2026-12-06). A window of a pair, the side window and docked ones are never taken. Only
  when no window can show the list is nothing asked: `Not tangled: no window can list the
  targets`, as the person must see what they say yes to. A restart while the question is open carries the list's
  window as a stand-in, as any internal buffer's window, so the new instance has one window
  more. Its `y` runs the internal `org-babel-tangle-confirmed` (`Person`, only when the
  question confirmed it). A tangle asked while another prompt is open writes nothing and says `Not
  tangled: a question is open; C-c C-v t asks again`; a tangle asked again replaces one not
  answered.
- **Refusals before the question** are the plan's, with its line, then each target's as the
  tangle's thread finds it on disk: `Tangle refused: PATH is a directory`, `is not a regular
  file`, `is read-only` or `is the Org file itself` (through a link or a second name). These have
  no line, as a target may come from several blocks.
- **Writing** happens on a thread of its own, `oso-tangle`, through the saver's steps (ADR 0059):
  a target that holds the bytes is not opened for writing, its mtime and mode kept; a new one is
  created through a private temporary file; `:tangle-mode` or `:shebang`'s mode is set before
  the rename. A missing directory without `:mkdirp` is a failed write, `its directory does not
  exist; :mkdirp yes makes it`, not a refusal, as Emacs fails there too. A target a buffer with
  unsaved changes visits, by its path or where it was read from, is skipped as a conflict. The
  buffers visiting the others look at their files again at once.
- **The record** is `org/tangle-files`, a line holding the Org file's canonical path, then a
  line a target, each after a tab. A record with a line oso would not keep is dropped whole, so
  its file asks again. Besides 9's bounds, a path that is not UTF-8 is never remembered. An Org
  file whose canonical path cannot be found tangles but is not remembered, and says so.
- **`*Tangle*`** (`Mode::Tangle`, withheld from agents, listed by `C-x b`) has a line naming the
  Org file, then a row a target: `written`, `created`, `unchanged`, `failed` or `conflict`, its
  block count, its mode when set and its path, with why after a failure or a conflict. `RET`
  runs `org-tangle-visit` (`Person`). The echo area's line on a failure is `Tangled B blocks to
  N of T files; failed: PATH: why`.
- **Public items** beyond the list above: `Mode::Tangle`; `editor::TangleRequest` (`Tangle {
  buffer, scope }`, `Confirmed`, `ForgetPrompt`, `Forget(path)`, `Visit { buffer, line }`) with
  `Editor::request_tangle` and `Editor::take_tangle_requests`, the way a command asks the host;
  `Plan::rest_refused`; `editor::PopUp` with `Editor::pop_up_below(buffer, rows)` and
  `Editor::close_pop_up`, the question's window.
- **Not in this step:** the re-asks after an agent's edit or a change outside oso, which came
  with step 7 (below).

#### Step 7 as built: tangle after the person's saves

Planned through the orchestrator and approved (2026-12-06), as it fills in the author's Q11.

- **Which saves.** A save tangles when the person started it and it wrote the Org file: `C-x
  C-s`, `C-x s`, the exit guard's saves and `C-x C-w`, under the new name. The host already
  records who started each save: the agent channel's saves, and those a `y` to an agent's
  question let go, are the agent's, and a save carried over a restart, whose start this instance
  never saw, counts as the agent's too. Emergency copies never pass through the saver. A save
  with nothing to write tangles nothing, as Emacs runs no `after-save-hook` then.
- **What is planned** is the text saved, kept from the save's start (a rope's clone), with who
  else had changed the buffer then; the save never waits for the tangle, and its result follows
  the save's own message. A file with no target says nothing; a refusal says `Tangle refused:
  …` as the command does; an approved set no one else changed is written and reported in the
  echo area and `*Tangle*`. Otherwise nothing is written and the echo area says why, an agent's
  change first, then one from outside oso, then a set that needs a yes (9's three messages).
  While the command's question is open, a save's tangle says `Not tangled: a tangle question is
  open; C-c C-v t asks`; another prompt, as `C-x s`'s own, does not stop it, as it asks nothing.
- **The exit waits** for the tangles its saves started, planned and written, at most as long as
  it waits for a save (`FINISH_TIMEOUT`), as Emacs tangles before `kill-emacs`; past that it goes,
  and the log says so.
- **Who changed a buffer** is a mark on it, `buffer::ChangedBy` (`Agent` or `Outside`), read by
  `Buffer::changed_by`, set by `Buffer::note_changed_by` and cleared by
  `Buffer::forget_changed_by`; the agent's is kept over the outside's. `Editor::for_agent`
  marks each buffer visiting a file whose revision its work changed: every command the channel
  runs, and the one a `y` to its question runs; an agent's undo that goes on over several slices
  is marked by its first. The person's typing never runs there. The restart's handover carries
  the mark as `"changed_by": "agent"` or `"outside"`, said only when set.
- **Text from outside oso** is marked two ways. A reload or revert that brought other text (not
  one that found the same) marks the buffer. And the record keeps, after the Org file's path and
  a tab, the file's stamp as oso last saved or read it unmarked: its time in nanoseconds, its
  length, and its device and inode where the system has them. An Org file the record keeps,
  opened with another stamp, or with none kept, as step 6's records have none, is marked, by
  `FileStamp::same_file`, as ADR 0083 tells a changed file; the mode does not count. A stamp
  rather than a digest: the only SHA-256 in the tree is the browser's, on macOS, and a fast hash
  could be matched on purpose by whoever writes an upstream copy of the file; a stamp asks once
  more after a sync or `touch` that rewrites the same text, or a save in another oso instance.
  No path kept holds a tab or a line break, so a stamp cannot pass for a path, nor a path for a
  stamp. A stamp the record cannot read is none, and its file is marked once.
- **The stamp kept** is the person's save's, when no one else had changed the buffer at its
  start, whether it tangled or not; and the file's as last read or saved when the person says
  `y` to the command's question. A marked buffer's save keeps none, so the next open of that
  file is marked again: an agent's change outlives a restart as a change outside oso.
- **The command's question** asks a marked buffer even when its set is remembered, nothing
  marked new, and says why first: `An agent changed FILE: tangle it into these N files?` or
  `FILE changed outside oso: tangle it into …`. Its `y` clears the mark, unless the buffer
  changed since the tangle was asked; a yes for a part alone, never remembered, leaves it.
- **Public items** beyond the list above: `buffer::ChangedBy` with `Buffer::changed_by`,
  `Buffer::note_changed_by` and `Buffer::forget_changed_by`.

#### Step 10a as built: Org's visibility, and a batch refold

Step 10 comes as six pull requests: 10a the pieces below, with no visible change; 10b
`org-cycle` and `org-shifttab` with the ` ▼` placeholder; 10c visibility at open and after a
revert; 10d heading motion; 10e Org's reveal and `org-fold-catch-invisible-edits`; 10f `TAB`
on a plain list item.

- **Matched against Emacs, case by case.** `org/visibility/corpus.el` prints what Org 9.8.10
  hides (`emacs -Q --batch`, a scratch HOME, synthetic text) for 65 documents, five written
  and 60 generated from a fixed seed with headings of three levels, drawers, src blocks, blank
  lines, `ARCHIVE` tags and `#+STARTUP` lines: at open; after `S-TAB` once, twice and three
  times; after `C-u 2 S-TAB`; at open for each startup value; after `TAB` one to three times on
  each heading; and after one `TAB` on each heading from the view at open. A test checks every
  case, about 1,700 of them, against `org::visibility`; written from Org's behaviour and its
  documented functions, with no Lisp copied.
- **Three kinds of folds.** Org keeps its outline's folds apart from its drawers' and blocks':
  a drawer opened with `TAB` stays open through `S-TAB` and through `TAB` on its heading, and a
  block folded stays folded until `SHOW ALL`, which shows the blocks but not the drawers. The
  overview and the contents also fold the drawers above the first heading. So the functions
  give the folds of the kinds they change, and the caller keeps the others, which it tells
  apart by their ranges: a drawer's or block's fold runs from the end of its opening line to
  the end of its closing line (`Container::fold`), and an outline fold starts at a heading's
  line end, where none of those starts. FoldMap gets no kinds.
- **Org's adjustments, all matched:** two blank lines or more before a heading that shows keep
  one blank line shown (`org-cycle-separator-lines`, 2); white space at the end of the text
  never hides; a subtree tagged `ARCHIVE` folds again after CONTENTS, SHOW ALL, CHILDREN,
  SUBTREE and at open; a subtree's fold stops before its last line break at the end of the
  text, and before trailing blank lines there. `C-u N S-TAB` (`org-shifttab`) shows the blank
  lines as the overview does, and leaves archived subtrees as they were.
- **`TAB`'s next state** is read from the text that shows, as Org reads it, line by line from
  the heading, a line that starts where hidden text ends taken whole: from the content view a
  heading whose children's lines show folds, as they are text that shows, and one with no
  heading under it shows its body. A subtree with no heading under it
  skips CHILDREN; a heading with nothing under it changes nothing (EMPTY ENTRY). CHILDREN also
  shows the lines of the headings around the heading and of their children, as Org's `tree`
  context does.
- **Headings** are every line of stars and a space. A `* x` line inside what would be a block
  ends the block, both for Emacs's outline and for `org::lines`, which looks for a block's
  closing line only up to the next heading; so folding and highlighting agree on headings.
- **`#+STARTUP`:** `overview`, `content`, `showall`, `show2levels` to `show5levels`,
  `showeverything`, `fold`, `nofold`, `hideblocks`, `nohideblocks`, `hidedrawers` and
  `nohidedrawers`, later words over earlier ones; others are passed over. `:VISIBILITY:`
  properties came with 10c.
- **A batch refold.** `DisplayMap::refold(range, keep, folds, placeholder)`, and
  `Editor::refold` over a buffer with one splice for its windows: every fold inside `range`, at
  any depth, goes unless `keep` keeps it, and `folds` come, nested with those that stay, as
  `fold` would put them in one after another. One take and one put of the tree, however many
  folds change: 100,000 come and go in one call each.
- **Cost.** The outline's one pass notes the blank lines before each heading, so the global
  functions read only the headings and the bytes at the text's end, O(h log h); `cycle` reads
  the subtree's headings and those of the subtrees around it, the same at most. On 100,000
  headings (release): CONTENTS 6 ms, the view at open 0.2 ms, `TAB` showing 100,000 children
  6 ms. `Outline::new` on 9 MB with 100,000 headings took 12 ms (release), so 10b parses it on
  the UI thread up to 1 MiB and in a job above that, applying the result only to unchanged
  text.
- **Public items** beyond the list above (`org::Outline`'s change is within it):
  `org::Container` with `fold()`; `Outline::blocks`, `Outline::startup`; `Outline::drawers` as
  `Container`s; `Headline::archived`; `org::Visibility`; `org::Startup` with `read` and `folds`;
  `org::global_folds`; `org::Cycle`, `org::Hidden` with `of`, `org::Cycled` and `org::cycle`;
  `DisplayMap::refold` and `Editor::refold`.

#### Step 10b as built: `TAB`, `S-TAB` and `C-c C-TAB`

- **Keys, in an Org buffer:** `TAB` runs `org-cycle`, `S-TAB` `org-shifttab` and `C-c C-TAB`
  `org-cycle-force-archived`, as Org binds them, with Org's defaults (the author sets no
  `org-cycle` option).
- **`org-cycle`:** on a heading's line, anywhere on it, FOLDED, CHILDREN and SUBTREE, from what
  shows (10a); on the first or last line of a block or a drawer, that one folds or shows, and a
  cursor its fold hides goes to its first line's start; elsewhere `indent-for-tab-command`, as
  `org-cycle-emulate-tab` is `t`, or in a read-only buffer the heading above. `C-u` cycles the
  buffer, `C-u C-u` gives the view at open (`content` unless `#+STARTUP` says, and the
  `:VISIBILITY:` properties since 10c), `C-u C-u C-u` shows everything, drawers too, and `M-N` shows all of the
  subtree N levels up, refusing at the top as `outline-up-heading` does.
- **`org-shifttab`:** OVERVIEW, CONTENTS and SHOW ALL, from the overview unless `S-TAB` ran just
  before; `C-u N S-TAB` shows N levels and the cycle goes on from the overview; `C-u S-TAB`
  gives the view at open.
- **Say:** what Org says, unlogged: `FOLDED`, `CHILDREN`, `SUBTREE`, `SUBTREE (NO CHILDREN)`,
  `EMPTY ENTRY`, `OVERVIEW`, `CONTENTS...done`, `SHOW ALL`, `Content view to level: N` and the
  two startup messages; on an archived subtree, logged, `Subtree is archived and stays closed.
  Use C-c C-<tab> to cycle it anyway.`
- **State:** each buffer keeps Org's `org-cycle-subtree-status` and `org-cycle-global-status`
  in the editor, private, dropped with the buffer; a command reads it only when it follows
  itself (`Ctx::repeats`), as Org's `last-command`.
- **One refold each**, every fold ` ▼`, keeping the drawers' and blocks' folds but where Org
  shows them (SHOW ALL the blocks, `C-u C-u C-u` all).
- **A large buffer:** above `ORG_OUTLINE_LIMIT`, 1 MiB, the command asks the host, whose
  `oso-org-outline` thread reads the outline from the text as it was; the editor runs the
  command if the revision is the same, else asks once more on the new text at the cursor, and
  then says `The buffer changed while its outline was read`.
- **Reach:** `org-cycle` and `org-cycle-force-archived` are `Change`, as off a heading they
  indent; `org-shifttab` is `Look`.
- **Step 10f:** Org's `TAB` on a plain list item cycles the item, as
  `org-cycle-include-plain-lists` is `t` by default and the author's; until 10f it indents
  here.
- **Public items** beyond the list above: `editor::{OrgCall, OrgCommand, OrgDone, OrgPrefix,
  OrgOutlineRequest, ORG_OUTLINE_LIMIT}`; `Editor::org_visibility`, `take_org_outline_requests`
  and `org_outline_read`; `org::cycle`'s `open_archived`; `Cycled::children_skipped`.

#### Step 10c as built: the view at open, and `:VISIBILITY:`

- **When:** an Org buffer is folded as Org opens a file once its file is all in, after
  `revert-buffer`, the same text too, and when its mode is set to Org
  (`Editor::set_buffer_mode`), as each runs Org mode in Emacs; oso has no `org-mode` command
  yet (left, below). Its folds start over: those it had go, and its
  cycles start again. A file changed on disk and read again keeps its folds, as
  `auto-revert-mode` keeps the mode and runs no Org startup. Probed in `emacs -Q --batch`. A restart's carried buffers keep theirs.
- **What:** `content` unless `#+STARTUP` says otherwise, then each heading's `:VISIBILITY:` in
  buffer order, after the global view and the blocks and before the archived subtrees, the
  drawers and the blank lines: the property folds its subtree, then `children` shows the entry
  and the children's lines, `content` the subtree's headings, `all` and `showall` all of it;
  any other value leaves it folded. Opening says nothing.
- **Which properties count,** as Org's `org-at-property-p`: only in a heading's own property
  drawer, right after its line or its planning line (`SCHEDULED:`, `DEADLINE:`, `CLOSED:`) with
  no blank line between, key in any case, the value trimmed; a drawer after body text or a
  blank line, `:VISIBILITY+:` and an empty value do not. The outline's one pass reads them (`Headline::visibility`).
- **A `:VISIBILITY:` before the first heading,** in the document's property drawer, which
  only comment lines may come before, no blank line, makes Org
  stop opening with `Before first headline at position N in buffer NAME`: the global view and
  the blocks are made, nothing after. oso does the same and says the same error, at open and
  on `C-u C-u TAB` (`Outline::top_visibility`).
- **Matched against Emacs:** the corpus gains ten written documents and 40 generated ones with
  properties in their own drawer and elsewhere, planning lines, blank lines, lower-case keys,
  padded, unknown and empty values, two drawers and an archived heading; the earlier 65
  documents and their cases are unchanged. 2,851 cases; 210 of them differ without the
  properties' step.
- **A large buffer:** above `ORG_OUTLINE_LIMIT` the host reads the outline on its
  `oso-org-outline` thread (`OrgCommand::Startup`), one opening asked at a time per buffer; on
  changed text it asks once more, wherever the cursor is, and then gives up as 10b does. Up to
  the limit, the outline is read on the UI thread, 1.5 ms at most (10a).
- **Checks that read rows:** the Org typing benchmark and the Org highlighting flow open their
  synthetic files with `#+STARTUP: showeverything`, so they measure and read what they did.
- **Left:** an `org-mode` command, as Emacs's `M-x org-mode`, comes as its own small change
  after step 10; through `Editor::set_buffer_mode` it folds the buffer as Org opens it.
- **Public items** beyond the list above: `Editor::org_opened`, `OrgCommand::Startup`,
  `Headline::visibility` and `Outline::top_visibility`.

#### Step 10d as built: motion by headings

- **Keys, in an Org buffer,** as Org binds them: `C-c C-n` `org-next-visible-heading`, `C-c C-p`
  `org-previous-visible-heading`, `C-c C-f` `org-forward-heading-same-level`, `C-c C-b`
  `org-backward-heading-same-level` and `C-c C-u` `org-up-heading` (Emacs's
  `outline-up-heading`), each with a count, `C-u` as 4, a negative one going the other way.
  `Look`; none pushes the mark, and with several cursors each moves as Emacs's point would,
  the first error said once. Emacs's `repeat-mode` keys after them are left out, as
  `repeat-mode` is off by default.
- **Where they go** is Org's, read from Org's own functions and checked case by case: a
  heading is any line of stars and a space; the next and previous go past headings that do not
  show, and past the last or the first to the end or the start; the same level stops at the
  first and last under the parent; up skips hidden headings and, on a level-1 heading or before
  the first, says `Already at top level of the outline` or `Before first heading` once it has
  moved point to the heading's or the line's start, as Emacs does. Then point leaves hidden
  text as Emacs's point adjustment takes it (ADR 0229).
- **Matched against Emacs:** `motion/heading/corpus.el` prints where each key goes in Org
  9.8.10 (`emacs -Q --batch`, a scratch HOME), through `execute-kbd-macro` so that point
  adjustment runs, for 29 documents, five written and 24 from a fixed seed, in four or five
  fold states each (all, overview, contents, the view at open, one `TAB`), from the start and
  end of each line that shows, the middle of each heading's line and the end of the text, with
  no count, 2, -1 and 0: 45,680 cases. The test rebuilds each state from the hidden text Emacs
  printed, so it does not lean on `org::visibility`.
- **Cost:** no outline and no thread: each motion reads lines from the cursor at the cost of
  their bytes from the command's `WalkBudget` (ADR 0058), and a count step that runs out leaves
  the cursor where the step before it left it, as paragraph motion does (ADR 0190); only a
  buffer with more than 4 MiB between headings gets there.
- **Public items** beyond the list above: `motion::{HeadingMotion, HeadingError,
  move_by_headings}`.

#### Step 10e as built: Org's context, and edits at a fold

- **Org's context** (`org-fold-show-set-visibility`), as `org::show_context` gives it for the
  details Org's defaults use: on a heading's line, but for `local`, the line shows; elsewhere
  the entry shows, the text above the first heading for a place there, and a drawer or block
  folded over the place opens whole; `local` and `lineage` show the next heading's line, or the
  last heading's; `lineage` shows the heading's siblings' lines, and `ancestors` and `lineage`
  the lines of the headings above. Only outline folds change, split where a line shows; the
  others stay.
- **Where it shows** in an Org buffer (`Reveal::Context`), Org's defaults (the author's
  configuration sets neither): a cursor a command leaves inside a fold, a jump such as
  `goto-line`, xref or `M-g n`, shows `ancestors`, where other modes show every fold over it
  (ADR 0229, 5); a search or query-replace that ends with point in a fold it opened folds them
  all again and shows `lineage` around point, as Org's `org-fold--isearch-reveal`, the cursors
  staying where the search left them. While it searches, the match's folds show for now as in
  any mode.
- **Edits at a fold,** as `org-fold-catch-invisible-edits` at its default `smart`: typing,
  `RET`, `DEL` and `C-d` (Org's `org-self-insert-command`, `org-return`,
  `org-delete-backward-char`, `org-delete-char`; oso has no `M-RET` yet) first check each
  cursor. Where the character at it or before it is folded, the `local` context shows there,
  and at the character before it too if that one is. Typing, `RET` and `DEL` with only the
  character at the cursor folded, at a folded heading's end, then go on and say `Unfolding
  invisible region around point before editing`; any other is refused with `Edit in invisible
  region aborted, repeat to confirm with text visible`, and the repeat edits, as nothing hides
  there any more. With several cursors each is checked from the folds before the command and
  each context shows; one refusal refuses the command. Other commands, yank and `C-k` among
  them, are not checked, as in Org. `Editor::org_check_edit` is called by the four commands;
  other modes return at once.
- **Matched against Emacs:** `org/visibility/context/corpus.el` prints what Org 9.8.10 hides
  after each detail at the start, middle and end of every line, hidden ones included, for 22
  documents, two written and 20 from a fixed seed, in three fold states (the view at open,
  `S-TAB`'s overview with every drawer folded, then one `TAB`), and where real `C-s ... RET`
  runs end: 6,971 cases. `editor/org_visibility/reveal/corpus.el` prints what the check
  does, whether the edit goes on and what hides after it, at every place a fold is at or before
  point, for the three kinds, in 14 documents and the same states: 9,114 cases.
- **Cost:** the check reads the folds at each cursor, O(c log f), and nothing more where none
  is; the outline is read only where a fold is at a cursor, on the UI thread up to
  `ORG_OUTLINE_LIMIT`. A larger buffer shows every fold over the cursor and the character
  before it, as other modes do.
- **Left:** a match that starts on text that shows and ends in a fold (`C-s b C-q C-j` from a
  heading into its folded body) opens that fold in oso, as its search opens every fold a
  match meets (ADR 0229, 6), where Emacs's isearch opens none; it ends with `lineage` around
  point in oso.
- **Public items** beyond the list above: `org::{Detail, Shown, show_context}`,
  `editor::OrgEdit` and `Editor::org_check_edit`.

#### Step 10f as built: `TAB` on a plain list item

- **Which lines are items,** as `org-list-struct` and `org-at-item-p` read them: a bullet
  (`-`, `+`, an indented `*`, or digits and `.` or `)`, then white space or the line's end),
  outside a src, example, verse or export block. The list is read when `TAB` lands on an
  item's line, from there up and then down within the item's context: its section between
  headings, or the drawer or block it is in. Up, the list starts past text at the margin, two
  blank lines or the context's start; down, it ends at text indented no more than its first
  item, two blank lines or the context's end; a block or drawer inside an item is passed over
  whole. An item ends at the next item or text indented no more than it; its children are
  found by Org's indentation rule (`org-list-parents-alist`). `org::list` is `pub(crate)`:
  the outline does not read lists, so a document's parse costs what it did.
- **`TAB` on an item** (`org-cycle-include-plain-lists` `t`, Org's default and the author's),
  after the drawer and block check and before indenting, as `org-cycle` orders them:
  FOLDED hides from its line's end to its end before the blank lines it ends with; CHILDREN
  shows it and folds each child item so; SUBTREE shows it; `SUBTREE (NO CHILDREN)` when it
  has none; `EMPTY ENTRY` when nothing is under its line. The next state is read from what
  shows, as for a heading, and a `TAB` right after CHILDREN shows all. The folds are outline
  folds, as Org's are. Org's cycle hook then runs as after a heading's `TAB` under a heading:
  archived subtrees in the rest of the subtree fold again, with Org's message.
- **Matched against Emacs:** `org/list/corpus.el` prints, for every line Org reads as an item
  in 310 documents (10 written, 300 from a fixed seed with drawers, blocks, tabs, numbered
  and `*` bullets, two blank lines and text at the margin), where it starts, its indentation,
  its end, its end before blank lines and its first child: 1,416 items, and no other line is
  an item. `org/visibility/item/corpus.el` prints what `TAB`, `TAB TAB` and `TAB TAB TAB`
  (one keyboard macro each, so that Org sees its last command) and a `TAB` in the line's
  middle hide and say, on every item that shows, in 63 documents and three states (all
  shown, the view at open, one item's children shown): 3,196 cases.
- **Cost:** a `TAB` off an item reads one line more than before. On an item it copies the
  section out of the rope once and indexes its lines, O(s) for a section of s bytes, as
  Org's own scans back to the section's start for a drawer or a block; each item's end and
  parent are found in one pass, so a deeply nested list is linear too. It runs on the UI
  thread at any size, as a heading's `TAB` does once the outline is read. In a release build
  on a development machine, CHILDREN on an item with 100,000 child items (2.4 MB) takes about
  49 ms, most of it folding the 100,000 children; FOLDED on its last item, which reads the
  list from there up, 25 ms; and FOLDED then CHILDREN on a list nested 2,000 deep, 10 ms.
- **Left:** `TAB` on an empty item, `- ` alone, re-indents it in Org
  (`org-cycle-level-after-item/entry-creation`, `t`); here it says `EMPTY ENTRY`. A small
  pull request after this one adds it (part A below).
- **Public items** beyond the list above: `org::cycle_item`.

#### Org's `TAB` indentation, part A as built: empty headings and items change level

Org's `TAB` indentation comes in two pull requests: A, `TAB` on an empty heading or item,
which `org-cycle` does before anything else (`org-cycle-level-after-item/entry-creation`,
`t`); B, `org-indent-line` for `TAB` elsewhere, `RET` and the region.

- **An empty heading** (`org-cycle-level`): with the cursor where only spaces and tabs follow
  it on a heading with stars, spaces, perhaps `TODO` or `DONE` and a space, and nothing else,
  `TAB` sets its level from the heading above's, or 0 at the top: the first heading goes to
  level 1; one at the level above goes a level down; under a top-level heading, to level 1;
  at level 1, back to the level above; above it, a level up; below it, to one above it. So
  `TAB`s in a row go round the levels that make sense there. The stars and the space after
  them change, nothing else; a cursor right after the keyword steps over the space after it.
  A cursor right after the stars of `** ` goes to the line's start, and the next `TAB` cycles
  the heading, as in Org.
- **An empty item** (`org-cycle-item-indentation`): an item with nothing after its bullet,
  counter, checkbox and tag. The first `TAB` moves it under the item before it, or, with
  none, out to its parent's level if it is the last of its sub-list; else Org's error `Cannot
  move item`. The `TAB`s right after it go on in that direction while they can, then put it
  back as it was, which starts the cycle over, or from there out if it went in first.
- **Each move writes the whole list back,** as `org-list-write-struct` does, in a
  crate-private writer (`org::list::write`) that later item commands can share: every item is
  indented by its parent's column and bullet, ordered bullets are counted again keeping
  `[@N]` counters, an unordered item takes the bullet of the one before it, bullet spacing
  becomes one space, a parent's checkbox follows its children's, and the lines under an item
  shift with it, with tabs where Emacs's `indent-tabs-mode` puts them. So the first `TAB` on
  an empty item can change other lines of a list Org would write otherwise. The edits are the
  changed part of each changed line, one undo step, so marks and folds elsewhere stay.
- **Several cursors:** the primary decides; when it is at an empty heading's end or on an
  empty item, every cursor that is moves too, one after the other on the text the ones
  before left, each with its own cycle, in one step. An error at any cursor refuses the
  command.
- **Matched against Emacs:** `org/outline/level/corpus.el` prints the text, the cursor and
  what Org said after one to five `TAB`s (one keyboard macro each) at an empty heading's end,
  and two right after its stars, in 208 outlines (8 written, 200 from a fixed seed with
  keywords, tags, trailing blanks and text before the first heading): 1,456 cases.
  `org/list/cycle/corpus.el` does so for one to four `TAB`s on an empty item in 408 lists (8
  written, 400 from a fixed seed with ordered and unordered bullets, counters, checkboxes,
  bodies, blank lines, odd child columns and extra blanks after bullets): 1,632 cases, 839 of
  them changing other lines too. All match.
- **Cost:** a `TAB` reads the document's text once more for each cursor that moves; the list
  is written in a few passes over its items and lines, with maps where Org searches lists,
  so 20,000 items cost little.
- **Left:** a statistics cookie, `[1/3]`, is not counted again after a move, as
  `org-update-checkbox-count-maybe` would; letters as bullets, off by Org's default, are not
  items here.

#### Org's `TAB` indentation, part B as built: `org-indent-line` and `org-indent-region`

- **Where it applies:** `TAB` where Org neither cycles nor moves anything (off headings,
  items' first lines, drawers' and blocks' first and last lines) indents the line as
  `org-indent-line`; `RET` indents the line it opens the same way (`electric-indent-mode`,
  oso's default); `C-M-\`, and `TAB` with a region shown off a heading or an item, indent
  the region as `org-indent-region`. Before, `TAB` went to the next tab stop (8 columns) and
  `RET` copied the line before's indentation.
- **The rule,** with `org-adapt-indentation` nil, as `org-indent-mode` sets it: headings and
  items' first lines keep their indentation, and Org never indents them; a src block's code
  lines keep theirs (Org indents them by the block's language, which
  [ADR 0242](0242-org-src-native-indentation.md) does).
  Elsewhere a line goes where its element's context puts it: an element's first line as the
  element before it in its container, or at its container's contents' column when it is the
  first (an item's text column, one past its bullet; a drawer's or a block's first line's;
  0 in a section); a line inside an element as the line with text above it, at its
  container's contents' column right below the container's first line, and under the
  element's first line from a drawer's or a block's closing line on. The region goes
  element by element over the text as it changes: a paragraph's, a table's and a one-line
  element's lines all take the first line's column, a plain list and an example block move
  as a whole, a drawer's or a block's first and last lines take it and what is between is
  done the same way, but an example's, a verse's and a src block's lines.
- **Org's elements:** the rule reads the section around the line into Org's element tree
  (`org::element`, crate-private): headlines, sections, paragraphs, plain lists and items,
  drawers, property drawers and node properties, planning and clock lines, keywords and
  affiliated keywords, babel calls, comments, fixed-width lines, horizontal rules, tables and
  their rows, footnote definitions, diary sexps, and the greater and lesser blocks, each with
  its start, where its affiliated keywords end, its contents and its end past its blank
  lines, as `org-element-at-point` finds them. Inline tasks, LaTeX environments, dynamic
  blocks and description lists' tags are not told apart (part of Q4, left).
- **Matched against Emacs:** `indent/org/corpus.el` prints, for 308 documents (8 written,
  300 from a fixed seed with every element above, nested lists with bodies and blocks,
  affiliated keywords, odd indentation and tabs), the element Org reads at each line's start
  and end with its bounds and parents, the column `org-indent-line` gives each line, the
  column of the line `RET` opens at each line's end, and every line's column after `C-M-\`
  over all of it. All 12,038 elements match; all 5,896 `org-indent-line` columns but src
  code lines; all 5,517 `RET` columns but in tables, where `RET` goes to the next row, and
  in src blocks; and all 5,896 region columns but src code lines. 108 of the documents again with
  `org-indent-mode` on, as the person has it (`org-startup-indented`), give the same columns
  everywhere: its indentation commands read `org-adapt-indentation` nil and nothing of the
  virtual indentation, which is step 12a's ([ADR 0237](0237-line-prefixes-org-indent-mode.md)).
- **Several cursors:** `TAB` indents each cursor's line, `RET` each new line, and `C-M-\`
  each region, in one step, as for the other modes (ADR 0115).
- **Lines outside the region** that Org's pass moves, a plain list or an example block moved as a
  whole, move too, as in Emacs; until ADR 0242's follow-up they kept their indentation. A line
  outside every region takes the first region's column that moves it.
- **Cost:** a section is copied out of the rope and read once for the lines of a `TAB`, and
  once more for each new line of a `RET`, within the command's read budget (1 MiB), past which
  a line keeps its indentation. The region reads the section again after each element that
  changed a line, as Org reads it again, within `indent-region`'s budget (6 MiB), past which
  it refuses as too large.
- **Left:** Org's own `RET` in a table (to the next row) and on a link; indentation by
  `org-indent-mode`'s per-level virtual prefix (step 12a, ADR 0237); a src block's code by its language
  (Q1; `TAB`, `RET` and `C-M-\` done by ADR 0242); inline tasks, LaTeX environments and property values' alignment (Q4).
- **Public items:** `indent::org`, as the other modes' rules; the rest is crate-private.

#### Step 13 as built, part A: struck text

- A row's looks (`rows/looks.rs`) keep struck cells as they keep underlined ones, up to
  `MAX_STRETCHES` runs a row, past which a row's text has no line through it; the wrap mark and
  a fold's placeholder are never struck. Hidden `+` markers (ADR 0244) take no cells, so only
  what shows is struck.
- The scene draws them as underlines are drawn, one function for both (`boxes::row_lines`):
  under the glyphs, through the cells' middle as `through` puts a terminal's and deprecated
  code's strikes, in `OrgStrike`'s colour, now the text's, or the text's on a fill.
- Struck text is no longer dim: Emacs's `+` is `:strike-through t` and keeps the colour.
- Limit, left for a follow-up: a byte has one highlight, its innermost span's, so markup
  nested in a span takes none of the outer span's look. In `+struck with /it/ inside+` the
  `it` is italic and not struck, and the line breaks there; in `*a /b/ c*` the `b` is italic
  and not bold. Emacs combines nested faces, and so is the target. Fixed by the follow-up
  below.

#### Step 13 as built, follow-up: nested markup's looks

- Emacs, probed (`emacs -Q --batch`, Org 9.8.10) on `x +a /b/ c+ y *s /i/ t* z _u +k+ v_`:
  `b` and the `/` around it are `(italic (:strike-through t))`, `i` is `(italic bold)`, `k`
  is `((:strike-through t) underline)`, and a span's own markers carry its face.
- oso: `Highlight::OrgNested { class, around }` is markup inside one or more spans of
  emphasis: `class` (`OrgClass`) is what the innermost is, verbatim, code, a link, a date or a
  marker among them, and `around` (`OrgLooks`) the looks of the spans that hold it. The run
  type and the highlight store are as they were; `Highlight` grows from 2 bytes to 6, a run
  stays 16.
- The Org line painter keeps a stack of the open spans of emphasis, each with the looks of it
  and those under it, so a span's looks around are the top's: a line costs its length, 2,000
  spans deep too (a test). Text right in a span keeps that span's highlight.
- The renderer draws `OrgNested` in its class's face, and its look adds `around`'s: a line
  under or through it, bold, italic, or the new `FontStyle::BoldItalic`, which CoreText shapes
  in the family's bold italic font (`Menlo-BoldItalic`). A family with no bold italic font is
  shaped in its regular one, as one with no bold is; Japanese, which has no italic, comes out
  in its bold font (a test).
- A span's own markers keep their look of step 3, dim and with none of the span's, unlike
  Emacs (Q1); markers inside a span take its look, so its line does not break at them.
- Residual: a heading's title markup takes the markup's colour, not the heading level's, where
  Emacs combines them with `org-level-N` (Q3).

#### Step 13 as built, part B: the block band

- Emacs, probed (`emacs -Q --batch`, the author's modus-vivendi with
  `modus-themes-org-blocks 'gray-background`): `org-block` covers the body lines of src,
  example and export blocks, and `org-block-begin-line` and `org-block-end-line` their first and
  last lines, all with the same background and `:extend t`, the line break included, so the
  band runs to the window's edge. Quote and verse bodies have no face. A heading that ends a
  block keeps its own.
- oso: `Editor::org_block_cells` gives a window's rows on those lines, one cell rectangle a
  row, from where the row's text starts, past its line's prefix or rest prefix (Q2), to the text
  area's edge. The blocks are the line prefixes' index of block lines
  (`LinePrefixes::protecting_blocks`, which a proptest holds to `in_protecting_block`): O(log n)
  plus the block lines of the sections in view, a step a row.
- The renderer's `Face::OrgBlock` is a fill under the current line's band, as Emacs's hl-line
  over `org-block`; it is one of `SYNTAX_FILLS`, so highlighted text keeps its floors on it.
  Its colours: `#131418` in `dark`, `#f3f3f0` in `light`, `#37373f` in `dusk`, a lightness step
  of at least 0.02 from the background. In a dark theme the current line's band stands a step
  from it too; `light`'s background and current line are 0.038 apart, too near for a band a
  step from both, and a band past the current line's would hold syntax colours under 7:1, so
  there the current line shows over the band 0.014 apart.
- No band in Markdown fences in this step (Q4).

### Steps

Each step is its own pull request with its tests. Steps 5 to 7 need only step 2 and can run
beside steps 3 and 4.

1. This ADR and the doc updates.
2. `oso_core::org`'s parser and `Mode::Org`: unit tests on synthetic Org, a property test on
   random text (no panic, linear time), crafted input under time asserts.
3. Org highlighting as a worker engine, with the classes, faces and theme entries, markers
   shown dim; a perf input `.org` (the benchmark files are protected: asked first); e2e opening
   a `.org`; checked in the app.
4. Src blocks through `nested` with byte ranges, the alias table and `MAX_SRC_BYTES`, with the
   measurements that choose 64 or 32 KiB.
5. `org::tangle::plan` and `TargetSet`, pure, against the golden fixtures, with refusal,
   normalization, property and noweb-bound tests.
6. `org-babel-tangle` with the question, the remembered record and `org-tangle-forget`, writing
   through the saver; e2e with a scratch state directory and a scratch home.
7. Tangle after the person's saves, with the re-asks after an agent's edit (Q11) and a change
   outside oso.
8. The Emacs Lisp and Lua grammars.
9. FoldMap in `oso_core::display_map`.
10. Org folding and heading motion.
11. Same-width replacements.
12a. Virtual indentation through line prefixes ([ADR 0237](0237-line-prefixes-org-indent-mode.md)),
    built before step 11, as the author sees it on every line.
12. InlayMap and concealment, with the cursor lines revealed: concealment in the fold layer,
    no InlayMap ([ADR 0244](0244-org-concealment.md)).
13. The src block background band, strike drawing if not done in step 3, taller level-1 rows.

## Consequences

- FoldMap and InlayMap get built, and other modes can use them. When either goes below the
  TabMap, the bidi count and the invalid-byte table move, as `open-questions.md` says.
- Org's editing commands (`M-RET`, list and table editing, TODO cycling, capture, agenda,
  export, babel evaluation) stay out of scope; each would come with a decision of its own.
- Opening a link (`C-c C-o`) is out of scope; it would be `Person` and follow `browser_show`'s
  rules.
- Every `.org` file the person saves is planned for tangling; one with no targets costs a parse
  on the saving side.
- Tangling writes outside the project, into oso's configuration directory too, by the person's
  key, behind one question per file and set, asked again after an agent's edit or a change
  outside oso. A `git pull` or a sync of an approved file so means one more `y` before its next
  tangle. A process of the same user, an agent's shell among them, can write the remembered
  record, as it can `browser/agent-sites`.
- An Org src block of up to 32 KiB (step 4) costs the worker up to about 8 ms, under half a
  slice on the machine measured; a machine slow enough to make that outlast half a slice stops
  the document's highlighting as too slow (ADR 0111), as it would a Markdown fence's at 16 KiB
  on a slower one still. Since 2026-12-26 (ADR 0111, "Amendment (2026-12-26)") that block alone stays plain; the
  half-slice rule and the 32 KiB cap do not change.
- Concealed link targets are a spoofing surface (T3): with point on a link the echo area shows
  its target, and the whole link shows on point's line; invisible and bidi characters stay
  boxed inside concealed text.
- `docs/dev/security.md` gains the remembered record and tangle's reach when steps 6 and 7 are
  built.

## Alternatives considered

- **tree-sitter-org 1.3.3:** last released in 2022, bound to tree-sitter below 0.21 (oso is on
  0.27) so it would need a copy in `patches/`, a 2.6 MB parser with a C++ scanner, and no inline
  markup parsed. **Its nvim-orgmode fork:** not on crates.io, git only.
- **Running Emacs to tangle:** spawns a process with Lisp evaluation on file open or save, and
  needs Emacs installed.
- **A directory list for tangle on save** (the plan's first draft): replaced by the author with
  every `.org` file behind the one-time question.
- **No question, as in Emacs:** any `.org` file opened and saved could write anywhere the person
  can.
- **Remembering approvals in `config.toml`:** the author tangles that file from Org, and a
  tangle would overwrite its own approvals.
- **The question opening when a save finishes:** ADR 0072 keeps questions to commands, so a `y`
  typed after `C-x C-s` cannot answer a question that appeared under the person's fingers; the
  echo area points to `C-c C-v t` instead.
- **Emacs's silent `""` for an unresolved noweb reference:** a typo would write a broken file
  without a word.
- **Emacs's delete and re-create for a read-only target:** overrides protection silently.
- **The 16 KiB fence cap for Org:** the author's 17.6 KB JSON block would stay plain.
- **A separate face per level copied from the author's theme, or level 1 taller:** ADRs 0027
  and 0089 keep oso's palettes; taller rows wait for variable row heights.
- **Hiding markers everywhere, as Emacs does:** the text under point would not show as typed.
