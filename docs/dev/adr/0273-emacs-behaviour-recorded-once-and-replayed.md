# 0273. Emacs's behaviour, recorded once and replayed

- Status: Accepted (the author, 2026-12-11, through the orchestrator)
- Date: 2026-12-11

## Context

oso follows Emacs where the author has not chosen otherwise. Agents check what Emacs does by
running it: `emacs -Q --batch` on synthetic text, and the result goes into an ADR (0229, 0235,
0242 and others) or a comment (`dispatch/fold_tests.rs`, `motion/hidden/tests.rs`). Some
areas have differential corpora that a test reads, such as Org's indentation (`indent/org`),
visibility (`org/visibility`) and tangling (`org/tangle`). For keys on text in general there is
none. So a pasted result is read once:

- Nothing replays it. When oso drifts from it, no test fails.
- Nothing says which differences are meant. A difference the author chose and one nobody
  noticed look the same.
- A new Emacs or Org can change the answer, and nobody notices.

The idea of recording an editor's behaviour and replaying it comes from romacs
(<https://github.com/romacs-org/romacs>), as prior art only. None of its code was read or copied,
nor any of GNU Emacs's tests (ADR 0020).

## Decision

### 1. Probes: keys on a text

`crates/oso/src/dispatch/emacs_probes/probes.txt` holds the probes, written for oso. Each
probe has:

- a name;
- the ADR whose behaviour it shows, optionally;
- the buffer's file name, which picks the mode in both editors (Fundamental mode by default);
- the keys, in Emacs's notation (ADR 0033), which both `kbd` and oso's `KeySequence` read;
- the text, with `-!-` at point and, optionally, `-m-` at a mark that is set but not active.

A probe gives the resulting point, the mark, whether the region is active, and the text.
Probes use only keys that batch Emacs binds as a graphical frame does: there, `<home>` and
`<end>` go to the buffer's ends.

### 2. Recorded once with a local Emacs

`just emacs-probes` runs `record.el` in `emacs -Q --batch`, with a scratch home. It writes
`recorded.json`, which is committed.

- The file is stamped with `emacs-version` and `org-version`.
- It holds a copy of each probe's input, then the result.
- Each probe gets a fresh buffer, `transient-mark-mode` on, and empty kill, mark and search
  rings.
- The keys run as a keyboard macro, so an error stops them, as it stops a macro. The error is
  recorded for the reader and not compared.

Positions are 0-based character offsets. The recording is deterministic: two runs give the
same file. The recipe is not part of `just ci`. It is run when a probe is added or changed,
and when the local Emacs or Org changes.

### 3. Replayed in `just ci`, with no Emacs

`dispatch/emacs_probe_tests.rs` runs each probe through the `Dispatcher` and compares the
result with the recording. The editor holds the probe's text and the mode its file name gives,
in a window of 23 rows by 80 columns, as batch Emacs's window has. The keys go one at a time,
as a macro runs them:

- isearch's jobs run after each key;
- a yank's read of the clipboard finds oso's own kill, as batch Emacs, with no clipboard,
  yanks its newest kill.

The test also fails when the probes and the recording disagree: a probe that is changed, new
or gone since the recording.

### 4. The divergence list

`emacs_probes/divergences.txt` has a row `PROBE ADR FIELD` for each difference oso means to
have. `FIELD` is `point`, `mark`, `region` or `text`, so each row pins one field, and a probe
that differs in two fields has two rows. A comment above the rows says what the difference
is. The replay fails:

- when a result differs from Emacs's in a field no row names;
- when a row's probe now matches Emacs in that field;
- when a row's probe no longer exists;
- when a row's ADR does not exist;
- when a row is listed twice.

Only an ADR can accept a difference. A difference from Emacs that no ADR accepts is a bug. Its
probe stays out of the list until the bug is fixed; the fix adds the probe back.

### 5. Results from Emacs become probes

A behaviour checked in Emacs that is keys on a text becomes a probe, instead of a result pasted
into an ADR or a comment. The ADR or comment names the probe. Other behaviour stays as it is
now:

- what Emacs draws;
- windows;
- packages outside `emacs -Q`, such as consult and Corfu;
- the file system.

Rules that a generated corpus checks better also stay as they are, such as Org's indentation
over hundreds of documents.

The first probes cover the region and the mark (ADR 0071, ADR 0074), editing basics (ADR
0030), folds in Org (ADR 0229, sections 5 and 6), and Org's indentation and its src blocks'
(ADR 0228, ADR 0242).

## Changes to accepted ADRs

- **ADR 0037, Rules:** a new rule holds. A behaviour taken from Emacs that is keys on a text is
  a probe, replayed at layer 2 (command scenario tests), not a result pasted into an ADR or a
  comment.

## Consequences

- A drift from Emacs fails `just ci`, and so does an accepted difference that is no longer
  there.
- Each accepted difference is listed in one place, with the ADR that accepts it.
- A new Emacs or Org is checked by running `just emacs-probes` and reading the diff of
  `recorded.json`.
- The first replay found two bugs against ADR 0229, section 5: `M-f` stops inside a fold, and
  `C-k` at a fold's start kills only the line break. Their probes come back with their fixes.
- Batch Emacs is not a graphical Emacs. Its keys for `<home>` and `<end>` differ, and some
  commands read the window. Probes avoid those.
- Recording needs a local Emacs; replaying does not.

## Alternatives considered

- **Running Emacs in CI:** CI would need Emacs and Org at pinned versions on every runner, and
  each run would take longer. A committed recording is reviewed like code and needs nothing.
- **Probes written as JSON or Emacs Lisp:** the text with a marked point is easier to read and
  write as lines. Both sides parse the line format in a few dozen lines.
- **A divergence list without fields:** a probe listed for one difference would then hide any
  other difference it later shows.
- **Importing Emacs's or romacs's tests:** both are GPL (ADR 0020).
