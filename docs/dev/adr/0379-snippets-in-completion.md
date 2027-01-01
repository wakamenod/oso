# 0379. Snippets in completion

- Status: Accepted (the author, 2026-12-30), amended by 0383. All six steps are built.
- Date: 2026-12-30

## Context

Completing a C++ method put in its name alone, with no parentheses. A language server sends more only to a client that
says it takes snippets: a text with stops in it, the places the cursor goes to in turn. oso says it takes none, by question
22 of [ADR 0138](0138-language-servers.md), which the author answered on 2026-11-16 with "(a) No snippets: plain text".

**On 2026-12-30 the author asked for full snippet support. This ADR reverses that answer, at the author's wish.** Only
parentheses, with no stops, was offered as the cheaper way and not chosen.

What clangd 21 answers, asked on 2026-12-30 about made-up files:

| Typed | With no snippets | With them |
|---|---|---|
| `c.ad` | `add` | `add(${1:int price}, ${2:int count})` |
| `c.cl`, which takes nothing | `clear` | `clear()` |
| `c.ad` before a `(` | `add` | `add` |
| `&twi` | `twice` | `twice(${1:int x})` |
| `each(twi`, where a function is wanted | `twice` | `twice(${1:int x})` |
| `whi` | nothing | `while (${1:condition}) {\n$0\n}` |

So a call never says where it ends, a template's lines come with no indentation, and a function that is only named comes
with a call.

The other servers were read about, not run: their sources of 2026-12-30.

- Arguments come from rust-analyzer, gopls, sourcekit-lsp, jdtls, Dart's server and phpantom_lsp. ty sends empty parentheses,
  with a setting. No parentheses come from the servers for TypeScript, Ruby, Kotlin and SQL, and Haskell has none.
- phpantom_lsp, just-lsp and taplo seem to send snippets whatever a client says it takes.
- taplo gives one number to several stops with different texts. texlab and sourcekit-lsp do not escape every backslash.
- Choices come from jdtls, Dart's server, lemminx and bash-language-server. No transform was seen.

## Decision

### What the author chose (2026-12-30)

- **A thin frame** is around the stops not yet reached. The one the cursor is at shows as the region.
- **Templates are in the list too:** `for`, `while`, `main`, and those written after a value.
- **`M-RET` in the popup puts in the name alone,** and the popup's edge says so. After a C or C++ `&` that is no operator
  between two values, a function's name comes alone by itself.

### Reading a snippet

oso reads the protocol's grammar on the session thread, and **evaluates nothing in it**:

- **A stop's number again,** bare or with the same text, is another place of that stop, and takes the text of the first one that has any.
  With another text it is a stop of its own.
- **`$0` is the last stop.** With none, the end of the text is.
- **A choice** goes in as its first one, and its values are offered when the cursor comes to it.
- **A variable gives nothing,** whatever it names: no file's name or path, no selection, no clock, no clipboard. One with a text of its
  own gives that text. **A name the protocol does not know stays as written,** `$name`. The protocol would put in the name without
  the `$`, which spoils a shell's or PHP's variable that a server forgot to escape.
- **A transform's regular expression is never run.** Its stop takes the text unchanged.
- **What does not read** stays as written: an opener with no end, or a backslash before a character it does not escape.

**Bounds,** on top of ADR 0138's 16 KiB for an item's text: 64 stops, 256 places, 8 placeholders inside one another, 4 digits in a number and
256 bytes in a choice, of which 64 are offered. The text's bound holds after mirrors are filled in, as they can make a short snippet long. A snippet past the first
three or the text's, or with a stop inside itself, keeps its text and loses its stops.

### Picking among a stop's values

- **Coming to a stop that is a choice opens the list of its values,** in the completion list's place, with the one that is there selected. No server
  is asked. A choice of one value, and one where the snippet ends, open none.
- **`TAB` keeps what is there and goes on.** After a move in the list it takes that value and goes on at once (the author, 2026-12-31). `RET` takes the value
  and stays. `C-g` closes the list, and `C-M-i` opens it again.
