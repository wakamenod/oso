# 0227. Filling a judge's submit page

- Status: Accepted
- Date: 2026-12-04

## Context

[ADR 0191](0191-local-tools-and-services.md) brought jejeje, the author's Emacs client of the
competitive programming CLI `je`, to oso: preparing a contest, the tests, the contest's info, the
problem's page, the template and the version. jejeje.el has one more command, its submit. It
reads the judge's submit page shown in Emacs's xwidget browser (AtCoder, Codeforces, yukicoder or
AOJ), lists the page's languages in a `completing-read`, with the text a table of file
extensions gives (`cpp` → "C++ (GCC", `rs` → "Rust", …) as its initial input, sets the language
select and fires its `change`, puts the buffer's text in the page's code editor (Ace's
`setValue` on AtCoder), and scrolls to it. It never presses the submit button: the person checks
the form, passes Cloudflare's check if the page has one, and submits. It never signs in.

[ADR 0206](0206-a-browser-in-a-pane-through-cef.md) gave oso a browser, and `C-c j w` opens the
problem's page there (#726). The author asked for the submit too. Two things stood in the way:

- Every script oso runs in a page runs in an isolated world of oso's (B4b), which the page's
  scripts cannot reach, and B4b says that no other script reaches a page from oso. AtCoder's
  code editor is an Ace editor, a JavaScript object of the page's own world: an isolated world
  sees the same DOM but none of the page's objects, so it cannot call it. Setting only the
  form's hidden text area would not do: the page fills it from the editor when the form is
  sent.
- What a page gives oso is a remote attacker's text (T3), and what oso gives a page is the
  page's to keep.

## Decision

The author chose, on 2026-12-04: AtCoder only, the origin `https://atcoder.jp` alone, other
judges left to be added later; the languages offered in a prompt as jejeje.el does; and, the
same day, the one script in a page's own world, on these conditions: on atcoder.jp's pages
only, from the person's submit command only, never from an agent, and only the built-in fill.

