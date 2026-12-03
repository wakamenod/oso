# 0214. Case commands, and `C-i` as `TAB`

- Status: Accepted (the author, 2026-12-03)
- Date: 2026-12-03

## Context

The author hit two gaps in everyday editing, as Emacs has it.

- `M-u` (`upcase-word`), `M-l` (`downcase-word`) and `M-c` (`capitalize-word`) did nothing:
  no layer bound them. `M-c` is bound only on a web page, where it copies (`browser-copy`,
  [ADR 0206](0206-a-browser-in-a-pane-through-cef.md)), and in isearch, where it toggles case folding
  ([ADR 0082](0082-isearch.md)). `C-x C-u` and `C-x C-l` were free too.
- `C-i` did not indent. In Emacs, `C-i` types the character a terminal sends for the tab key,
  so it is `TAB` in every keymap. oso reads keys from the window ([ADR 0033](0033-key-presses-and-notation.md)):
  when Control turns a key into a control character, the key comes from the key without
  modifiers, so `C-i` arrives as `C-i`, a key of its own that nothing bound.

A terminal's program had a related problem. libghostty-vt's key encoder sends `C-i` as
`CSI 105;5u` even when the program has not asked for the kitty keyboard protocol, a form most
shells do not read, so `C-i` was no tab there either.

## Decision

### The case commands

- **`upcase-word`, `downcase-word` and `capitalize-word` on `M-u`, `M-l` and `M-c`,** as Emacs's
  `casify-word`: from point across N words, and point goes past them. With a negative N, they
  change the words before point and leave point where it is. Words are `forward-word`'s
  ([ADR 0058](0058-word-motion-prefix-argument-and-secret-positions.md)), with `subword-mode`
  always on, so `M-u` on `fooBar` changes `foo`, and `M-2 M-u` both.
- **`upcase-region` and `downcase-region` on `C-x C-u` and `C-x C-l`,** and
  `capitalize-region` with no key, as in Emacs. Emacs disables the first two until a person
  enables them; oso has no disabled commands, and the author chose to run them with no question,
  as one undo step brings the text back. Each changes the region between point and mark at
  every cursor, and every cursor must have a mark ("No mark set in this buffer"). Point and the
  mark stay at their places in the text. An edit hides the region, as any edit does.
- **`capitalize`** puts the first character of each word in title case and the rest in lower
  case. The start of the range counts as a word's start, so `M-c` inside a word titles the
  character at point, as Emacs's does.
- **Unicode's case maps, with no locale:** `char::to_uppercase` and `char::to_lowercase`, a
  capital sigma at a word's end as a final sigma (`ς`), and title case from a table of the 135
  characters whose title case is not their upper case (Unicode 17): digraphs (`ǆ` to `ǅ`),
  ligatures (`ß` to `Ss`, `ﬁ` to `Fi`), Greek letters with a iota below, and Georgian letters,
  which keep their own. std has no title case, and the table needs no dependency. A final sigma
  needs Unicode's Cased and Case_Ignorable properties, which std does not give: Cased is upper,
  lower or title case, and Case_Ignorable is a short list of apostrophes, stops and combining
  marks, close enough for Greek.
- **A map that changes the length is applied as it is:** `ß` becomes `SS`, `ﬁ` becomes `FI`, and
  `İ` becomes `i` with a combining dot above. Point after the text goes after the new text.
- **Text with no case does not change.** Japanese kana and kanji have none, so `M-u` on them only
  moves point, makes no edit, leaves the buffer unmodified and adds no undo step. Full-width
  Latin letters have case, so `ａ` becomes `Ａ`.
- **One edit across all cursors,** so one undo step. Ranges that overlap become one. Only the
  characters that change are replaced, in runs cut at every cursor and mark, so that each cursor
  and mark keeps its place in the text around it however the lengths change. A read-only buffer
  refuses them, even with nothing to change, as `kill-word` does.
- **Bounds:** the words are found within a command's `WalkBudget`; past it, "Count too large" and
  nothing changes. The ranges, and the text they become, are at most `MAX_INSERT` (16 MiB); past
  it, "Too much text to change case". ASCII takes a shorter path, about 10 ms for 16 MiB.
- They are `Change` for the agent channel, as the transposes are.

### `C-i` as `TAB`