- **Typing narrows the list** by all that is typed in the stop. A text that no value matches closes it and stays, as in any other stop.
- **The value goes in at each place of the stop,** and with several cursors in each copy.
- A value taken is not kept in the history of completions, which is of a server's items.

### Which servers are told

A server is told that oso takes snippets only if its entry says so, clangd first. Each other one follows once what it sends was seen from
the server itself, in step 5. An entry the person adds has it off until they turn it on.

### Filling in

- **The stop the cursor is at is selected at all its places,** so what is typed replaces it, in its mirrors too, as with several cursors.
  An opener or a quote typed over an untouched text replaces it, where over a region it would wrap it ([ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md)).
- **`TAB` goes to the next stop, `S-TAB` to the one before, and `C-g` ends it.** These hold only while stops are left. While the popup is open, its own keys
  come first.
- **It ends** at the last stop, when the cursor leaves its text, when an edit of another's takes a stop's edge, on a reload, and when the insert is undone.
  The text stays as it is, unfilled names too.
- **While another window or buffer is in front** it is kept, with its keys off.
- **The insert is one step to undo,** with its edits besides its own.
- **After a save** that trims or reindents, the stops move with the text. An empty stop alone on a blank line gets its mode's indentation as the
  cursor comes to it.
- **A typed `)`** steps over the one the snippet brought.
- **Agents** see no stops, as they see no popup, and the keys' commands are `Person`.

### The popup

- **A `(` right after the cursor:** the name alone goes in, whatever the server sent.
- **The word typed whole** opens no popup by itself, as before. `C-M-i` then puts in its parentheses.
- **`C-M-i`'s common prefix** is worked out over the names, not over what follows them.
- **The preview off the first row** shows the name alone where the row has stops, as that is what any key but `TAB` and `RET` puts in.

### Steps

1. The reader. No server is told anything new.
2. Parentheses and stops for clangd, at one cursor. At several, the name alone. The frame around the stops not
   yet reached is a change of its own, 2b.
3. Templates, their lines' indentation, `M-RET`, and `&`.
4. A completion inside a stop, mirrors, and several cursors.
5. The other servers, one or a few at a time.
6. Picking among a stop's choices.

A person's own snippets are no part of this. The editor takes a snippet already read, and knows nothing of servers, so they would need only
another source.

## Changes to accepted ADRs

Each passage stays as written. What holds now follows it, each from the step that builds it.

- ADR 0138, question 22, "**Answer:** (a)", and "**No snippets (Q22):** oso claims no snippet support, so the server sends plain text":
  reversed, as above.
- ADR 0138, "**With several cursors (Q21):** the item's text goes in at every cursor whose word before it is the primary's": with its stops, from step 4.
- ADR 0138, step 9b, "joins the insert's undo step if nothing changed since […] otherwise it is dropped", and [ADR 0053](0053-edit-core.md), the same: as
  under "A `use` line that comes late".
- ADR 0218, "an opener (a quote the mode pairs included) wraps each cursor's region": but not a stop's untouched text.
- ADR 0218, "A closer the person typed, or one that came from a yank or a file, is not stepped over": one a snippet brought is.
- [ADR 0236](0236-the-completion-popup-s-first-row-takes-ret.md), "`C-M-i` says `Sole match`": not where the item has more to put in.
- [ADR 0238](0238-corfu-s-order-preview-and-completion-at-point.md), the common prefix and the preview: as under "The popup".
- [ADR 0343](0343-dart-and-flutter.md), "`completeFunctionCalls` and `enableSnippets` false": in step 5.

## Consequences

- JavaScript, TypeScript, Ruby, Kotlin and SQL get no parentheses, as their servers send none, and oso does not guess.
- `TAB` does not indent while stops are left.
- A row may put in more than it shows. One undo takes it out.
- `oso-lsp` gains the private module `protocol::snippet`. Its `Snippet` and `snippet` join the public API, and `plain` goes.

## Alternatives considered

- **Parentheses alone, with no stops.** Cheaper, but the arguments' names are half of what a server knows, and the author chose the whole.
- **Telling every server at once.** What most of them send was only read about, and a wrong guess would show in each language on the same day.
- **Filling in the variables.** Few servers send one, and each would let a server's text take in what the person did not put there.
- **A machine of its own to keep mirrors alike.** Several cursors do it already, for every command.

