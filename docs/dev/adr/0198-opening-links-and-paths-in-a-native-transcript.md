# 0198. Opening links and paths in a native transcript

- Status: Accepted (the author, 2026-11-29), amended by 0207
- Date: 2026-11-29

## Context

A native session's transcript ([ADR 0165](0165-native-claude-sessions-the-route.md)) shows the
web addresses and file paths Claude writes in its replies, but nothing opens them: `RET` shows a
tool call's whole result, and "nothing opens a link here" is the reason a link's target may hide
behind plain words. The author wants `RET` to open them as their Emacs package ECC does, where
`RET` on a URL opens the browser and on a path the file, at the line written after it, beside the
conversation. ECC is GPL: its behaviour was read, and none of its code is here.

## Decision

- **Key:** `RET` in a native session's transcript is `native-session-visit` (`Person`). On a
  reply's line it opens the address or the path at point; anywhere else, and on a queued row, it
  does what `native-session-result` did, which stays a command.
- **Where:** only a reply's lines, and only the one point is on, read when the key comes:
  drawing costs nothing more (`sessions::native::links`). Which piece point is on is found by
  walking the reply as drawing it whole does, once per key, at most `wire`'s 1 MiB. A fence's
  code holds no link; inline code holds paths but no address. A link's words give the target
  the renderer read for them on their line, never another written in them. Lines past 16 KiB
  are not read.
- **Addresses:** `https://` or `http://`, after no letter or digit, and a letter or digit, up
  to a space, a control character, a quote, a backtick, `<`, `>`, `、`, `。`, `「`, `」`, `（` or
  `）`, less any of `. , ; : ! ? ] *` at its end and a `)` there while it holds no `(`. A plain `https` address, as `open_link` takes it, opens with the system's
  opener through `oso_platform::process::open_link_unlogged`, off the UI thread: the transcript
  is withheld from agents, and an address may carry a token, so it stays out of the spawn line's
  log. A plain `http` address is copied to the kill ring and the clipboard; any other is only
  said. Nothing else is a link.
- **A hidden target opens at once,** and the echo area says it, its scheme and host whole and
  of the rest what fits in 200 characters, as ECC does (the author's
  choice). This differs from [ADR 0120](0120-the-terminal.md)'s Q7 and
  [ADR 0127](0127-source-control-and-github.md)'s `o`, which show the target first: there any
  program's output is the text, here only Claude's reply, its target hides only behind plain
  words, and a second key on every link was judged not worth it.
- **Paths:** a run of ASCII letters, digits and `_ . ~ / @ + -` that ends in a name of at least
  four bytes with an extension, starts with `/`, `~/`, `./` or `../`, or has two slashes; not one
  with `//`, a mail address, nor what follows a `:`. `:L`, `:L:C`, `#LL` and `#LL-LM` give the
  line (from 1) and column. `~/` and an absolute path are taken as written; a relative one
  against the session's directory, then its repository's root as `project::detect` finds it
  (no higher than the home directory), then, if it has no `..`, as the end, on a directory
  boundary, of a file or directory the session's calls named, the newest first, at most 4096.
  Only one that is there, a regular file or a directory, opens, looked for on a thread of its
  own, at most four at once; a missing one opens nothing and the echo area says where it
  looked. A path on another computer, an automounter's or a device's (`//host`, `\\host`, a
  prefix other than a drive's, `/net/…`, macOS's `/Network/…`, a Windows device's name such as
  `NUL` or `COM1.md`) is never looked at. No project-wide or machine-wide search.
- **Outside the session's directory:** it opens, as `C-x C-f` would ([ADR 0009](0009-project-trust.md):
  opening runs nothing; a secret file is a secret buffer, ADR 0044), and the echo area says so.
- **Window:** the next window in `C-x o`'s order that is neither docked (ADR 0170), as the
  session's composer, nor the side window; when there is none, a new one below. The transcript
  and its composer stay in sight; a file at its line and column, a directory as a listing. Only if
  the window `RET` was pressed in is still selected and still shows the transcript when the look
  ends.
- **The echo area** says what was opened, copied or not found with `echo_withheld_text`: out of
  `*Messages*`, the log and the channel's reads, as the text comes from a withheld buffer.
- **Public item:** `oso_core::editor::NativeAction::Visit(usize)`, the byte of point's line.

## Changes to accepted ADRs

- **ADR 0165, part 1b-2b's keys:** "`RET` shows the whole result of the call at point" becomes
  this ADR's `native-session-visit`, which does that off a reply's address or path.
- **ADR 0165, "What Claude writes cannot hide or pass for oso's":** "Other lines are not looked
  at: nothing opens a link here" no longer holds; links open as above. The rule that hides a
  target only behind plain words stays.
- **ADR 0191, the openers' callers:** `open_link_unlogged` may also be called from
  `app/sessions/hosting/native/visit.rs`'s `open_address`, once; the guard
  (`crates/oso/tests/architecture/openers.rs`) lists each opener's callers.

## Consequences

- An address or a path Claude writes opens with one key, and no address reaches the log.
- A link whose words hide its target opens a page the person has not seen the address of; the
  echo area names it as it opens.
- A path written relative to another directory than these three is not found. Paths in tool
  rows' headings and diffs do not open (ECC's `visit` of headings and diff lines is not taken).
- Paths with characters past ASCII are not read as paths.

## Alternatives considered

- **Show a hidden target first, open on a second `RET`** (ADR 0120's rule): safer against a
  misleading link, a key more on each; the author chose ECC's behaviour.
- **Log opened addresses through `open_link`,** as the PR's `o` does: simpler, no guard change,
  but the log would hold what a withheld buffer shows.
- **Underline bare addresses and paths as ECC does:** a scan of each line as it is drawn; the
  author kept today's look.
- **Open in the selected window,** as `*result: NAME*`: the transcript goes out of sight.
- **Ask or refuse outside the session's directory:** a question for what `C-x C-f` opens freely.
- **Search the project's files and the machine (`mdfind`) for a short path,** as ECC does: a
  walk or a process for a key; left out.
- **A key of its own (`C-c C-o`)** and `RET` for results alone: the author chose `RET`.