- **In the key resolver, beside shift translation** ([ADR 0071](0071-mark-and-region.md)): when
  the keys so far end with `C-i` and no layer binds them, the last key is read as `TAB`. Meta
  and Super stay, so `C-M-i` is `M-TAB` where nothing binds `C-M-i`. If that forms something,
  `TAB` stays among the pending keys, so `C-x C-i` is `C-x TAB` (`indent-rigidly`). A sequence a
  layer leaves undefined is read as `TAB` too, as an undefined key is read without Shift
  ([ADR 0110](0110-adr-0108-as-built.md)). With nothing bound to `TAB` either, the report names
  `C-i`.
- So `C-i` does what `TAB` does in every keymap: `indent-for-tab-command`, completion in a
  prompt and in the completion popup, folding in the sessions pane and `git-status`. A layer, or
  a person's `[keys]`, that binds `C-i` itself wins. `C-M-i` keeps its own binding
  (`completion-at-point` where a language server follows the buffer, ADR 0138).
- **Shift translation comes first,** and `C-I` is no tab: Emacs does not read Shift with `C-i`
  either.
- **The lossage and a keyboard macro keep `C-i`,** the key pressed; a macro's replay reads it as
  `TAB` again. `describe-key` says `C-i runs the command indent-for-tab-command, bound to TAB,
  which C-i is as in Emacs`.
- **A terminal's program gets `C-i` as a tab** (and `C-m` and `C-[` as `RET` and `ESC`, below). The terminal's routing comes before the
  resolver, so `C-i` goes to the program as the key it is, and the terminal's key encoding,
  without the kitty keyboard protocol, sends it as `TAB` (`\t`), and `C-M-i` as `ESC \t`, as
  terminals always have. A program that pushed kitty keyboard flags gets the protocol's
  `CSI 105;5u`, which it asked for to tell `C-i` from `TAB`.
- **A web page reads `C-i` itself.** It is none of the keys oso keeps over a page, so the page
  gets Ctrl-I, in a field or not, and it does not move to the next field as `TAB` does. Making
  it `TAB` there would need the window layer to send CEF a key it did not get.

## Consequences

- `C-i` needs no binding in any table, and a new keymap that binds `TAB` gets `C-i` with it.
- The key resolver's public API is unchanged: a `C-i` read as `TAB` resolves as
  `Resolution::Command`, and `describe-key` finds the difference itself by looking `C-i` up.
- `C-m` and `C-[`, which Emacs reads as `RET` and `ESC`, still arrive in oso's keymaps as keys
  of their own. That is left for a decision of their own. In a terminal they are decided below.
- The title case table and the Case_Ignorable list are written by hand for Unicode 17. A newer
  Unicode with new title case letters needs them updated; the test that the table is sorted does
  not catch a missing row.

## `C-m` and `C-[` in a terminal (2026-12-03)

The orchestrator asked, after this ADR was merged, for the same fix for `C-m` and `C-[`, which
libghostty-vt also sent as `CSI 109;5u` and `CSI 91;5u` in the legacy encoding, so that `C-[`
did not leave vim's insert mode.

- **Without kitty keyboard flags, `C-m` is sent as `RET` (`\r`) and `C-[` as `ESC` (`\x1b`),**
  in the same place as `C-i`, with Meta as `ESC \r` and `ESC ESC`. They send what `RET` and
  `ESC` send under the modes vim sets in xterm: application cursor keys and keypad, and
  modifyOtherKeys at level 2.
- **Under the kitty protocol they keep its forms,** `CSI 109;5u` and `CSI 91;5u`, which the program
  asked for.
- oso's own keymaps are unchanged: there `C-m` and `C-[` are still keys of their own.

## Alternatives considered

- **`C-i` as `TAB` when the window's key is read** (`keys.rs`): simplest, but nothing could bind
  `C-i` apart from `TAB`, and the terminal would lose `C-i` under the kitty protocol. ADR 0071
  put shift translation in the resolver for the same reason: it needs the keymaps.
- **`C-i` in every keymap that binds `TAB`:** a second row in each table, easy to miss in a new
  one.
- **A disabled-command question for `C-x C-u` and `C-x C-l`,** as Emacs's: the author chose no
  question.
- **A case-mapping crate** (`unicode-case-mapping`, ICU's `icu_casemap`): exact properties, but a
  new dependency for a table of 41 rows and two ranges.