## As built

### Step 1: the reader (2026-12-30)

`protocol/snippet.rs` puts the tokens of `snippet/scan.rs` together, and `Offered::text` is the text of what it reads. No server is told of snippets, so
this changes only one that comes unasked. Four cases went in wrong before:

- `\,` and `\|` lost their backslash outside a choice.
- A `\,` in a choice ended the choice.
- A transform left parts of itself in the text, and an unknown variable was dropped.
- A number given again was left out of the text.

### Step 2a: parentheses and stops for clangd (2026-12-30)

Until 2b, only the stop the cursor was at showed.

- **The claim:** an entry's `snippets`, true for clangd alone, goes to `initialize` as `snippetSupport`. `[lsp.servers.<name>]` takes
  `snippets = true` or `false`. From a server not told, a snippet still goes in as text, with no stops.
- **At most 20,000 places** of stops are kept of one answer. The items after them go in with no stops.
- **A template** (the kind `Snippet`) is left out of a told server's answer until step 3 indents its lines.
- **The stops** are ranges in `editor/servers/snippet/stops.rs`, which follow every edit of the buffer. What is typed at an edge goes in the stop
  the cursor is at, and in those around it that end there too. An edit that takes a stop whole drops it; one that takes a part ends the snippet.
- **An edit elsewhere,** such as an added `#include` line that comes late, hides a window's regions as before. The stop's is then shown again.
- **The region is a Shift motion's,** so `C-b` hides it and the name can be edited.
- **A `)` typed over an untouched last argument** deletes the argument and steps over the closer, as typing replaces it and the closer is there.
- **The name** of a snippet is its text before the opener of its first stop, or before its first `(` or `<`.
- **Inside a stop,** until step 4, a completion with arguments goes in by its name, and the first snippet goes on. One with nothing to fill in goes in
  whole. Of a stop with several places, only the first is gone to; the others are text.
- **Not done yet:** an empty stop on a blank line gets no indentation, as clangd sends none outside a template (step 3).

### Step 2b: the frame, and TAB on a row typed whole (2026-12-30)

- **The frame** is one pixel at 1x, in the foreground of the face `Field`, over the text and under the cursors, in the snippet's own window. An empty
  stop is an upright box three pixels wide where its text would start. The stops come from `Editor::snippet_cells`, which
  looks at the rows in view, and a pane takes them in `Sprites::stops`.
- **An empty stop alone on an empty line** has its box at the column the line gets once the cursor comes (2026-12-31). The line itself
  stays empty until then.
- **No frame** is around the empty end after all of the text, nor around a stop inside another that has a frame or the cursor. An agent's picture has
  no frames, as agents see no stops.
- **`TAB` on a row that would change nothing** closes the popup and goes on to the next stop, in one press, while a call is
  filled in (the author, 2026-12-30). It makes no edit. Edits of the row's that come later, such as an added line, still go in. Any
  other row goes in as before, and `RET` always puts the row in. `TAB` in the popup runs
  `completion-popup-insert-or-next` for it.

### Step 3: templates, `M-RET` and `&` (2026-12-31)

- **Templates** are in the list of a server told of snippets.
- **Lines after an item's first** get the indentation of the line it goes in at, then what the server gave them, a tab as one level of the
  buffer's. A blank line with no stop gets none. A told server is told so (`insertTextMode` 2), and an item that says 1 goes in as it is.
  Past 256 KiB with the indentation, the lines go in as they are.
- **An empty stop alone on a blank line** gets its mode's indentation as the cursor comes to it, as a step to undo of its own, or as
  part of the insert's for the first stop. Until then the line is empty, so that no blanks are marked as trailing ones. Not in Markdown and YAML, whose `TAB` goes through several places, nor with
  `electric-indent-mode` off.
- **A block's body that comes with text to replace,** as clangd's `do` has it, goes one level in: a line that is all one stop's text, right
  after a line that ends in `{`, with no indentation from the server. Any other line, such as a label, `#if` or a closer, stays where the
  server put it. As with an empty stop, not in Markdown and YAML, nor with `electric-indent-mode` off.
