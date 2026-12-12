# 0284. describe-bindings and describe-mode from the live keymaps

- Status: Accepted
- Date: 2026-12-12

## Context

oso's help had `describe-key` (`C-h k`) and `view-lossage` (`C-h l`) only
([ADR 0150](0150-view-lossage-and-describe-key.md)).
[ADR 0247](0247-help-in-another-window.md) listed `describe-mode` and the other `describe-*`
commands as follow-ups, and [ADR 0132](0132-a-session-mode-for-hosted-sessions.md) expected
`describe-mode` to list session mode's keys from the active keymaps.

Five lists had a key table of their own on `?`: a review (`review-keys`, ADR 0122), its files
pane (`review-files-keys`), a pull request's commit list (`review-commits-keys`, ADR 0167), a git
status (`git-status-keys`, ADR 0127) and `*pulls: SPACE*` (`space-pulls-keys`, ADR 0243). Each
was made from the same `KEYS` table its keymap is bound from, so its rows matched the mode's
keys. But:

- their footers named global keys by hand (`C-c a v`, `C-c a V`, `C-x k`), which a
  `[keys.global]` rebinding ([ADR 0108](0108-the-user-configuration-file.md)) makes false;
- nothing showed the person's own `[keys.global]` keys, the keys they leave undefined, or that a
  mode's key takes one of theirs, which sits below every mode;
- most modes (Dired, Org, Markdown, PDF, …) had no list at all.

romacs's `describe-buffer-bindings` (read only, `lisp/romacs-help.el:233-291`) prints one section
per active keymap and marks a key a higher one shadows.

## Decision

- **`describe-bindings`** (`C-h b`) lists the keys of the keymaps a key resolves through now,
  `Keymaps::active` with no prefix argument, in `*Help*`: one section a keymap, the one that
  takes a key first at the top. The minor modes' (the `lsp` layer, `[keys.session]`, session
  mode's in a session's copy, `C-x TAB`'s, the completion popup's, a server's description's), the
  major mode's, `Your keys ([keys.global])`, and the global keymap or what takes its place (a
  buffer float's). Each section is Emacs's: a head, `Key` and `Binding`, a rule, then a row a
  key, keys alone first and each prefix key's sequences together. A prefix key is listed as the
  sequences under it; a key that opens a menu says `NAME menu`; the text command shows as
  `<characters>`.
- **Shadowing is marked, not hidden.** A key a keymap above takes, wholly or by a shorter part of
  it, is listed in the lower keymap with `(shadowed by …)` naming the keymap that takes it, as
  the resolver reads keys a key at a time. A key whose sequence `C-g` would quit says `(C-g quits
  first)`. Emacs hides shadowed keys; marking them answers "why does my key not work here".
- **What the user leaves undefined** shows in their section as `KEYS undefined`, at the shortest
  part of a lower keymap's sequence that is undefined: `"C-x x" = false` is one row, and each
  global `C-x x …` row is marked shadowed by your keys.
- **`describe-mode`** (`C-h m`) says the major mode and the minor modes on, then the sections of
  the minor modes and the major mode only, each row with the command's summary. A major mode with
  no keymap says it has no keys of its own. It ends by pointing to `C-h b`.
- **`?` runs `describe-mode`** in a review, its files pane, a pull request's commit list, a git
  status and `*pulls: SPACE*`. Their commands (`review-keys`, `review-files-keys`,
  `review-commits-keys`, `git-status-keys`, `space-pulls-keys`) and buffers (`*Review keys*`,
  `*Review files keys*`, `*Review commits keys*`, `*Git keys*`) go. In Dired, `h` runs
  `describe-mode` and `?`'s summary says `h-elp`, as Emacs's.
- **Where it shows:** `*Help*`, the buffer `describe-key` uses, shown as help-mode's commands
  show it (ADR 0247): in another window, not selected; `q` there quits it. Its lines do not wrap.
- **How it runs:** as `describe-key`, the commands only check where they run (not in a prompt);
  the dispatcher, which holds the keymaps, answers them after they succeed. Commands and menus
  the host hides are left out ([ADR 0191](0191-local-tools-and-services.md)).
- **Reach:** both are `Look` ([ADR 0085](0085-agent-channel-and-oso-mcp.md)), and `*Help*` is not
  withheld: an agent may list the keys and read them, the person's `[keys.*]` bindings among
  them. They say only key and command names. They run where secrets may be, as they read no
  key, unlike `describe-key`. While a native session's request is in sight, an agent's run of
  either waits, as other commands that change another window do (ADR 0182).

## Changes to accepted ADRs

- **ADR 0122**, "Commands" (`review-keys` is `Look`) and "Keys in a review buffer" (`?` shows
  `*Review keys*`): `review-keys` is gone; `?` runs `describe-mode`. The files pane's `?`
  (`review-files-keys`, "lists its keys") runs `describe-mode` too.
- **ADR 0127**, step 1a's keys (`?` (`*Git keys*`)): `?` runs `describe-mode`; `git-status-keys`
  and `*Git keys*` are gone.
- **ADR 0167**, the commit list's keys (`?` (`review-commits-keys`) lists the keys): `?` runs
  `describe-mode`.
- **ADR 0243**, the commands (`space-pulls-keys` (`?`)) and "`?`'s legend … names `o` and `y`":
  `?` runs `describe-mode`, which lists `o` and `y` from the keymap; `space-pulls-keys` and its
  legend are gone.
- **ADR 0134**, the key table: `h` runs `describe-mode`, and `dired-summary` adds `h-elp`.

## Consequences

- A `[keys.global]` key, an undefined one, and one a mode takes from the person show as they
  work. The five lists' help follows the keymaps, so a key added to a mode's table is listed
  with no second place to change.
- The five footers' hand-written global keys are gone; `C-h b` lists those keys from the live
  keymaps.
- `?` in those lists no longer replaces the list in its window: `*Help*` comes beside it.
- `C-h b` in a terminal is the terminal's program's unless oso keeps `C-h`; `M-x
  describe-bindings` lists the keys, and says that keys the terminal sends its program are not
  listed.
- oso-core is unchanged: the dispatcher reads the keymaps through `Keymap::bindings`,
  `menu_bindings` and `lookup`.
- Follow-ups: `describe-function`, `where-is` and `apropos-command` over the registry (ADR 0247's
  list); a mode's own description above its keys; `<prefix> C-h` listing one prefix's keys, as
  Emacs's `describe-prefix-bindings`.

## Alternatives considered

- **Keep the static tables and add `C-h b` and `C-h m` beside them:** two lists to keep right,
  and the footers stay wrong after a rebinding.
- **Hide shadowed keys, as Emacs does:** shorter, but the person cannot see why their key does
  nothing in a mode.
- **Person-only, withheld from agents:** the lists hold no buffer text and no secret, and an
  agent helping with the configuration needs to see which keys work.
- **A new `Keymap::undefined` walker in oso-core** to list every key the user leaves undefined:
  a public API change; an undefined key that hides nothing below changes nothing, so the rows
  found from lower keymaps' sequences are the ones that matter.