- **`jejeje-submit`, `C-c j s`** (the jejeje menu's `s`), `Person`. It takes the selected
  buffer's text as it is, saved or not, as jejeje.el does; not from a buffer that may hold
  secrets (ADR 0044), a terminal, a buffer with no file, an empty one, or more than 512 KiB,
  AtCoder's bound. jejeje's thread reads `.je-meta.json` as `C-c j w` does, and takes the task
  named as the directory is: its address must be `https://atcoder.jp/contests/C/tasks/T`, `C`
  and `T` of letters, digits, `_` and `-`, at most 64 each. Another judge's task, or no task,
  is said and nothing opens. A build with no browser says it has none.
- **The page:** `https://atcoder.jp/contests/C/submit?taskScreenName=T`, opened as `C-c j w`
  opens a problem's page, in a new page buffer in the window that shows a judge's page, else
  the other window (ADR 0191), the solution staying selected; or, if a page of the person's already shows that path, loaded and in a window,
  that page. A site on `[browser] brave_sites` opens in Brave, and nothing is filled.
- **Where it may act:** only a page of the person's own: not an agent's (B6a), not one lent to an
  agent (B6c), not one opened from withheld text (ADR 0198). Only once its load has ended, and
  only while oso knows its address to be the submit page's origin and path, exactly. If the
  judge sent it to `/login`, the echo area says "Sign in to AtCoder on the page, then run
  jejeje-submit (C-c j s) again", and nothing more is done: the person signs in on the page, and
  oso never sees how. Another address is said, not touched.
- **The languages** are read by a fixed script, `oso-browser/src/scripts/judge.js`'s
  `languages`, in an isolated world of the page's main frame made as link hints' is (B4b): the
  options of the language select of the task the form shows (`#select-lang select`, the shown
  one, else `select[name="data.LanguageId"]`), but a placeholder with no value and a disabled
  one, at most 500, each value and label at most 200 characters. The script first checks the
  document's location against the origin and the path. oso reads at most 1 MiB of the answer,
  in its shape only, with the call's word; the labels are made printable, each at most once,
  shown in the prompt and, the one picked, in the fill's echo, which is withheld from agents
  (ADR 0085); never logged, and `Debug` prints how many were picked, not which.
- **The prompt** `Language: ` (`jejeje-submit-language`, over `jejeje-languages`) lists them in
  this order: the label picked last for the file's extension in this run of oso, then those of
  the language the extension suggests (jejeje.el's table: a label that starts with `C++`, `C`,
  `Python`, `Ruby`, `Rust`, `Haskell`, `Java`, `Go`, `JavaScript`, `TypeScript`, `Kotlin`, `C#`
  or `D`, then a space or a bracket), then the rest, each in the page's order. `RET` takes the
  first. Only a label the page offered is taken. It opens only if no prompt is open; closed with
  no answer, the submit ends.
- **The fill** runs in the page's main world, the page's own, as the editor is only there:
  `Runtime.evaluate` of `document` in no context of oso's gives the document as an object of
  that world (`devtools::Request::MainDocument`), and `Runtime.callFunctionOn` calls
  `judge.js`'s `fill` on it (`devtools::Request::FillOn` with `scripts::JudgeFill`), with
  `userGesture` false. `FillOn` carries only the fill, and `CallOn` cannot carry it, so that
  nothing else of oso's is called on that document. oso checks
  the page before asking for the document and again before the call: still fillable, not
  loading, at the submit page's origin and path. The origin, the path, the task, the language's
  value and the code go only as the call's arguments, JSON values, never in the script's text.
  The function is strict and names its parameters, with no spread, which would run the page's
  array iterator over them first; the script, strict too, first checks the document's location
  (`location` and its members are ones a page cannot redefine), before it calls anything a
  page could have replaced, and that the code is at most
  512 Ki UTF-16 units; sets the task select if it names another task and offers this one; sets
  the language select and tells `input` and `change`, which bubble, so that the page's own
  handlers follow; calls the editor's `setValue(code, -1)`, Ace's, which keeps itself as its
  element's `env.editor`, and sets the form's `textarea[name="sourceCode"]` and tells it; and
  scrolls the editor into view. It never clicks, focuses the submit button, sends the form or
  calls `requestSubmit`. It answers one of `filled` (with whether the language was taken),
  `wrongPage`, `tooLong`, `noForm` and `noEditor`, which oso reads, at most 4 KiB, only to say
  in the echo area, withheld from agents: "Filled the form in LANGUAGE: check it, then press
  its submit button yourself", or why nothing was filled.
- **Waits:** the page's load for 60 s (the first page starts the browser), each answer for 3 s.
  A load of the page while its languages are read or the form is filled ends the submit; one
  while the prompt is open is met by the fill's checks of the address, by oso and by the script.
  One submit at a time: a new one, once its buffer is taken, ends the one before, whether or
  not it finds its page. The page buffer killed ends it.
- **Logs:** the log says that a form was filled and with how many bytes, never the code or the
  language; `Debug` of the call and of the submit's state prints the code's length only.
- **A dev build** takes another origin from `OSO_DEV_JUDGE_ORIGIN`, `http://127.0.0.1:PORT`
  only, so that a check fills a stand-in page; the name is behind the `dev` feature, and no
  release build has it.
- **Library items** (the author approved them on 2026-12-04):
  `oso_browser::devtools::Request::MainDocument` and `Request::FillOn`,
  `oso_browser::scripts::JudgeFill`, whose `Debug` prints the code's length only, and
  `Call::JudgeLanguages`; and `oso_core::editor::JejejeRequest::Submit` and
  `JejejeRequest::SubmitLanguage`.

### What the page sees

The page sees the filled form, which is the point, and the page's scripts can see the fill as it
happens: they own the main world, so they can wrap the functions `fill` calls (`setValue`,
`dispatchEvent`, the `value` setter) and read their arguments, the code and the language, or the
call's word, and they can answer anything. That gives them nothing they would not get from the
form a moment later. A page at another origin does not get the call: oso checks the address it
knows before asking for the document and again before the call, and a load of the page ends
the submit, as a new document also ends the object the call is made on. The script's own check
of the document's location comes before any code of a page's could run, as the function is
strict, spreads nothing and calls nothing a page can replace before it, so it guards the
writes; but the arguments, the code among them, have reached the page's world by then, so it
is oso's checks that keep them from another origin. The answer cannot make oso do anything but
say one of its messages. No page data reaches oso but
the languages' labels and values, bounded, and the answer's word.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B4b: "`devtools::Request` writes only
  these requests, … and a click at a finite place in a bound; no other method or script reaches
  a page from oso." Now also `Request::MainDocument`, and `Request::FillOn` on the document it
  gives: one fixed script, `judge.js`'s `fill`, reaches a page's main world, on the person's
  command only, never an agent's, on the submit page's exact origin and path only (the author
  approved, 2026-12-04).
- ADR 0206, "Browsing", link hints: "a script in an isolated world … Page scripts cannot reach
  the isolated world". Still true of every script but `fill`, which runs in the page's own
  world, as "What the page sees" above says.
- [ADR 0191](0191-local-tools-and-services.md), Context: "The author cut everything web: no
  web view, no form injection for submitting, …". ADR 0206 brought the web view; this ADR
  brings the submit's form filling, which the author asked for, on AtCoder only, and the person
  still submits.
- ADR 0191, jejeje's commands: `jejeje-submit` and `jejeje-submit-language` join them, hidden
  with them while no `je` is found, and `Person`.
- ADR 0191, "Keys, once set up": "jejeje's menu on `C-c j` (`p` prepare, `t` test, `i` info, `w`
  the problem's page, `T` template, `V` version)", and "The menu on `C-c j` has `w`, `T` and
  `V`": the menu also has `s`, the submit.

## Consequences

- The author submits from oso as from Emacs: `C-c j s`, `RET` on the language, a look at the
  form, and the page's own submit button.
- The selectors are jejeje.el's, which work on AtCoder's page today. If AtCoder changes its
  form, the echo area says that nothing was filled (`noForm`, `noEditor`), or that the language
  was not taken, and the selectors change here.
- Codeforces, yukicoder and AOJ are left out. Each would add its origin, its selectors to
  `judge.js`, and its task's submit path, as jejeje.el's backends do; AOJ's Element UI select
  would need clicks on its list, which this ADR does not allow.
- The fill was checked by hand in a dev build, against a stand-in page on `127.0.0.1` written
  for the check, and AtCoder's own page only signed out; the author checks AtCoder's signed-in
  form by hand. No automated test runs `judge.js` in a page: oso's end-to-end tests have no
  browser.

## Alternatives considered

- **The form's text area alone, from the isolated world:** no main world, but AtCoder fills the
  text area from its editor when the form is sent, so the code would not go.
- **Keys typed into the editor** (`Input.insertText` after focusing it): the editor's own
  completion and auto-indentation would change the code, and DevTools input carries user
  activation (B6b).
- **The page's global `ace.edit('editor')`,** as jejeje.el calls it: a name the page could
  replace; the element's `env.editor` is what `ace.edit` itself returns, and needs no global.
- **No languages leaving the page:** a table of labels in `config.toml`, matched in the page. The
  author chose jejeje.el's prompt: AtCoder's labels change with each language update, and the
  prompt shows what the page offers.
- **Pressing the submit button:** never. The person checks the form and submits, as with
  jejeje.el, and a page's check for a person (Cloudflare's) stays theirs.