- **`M-RET`** runs `completion-popup-insert-name`. Every item with more after its name has a name to go in alone, but a template has not and
  goes in whole. The protocol has no kind for a macro, so no list of kinds tells what is a call.
- **A row under the popup's items,** inside its frame as a float's keys are ([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md)), says
  `M-RET name only` while the selected item has such a name, with the key that runs the command. The row is there while an item in view
  has one, so that moving among them does not move the popup, and the popup is then at least 15 columns wide.
- **After a `&`** in C and C++, a function's name goes in alone if before the `&` is the start of the text, an opener, an operator, `,`, `;`, `=`
  or `return`. The qualifiers of the name may be between, as in `&ns::name`. A method keeps its call, as `&v.front()` is common. At
  most 256 bytes before the name are read.

### Step 4a: a call inside a call (2026-12-31)

- **A snippet put in at the stop the cursor is at** is filled in first, its arguments too, and then the one around it goes on. They are a
  stack, at most 4 deep; past that the name goes in alone. One put in anywhere else takes the place of them all.
- **`TAB` past the inner call's last argument** goes after its closer first, as with a call alone, so that one can type on there. The next
  `TAB` goes to the outer call's next argument (the author, 2026-12-31). A typed `)` does the same.
- **`S-TAB` at the inner call's first argument** goes to where that call starts, with nothing selected, as a key would then replace all of
  it. The next `S-TAB` is the outer call's.
- **Each ends by itself,** when the cursor or an edit leaves it, and those inside it with it. `C-g` ends them all.
- **Undoing the inner call** gives the word typed back to the argument around it, which goes on. Redoing it puts back its text, with no
  stops of its own.
- **The frame** is around the arguments not yet reached of every call in the stack.

### Step 4b: several cursors, and mirrors (2026-12-31)

- **With several cursors** the item goes in with its stops at each one that has the word before it (the author, 2026-12-31). Each has a
  copy, and a stop has a cursor at each of its places in all of them, so that one argument is typed in all copies at once. Its lines
  are indented as the line they go in at.
- **A cursor with another word before it** gets nothing and waits. It comes back where the copies end, by `TAB` or a typed closer, and
  with `C-g`. If the others go elsewhere, it does not.
- **The name goes in alone at all of them** where it does at one, as before a `(` or after a `&`, so that the copies stay alike.
- **A stop that a server gives more than once** has a cursor at each place. One that touches another place of its stop stays as text, as
  their cursors would meet. The end has one place, so there is one cursor after each copy. `C-g` leaves one in each.
- **A copy ends alone** when no cursor is in it or an edit cuts its stops, and a mirror that an edit cuts is dropped if its stop has another.
- **At most 16,000 places** in all copies, such as 1000 cursors in a call with 15 arguments, and at most 1000 cursors at a stop, as a window
  has. Past either, the name goes in alone. Measured at 1000 cursors: a key takes about 0.5 ms more than in plain text, and up to 2 ms at the bound; at 100, 0.03 and 0.14 ms.

### Step 5a: Rust and Go (2026-12-31)

rust-analyzer 1.96.0 and gopls 0.24.0 were each started once on made-up files, with the network closed, and are told of snippets now. What they send:

| | rust-analyzer | gopls |
|---|---|---|
| A call | `add(${1:price}, ${2:count})$0` | `Add(${1:price int}, ${2:count int})` |
| Before a `(`, or where a function is wanted | the name alone | the name alone |
| A call that gives nothing back | with a `;` as a statement, with a `,` as a match arm | nothing added |
| After a value | `match`, `if`, `let`, `Some(…)` and more | `for!`, `len!`, `print!` and more |

- **The `;` and the `,`** go in as the server sends them (the author, 2026-12-31).
- **An item after a value takes the value in:** after `cart.size.`, `match` puts in `match cart.size {…}`, and another of its edits takes `cart.size.`
  away. oso knows one by that edit: it takes away text that ends right before the item's own edit, and that one is not at a line's start.
- **With several cursors** such an item goes in only at the one the list is at (2026-12-31), as the server took the value from there. An
  item whose other edit is elsewhere, such as an added `use` line, goes in at every cursor with the word, and that line once. Either is one step to undo.
- **An exception to "`M-RET` puts in the name alone" (approved by the author, 2026-12-31):** such an item goes in
  whole by `M-RET` too, and before a `(`, as its name alone would lose the value. The row under the list does not offer the name for it.
  Off the first row its preview is drawn over the value. With stops to fill in it shows none, and a key other than `TAB`, `RET` and
  `M-RET` leaves the text as it was typed.
- **Its lines** are indented as the line the value starts in.

### Step 5b: Swift, Objective-C and PHP (2026-12-31)

The servers were again started on made-up files with the network closed: sourcekit-lsp (Xcode's), which hands Objective-C to its clangd, and phpantom_lsp 1.1.0.
Both are told of snippets now. What they send:

| | Swift | PHP |
|---|---|---|
| A call | `add(price: ${1:Int}, count: ${2:Int})` | `add(${1:\$price}, ${2:\$count})$0`, those that must be given |
| Before a `(` | the whole call, so oso puts in the name alone | the name alone |
| Where a function is wanted | `twice(x:)` | a call |
| A closure | `mapAll(${1:{ ${2:Int} in ${3:Int} \}})` | none seen |
| A block | `if`, `for`, `guard` and `switch`, as keywords | none |
| A method to write | with a body of `${1:code}`, not indented | with an empty body, and an attribute's line above it |

- **A closure** is a stop, and its parts are stops in it. Typing over it whole drops them.
- **A function of PHP's own** has its arguments too, `str_replace($search, $replace, $subject)`, but not in the first list that names it: from that one
  it goes in as `str_replace()` with the cursor after it.
- **Blade's templates** have PHP's server, so a call in `{{ }}` is filled in as in PHP. After the last argument the cursor is after the `)`, and the `}}` stays.
- **Objective-C** gets functions and templates as C does. A message goes in with all its parts, `addPrice:${1:(int)} count:${2:(int)}`.
  The first trial saw only its first word, probably because it asked before the server had read the file.

### Step 5c: Dart and Java (2026-12-31)

Dart's server 3.12.1 and jdtls 1.64.0 were started on made-up files with the network closed. Both are told of snippets now, and the author said
yes to the settings this needs (2026-12-31): [ADR 0343](0343-dart-and-flutter.md) and [ADR 0356](0356-java.md) have them. What they send:

| | Dart | Java |
|---|---|---|
| A call | `add(${1:price}, ${2:count})`, with the named arguments that must be given | `add(${1:price}, ${2:count})` |
| One argument | `only(${0:price})`, as the last stop | `twice(${1:x})` |
| Before a `(` | the name alone | the name alone |
| A call that gives nothing back | nothing added | with a `;` |
| Where a function is wanted | two rows that look alike, `twice(…)`: the first puts in the name, the second the call | not tried |
| A template | its lines indented for the place already, and marked so. `while` has two rows, the plain word first and then the template | its lines not indented |

- **Java's text to match by** is the whole snippet, so `co` would find `add` by its `count`. oso matches such an item by what is before its opener.
- **Java's templates** have a variable for the text selected, which gives nothing, as any variable does.

### Step 5d: Bash, XML, LaTeX, TOML, Dockerfiles and justfiles (2027-01-01)

The servers were started on made-up files with the network closed: bash-language-server 5.8.1, lemminx 0.31.0, texlab 5.26.0, taplo 0.10.0, docker-langserver 0.15.0
and just-lsp 0.13.1. Each sends snippets, so all six are told (the author chose to try them all, 2027-01-01). What they send:

| | What | To mind |
|---|---|---|
| XML | `<item kind="${1\|small,large\|}">$2</item>$0`: an element with the attributes it must have, attributes, comments, a new file's first lines | its range starts at the `<`, before the word |
| Bash | 86 templates, `if`, `if-else`, `for-range`, 14 of them with choices | no range; a word `if` and a template `if` are two rows; they come inside a string too |
| Dockerfile | `COPY ${1:source} ${2:dest}`, each instruction and some flags | the row reads `COPY source dest`; nothing comes once the word is typed whole; arguments after the cursor already stay there as well |
| justfile | `join(${1:a:string}, ${2:b:string}${3:, more:string...})`, each function | an argument that need not be given is a stop with its comma, and stays if one goes past it |
| TOML | `name = "$0"`, `level = ${0:"low"}`, from a schema alone | one row for a table has the same stop twice, so what is typed goes in at both |
| LaTeX | `begin{$1}\n\t$0\n\\end{$1}`, and `\[ \]` | no command brings its braces |

What oso does with it, besides what it did:

- **A name with a `-`** that is typed in part is replaced whole, where the server gives no range: `if-e` gives the template `if-else`, and not `if-if …`. A `-` ends a word, so only the `e` was.
- **With several cursors** what the item replaces before the word goes at each of them, if it is there, as the `<` of an element.
- **The name alone** ends before a `{`, a `[` or a quote too: `M-RET` puts in `\begin` and `CMD`. Before a `{` that is there, `\begin` goes in without its own.
- **What `C-M-i` puts in of several rows** ([ADR 0238](0238-corfu-s-order-preview-and-completion-at-point.md), the common prefix) ends where the word does, so that the list stays: `HEA` becomes
  `HEALTHCHECK`, and not with the blank that both rows have.

Each was then tried in oso itself, by the same rules. bash-language-server starts `man` and `shellcheck` of its own, as before. Not seen: how the two that run on Node end when oso is
gone without a word, as the sandbox hides oso's process from them.

### A `use` line that comes late, and a `;` that is there (the author, 2027-01-01)

Both were in this ADR's design and left out without a word. The author's rule is that no planned step is.

- **An item's edits besides its own that come once more was typed** are made all the same, as with arguments to fill in one types on at once. They are
  a step to undo of their own, the newest: in the insert's step they would be under what was typed since.
- **Only if** the insert was not undone, nothing is there to redo, the buffer is in front, and none of them touches what changed since, the item's text or a
  snippet being filled in. Otherwise none is made, and the echo area says so as before. So too past 64 commands, or 4096 places typed at, since they were asked for.
- **Cursors, arguments and an open list** stay as they were, and so does the row moved to in the list.
- **An item put in over an argument** while the first one's edits are waited for gets its own after them, unless another list
  comes before that: then its line is not made, and the echo area says so. Before, the ask for the second took the place of the first, whose
  line was lost. An answer is waited for at most 3 s, as before.
- **After `C-M-i`** put in the only match, its line never came: its edits were asked for before the server had the text with it, which is refused. Now after.
- **How often** a real server's line comes that late was not measured.
- **An item that ends with a `;`** goes in without it where one is right after the word, at each cursor by itself. rust-analyzer leaves its own out then; jdtls was
  not asked. Not `;;`, nor a person's own snippet, which goes in as it is written.

### Python stays without (the author, 2026-12-31)

ty 1.5.0 can send `len($0)`, with a setting. It does so for a function that takes nothing too, and where only the name is wanted, so the author chose the
name alone, as before.

### `TAB` with the list open over an argument (the author, 2026-12-31)

Amends step 2b's "`TAB` on a row that would change nothing", under which any other row went in.

- **What is typed stays, and `TAB` goes to the next argument,** unless the person moved in the list, with `C-n`, `C-p` or the wheel, back to
  the first row too. Then `TAB` puts the row in. A word typed on since counts as not moved. `RET` always puts the row in.
- **The price:** the first row takes `RET`, or `C-n` `C-p` `TAB`.
- **The edits besides its own** of a first row typed whole, such as a `use` line, are still made as `TAB` goes on.
- **The list's last row says what `TAB` does,** before `M-RET name only`: `TAB next`, and `TAB insert` once the person moved. It is there as long as an
  argument is filled in, so that moving does not change the list's size. Where both do not fit, `TAB`'s alone is there.
- **With nothing being filled in** `TAB` puts the row in, as before.
