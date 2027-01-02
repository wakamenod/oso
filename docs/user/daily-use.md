# Using oso daily

Install a release build of oso for daily work, and keep developing oso with `just dev` beside
it. The installed oso is a copy: rebuilding the repository does not change it while it runs.

A terminal in oso holds `oso dev`'s restarts until the restart handoff exists. So run agent
sessions and other long-lived programs in the installed oso, not in `oso dev`.

## Prerequisites

macOS or Linux. Windows is not supported yet; building oso there from source, pictures need the
view helper beside it, and what that leaves behind is in
[the security notes](../dev/security.md).

- The Rust toolchain from `rust-toolchain.toml`, `just`, and a C compiler for the syntax
  grammars (the Xcode Command Line Tools on macOS).
- Zig 0.17, the version `crates/oso-term/ghostty-vt.lock` names, on `PATH` (or set `ZIG` to it).
- `curl` and `minisign`.

Then, once, from the repository:

```sh
just ghostty-vt
```

It fetches the libghostty-vt release that the terminal is built on, and checks its signature and
sha256. The tarballs go to `~/.cache/oso/vendor` (or `$OSO_VENDOR_DIR`). Run it again when the
lock file changes.

## Install

On macOS, make the signing certificate first (below). Then:

```sh
just install
```

This builds the release binary, as `just release` does, with no dev features.

- On macOS it puts the binary in an app, `~/Applications/oso.app`, signs it with your
  certificate, and makes `~/.local/bin/oso` a link to the app's binary. `oso` in a shell and oso
  from the Dock are then the same program.
- On Linux it puts the binary at `~/.local/bin/oso`, and beside it `oso-view-helper`, the
  sandboxed process that decodes pictures (on x86_64 and aarch64).

Give another directory for `oso` as `just install DIR`, and on macOS another app as
`just install DIR APP` (`just install "" APP` keeps the directory). The new files are put
together under a temporary name and then renamed in, so an oso that is already running keeps
working, and the Dock keeps its item. The recipe prints where things went and the version and
commit, and says if the directory is not on `PATH`. It never edits your shell profile.

On macOS, native sessions can go on while you install. If a session's host runs from the app, the
install keeps that host's old file (under 1 MB) in `browser/kept/` in oso's state directory, so that
the new oso can attach the session after `M-x oso-restart`. A later install, or oso itself with the
browser, removes it once no session uses it. If the file cannot be kept, for example because the
state directory is on another volume than the app, the install stops before it replaces anything
and says so: quit oso, which ends its sessions, then install again. An oso signed ad hoc cannot
attach such a session, and the install says that too.

`M-x oso-restart` asks the new oso first whether it can attach each session. One it cannot is waited
for until it is idle, then ended, and the new oso resumes it; the others go on as they run. If it
has background work, which would end, the restart stays here and says so, and the next `M-x
oso-restart` asks you. `C-g` cancels the wait.

Terminals go over with their scrollback, up to 64 MiB in all with your unsaved text. Past that,
the terminals with the most go without their oldest lines, and the new oso says which in the echo
area and `*Messages*`.

### The signing certificate (macOS, once)

macOS remembers what you allow an app, such as access to your Documents folder, by the app's
signature. A certificate of your own keeps that signature the same from one install to the
next, so macOS does not ask again after each `just install`. Make it in Keychain Access:

1. Keychain Access › Certificate Assistant › Create a Certificate…. Name: `oso local signing`.
   Identity Type: Self-Signed Root. Certificate Type: Code Signing. Tick "Let me override
   defaults", and set the validity to 3650 days (the default 365 would make signing fail after a
   year). Keep the rest as it is, with the login keychain. Create.
2. Open Get Info on the certificate, then Trust › Code Signing: Always Trust. It asks for your
   password.
3. Check that `security find-identity -v -p codesigning` lists "oso local signing".
4. On the first `just install`, macOS asks whether codesign may use the key: answer
   "Always Allow".

Without the certificate, `just install` stops before building and points here. To sign with
another identity, set `OSO_SIGN_IDENTITY` to its name. `OSO_SIGN_IDENTITY=-` signs ad hoc, for
a machine where you do not want the certificate. macOS then asks again for what it asked
before, after each install.

### A Developer ID (macOS, optional)

If you are in the Apple Developer Program, you can sign with your Developer ID instead. Other
programs that check who signed an app can then tell oso apart, and the signature stays the same
on each Mac you sign on. Put your "Developer ID Application" identity in your shell profile,
not in the repository:

```sh
export OSO_SIGN_IDENTITY="Developer ID Application: …"   # or the certificate's SHA-1
```

After the first install signed this way, macOS asks once more for what it asked before. The
recipe says what kind of signature it made, but never prints the identity's name, which holds
your Team ID.

`just install-devid` does this in one command, with the browser: it signs with the one
"Developer ID Application" identity in your keychain, or with `OSO_SIGN_IDENTITY` if that is set,
and takes `DIR` and `APP` as `just install` does. It prints the identity's SHA-1 before it
builds. If the keychain has none or more than one, it stops and says so; set
`OSO_SIGN_IDENTITY` then.

Every install is signed with the hardened runtime and no entitlements, whatever identity signs
it, so a debugger cannot attach to an installed oso. Use a dev build for that.

### A build for other Macs (macOS, Developer ID)

`just dist` makes `target/dist/oso-VERSION-arm64.zip`: oso.app with the browser, signed with
your Developer ID, notarized by Apple and stapled, so that Gatekeeper opens it on another Mac,
and a password manager can trust it as a browser without your key on that Mac. It fetches the
newest CEF build that this oso serves from the builds list, and checks its size and SHA-256
against the list; it reads nothing of oso's state directory.
It needs, besides `OSO_SIGN_IDENTITY`, a notarytool keychain profile, made once with an App Store
Connect API key (Users and Access › Integrations › App Store Connect API, a Developer key):

```sh
xcrun notarytool store-credentials oso-notary --key AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER
export OSO_NOTARY_PROFILE=oso-notary   # in your shell profile, as OSO_SIGN_IDENTITY
```

It also needs `OSO_DIST_NUMBER`, the dist's build number (the N of the `dist-N` tag the Mac
mini builds from, which passes it itself): it becomes the app's `CFBundleVersion`, and a dist
install takes only a build whose number is above its own (ADR 0212).

The recipe builds only a commit: it stops if the tree has changes. It never signs ad hoc or
with `oso local signing`, and never touches your installed app. The bundle is about 400 MB,
so fetching CEF, uploading and notarizing take a while. If Apple refuses the build, the recipe
saves Apple's log in `target/dist` and says where. It prints the zip's SHA-256 and writes it
next to the zip.

Such a dist never installs a CEF build by itself, as it would need your key to sign it: the
daily check only reads the builds list and says in `*Messages*` when a newer oso build is
needed for a newer CEF.

The author's dists are built on a Mac of their own, by a user that alone holds the key, from
a tag the author signed: see [dist-build.md](../dev/dist-build.md).

On the other Mac, unzip it, move `oso.app` to `/Applications` or `~/Applications`, and link the
command if you want it in a shell:

```sh
ln -s /Applications/oso.app/Contents/MacOS/oso ~/.local/bin/oso
```

### A dist that updates itself

A dist looks once a day for a newer dist in the private repository the author publishes to
([dist-build.md](../dev/dist-build.md), step 6), and `dist-update-check` looks at once
(ADR 0212). Keep it in `~/Applications`, which you can write without admin rights.

One `dist-update-check` is enough: it says at once that it looks for a newer oso and a new CEF
build, says when it found a newer dist and downloads and verifies it, which can take minutes, and
ends with what came of it, the dist's answer last. Meanwhile the header of the window you are in
says how far it is, also while you type: `dist-31 ━━━━━─────── 42%` as it downloads, then
`dist-31 verifying 3/4`, and `installing 2/4` once you said `yes`. Asked again meanwhile, it starts
no second check and says how much is downloaded. The daily look shows a download there too, with no
message, and otherwise says only what it found. If it could not read
the index or fetch the dist, oso looks for the dist again after three hours, quietly, while it
runs. A dist that failed to download or to verify is tried once more, then at the next daily look.

It reads the repository with a read-only token you keep in your keychain. Make the token as
dist-build.md says, then add it once, in Terminal, with `OWNER/DISTS` the repository and the
path your `oso.app`'s:

```sh
security add-generic-password -s io.github.wakamenod.oso.dists -a OWNER/DISTS -T ~/Applications/oso.app -w
```

It asks for the token, so the token is never on the command line or in your shell's history.
`-T` lets oso, and no other program, read it without asking you. If macOS still asks when oso
reads it, allow oso's team once with the following, `TEAMID` being the Team ID that
`codesign -dv ~/Applications/oso.app` prints; it asks for your keychain's password:

```sh
security set-generic-password-partition-list -S apple-tool:,teamid:TEAMID -s io.github.wakamenod.oso.dists
```

When a newer dist is listed, oso fetches it, checks its size and SHA-256 against the index,
unpacks it, and checks that it is signed by the same team as the oso you run, notarized by
Apple, and the build the index names. `*Messages*` says so, and once you have typed nothing for
a few seconds oso asks `Install oso VERSION (dist-N, CEF …, SHA-256 …) and restart?`;
`dist-update-install` asks at once. On `yes` it checks the dist again, moves it to
`oso.app.new` beside your `oso.app`, checks it there, and restarts into it. It also says when
the token expires within 14 days, and when GitHub refuses it. `[browser] update = "off"` stops
the daily look, as it does for CEF.

The new dist is on trial until its browser has started once: if it ends before then, as by a
crash, the next start puts the oso before back and never installs that dist again. The oso
before stays in `oso.app.new`, and `browser-rollback` asks whether to roll back from
`oso dist-N` and, on `y`, restarts into it. If the new dist cannot even start, open
`~/Applications/oso.app.new`: the oso before, opened so while the new one is on trial, rolls
it back itself.

On macOS, a native session runs in a host from the oso that started it, unless `[sessions] host
= false`, and the next oso attaches it only while that oso's files are on disk. So when an install or a rollback
would remove an oso that a host still runs from, oso moves it into `browser/kept/` in its
state directory instead. It removes it at a later start or daily check, once no host runs from
it. Each start says in `*Messages*` what stays there, about 400 MB for each oso kept (`just install`
keeps only the host, under 1 MB).
`dist-install.sh` likewise refuses to replace a dist while a session's host runs from it.

### The self-built CEF for oso built from source

When the CDN has no CEF as new as the one oso's maintainers built, the dists carry theirs
(ADR 0266). An oso you build with `OSO_BROWSER=1 just install` or `just install-devid` can fetch
it too, from the same private repository, with the same token (ADR 0271). Without the token, it
keeps the CDN's builds.

Add the token once, after the install, in Terminal; it asks for the token without showing it:

```sh
packaging/macos/dist-install.sh token OWNER/DISTS
```

It stores the keychain item that a dist uses, for `~/Applications/oso.app`; give another app's
path after `OWNER/DISTS`. Run it again with a new token when the old one expires.

- **Signed with a Developer ID** (`just install-devid`): the daily check reads the token when
  the oso you built names a newer self-built CEF, fetches it, checks it against the line built
  into oso, and asks whether to install it. If macOS asks before oso reads the token, run the
  `set-generic-password-partition-list` command the script prints, once.
- **Signed otherwise:** the daily check does not read the token, so that macOS never asks at a
  moment you did not choose. `*Messages*` says that a newer self-built CEF is listed;
  `M-x browser-update-check` fetches it. When macOS asks, choose "Always Allow". With your local
  certificate that holds across rebuilds; with an ad-hoc signature, for that build only.

A self-built CEF is used for 30 days after it was built. After that, oso keeps the one you have
and says that a rebuild of oso from `main` brings its renewal. The next `just install` takes the
kept self-built CEF, checked against the line in your checkout. `M-x browser-update-check` says
which kind you run and its SHA-256.

## Run

```sh
oso                     # or: oso FILE...
oso src/main.rs:120:8   # opens it at line 120, character 8
```

Start it from a shell, or on macOS from the Dock, Spotlight or Finder, or with `open -a oso`.
To keep it in the Dock, start it once, then Control-click its Dock icon and choose Options ›
Keep in Dock. Starting the app while
it runs brings the running oso to the front. The app opens no file: open files with
`oso FILE` from a shell, or from inside oso. `oso --no-config` starts without your
configuration file.

- **Which oso:** `oso --version` prints `oso 0.1.0 (dist-3)`, or `(self-built)` or `(development)` for one that is no dist,
  then the program's file. An oso does not know the commit it was built from. `M-x oso-version` adds the browser's version.

- **Several files:** `oso a.rs b.rs` shows the first, and `C-x b` has the others, up to 64. A directory among them opens
  only as the first. A file named twice, also through a link, opens once, at the first place. The echo area shows only the
  last of several that could not be opened, and `C-h e` has them all.
- **At a line:** `oso FILE:120` and `oso FILE:120:8`, as compilers and searches print it. `oso +120 FILE` and
  `oso +120:8 FILE` do the same, as many programs write it. A file whose name really ends in `:120` opens
  as itself. If there is no such file with or without the `:120`, a new file of the whole name opens.
- **In a terminal of oso's, `oso FILE` opens the file in the oso that runs,** in the window beside the terminal, and the
  command returns at once. If you went elsewhere meanwhile, your keys stay where you are: the file opens unseen, and the
  echo area says so. Everywhere else it starts an oso of its own, as do `oso` with no file, `oso --no-config FILE`,
  a command run with `&`, and one inside `tmux`. After an update of oso, `oso FILE` can start a second oso until
  you restart the running one (`M-x oso-restart`), as the two are not the same program.

### Your shell's environment in the app

An app started from the Dock gets the bare environment macOS gives every app, not your shell's.
So when started as an app, oso runs your login shell once and takes its `PATH`, and the
variables the app lacks, as a shell start would see them. Your terminals, language servers and
git then find the same programs either way. It uses the shell your account names (`bash` if that is missing).

- `bash -l` reads `~/.bash_profile`, or `~/.bash_login` if that is missing, or else
  `~/.profile`. It does not read `~/.bashrc`, so a `PATH` set only there counts only when
  `~/.bash_profile` sources it.
- zsh: a login shell reads `~/.zprofile` and `~/.zshenv`, not `~/.zshrc`.

If the shell takes longer than 2 seconds or prints nothing usable, oso keeps the bare
environment and says so in `*Messages*`.

## Trust a project

oso opens any project restricted: none of its code runs. Worktree sessions and reviews run git
there, so they wait until you trust the project. A session itself runs in a restricted project
too, and Claude Code asks its own trust question.

Visit a file of the project, then run `M-x trust-project` and answer `y`. It works on the project
of the current buffer's file, or of a session's own buffer, a review, a git status, a graph, an
annotation, a pull request or the list of them, so run it from one of those, not from a plain
terminal or `*Spaces*`. In the review menu, `T` asks the same question while the project is not
trusted. Your `y` opens no review and runs no git: press `g` in the review or the status, or open
one, after it. The language servers of the project's open files may start.
A git worktree is trusted while its main repository is. `M-x untrust-project` takes it back.

## Editing keys as in Emacs

The editing keys are Emacs's, and `docs/dev/ui.md` lists them. Some that are easy to miss:

| Key | What it does |
| --- | --- |
| `M-u` / `M-l` / `M-c` | Upper case, lower case or capitalize the next word, and move past it. `C-u -` first changes the word before point and stays. |
| `C-x C-u` / `C-x C-l` | Upper or lower case the region. They run with no question; `C-z` undoes them. |
| `M-;` (`Cmd-;` on macOS) | Comment the region out, or back in if it is all commented. With no region, add a comment after the code, or go to the line's comment; `C-u M-;` kills it. |
| `C-x C-;` | Comment or uncomment the line, and move to the next. |
| `M-SPC` | Make the spaces and tabs around the cursor one space; again at once, none; and again, as they were. `C-u 3 M-SPC` leaves three. A negative count, as `C-u - M-SPC`, takes the line breaks too. |
| `M-\` | Delete the spaces and tabs around the cursor, or with `C-u` only those before it. |
| `C-x C-o` | On one of several blank lines, leave one; on a lone blank line, delete it; on another line, delete the blank lines after it. |
| `C-i` | `TAB`, as in Emacs: it indents, completes in a prompt, and folds where `TAB` folds. In a terminal it is a tab; on a web page it is the page's. |

Case follows Unicode, so `ß` becomes `SS`. Japanese has no case and does not change. With
several cursors, each changes its own word or region, and one `C-z` undoes all of them.

On macOS `M-SPC` is `Cmd-Space`, which macOS gives to Spotlight unless you turn that shortcut off in
System Settings, under Keyboard. Until then, use `M-x cycle-spacing`, or give the command a key of your own.
`M-x just-one-space` is its first step alone. A full-width space is text to all of these, so a Japanese
paragraph keeps the one it starts with, and what a fold hides stays.

Comments use the language's own markers: `//`, `#` or `%`, and in CSS, HTML, XML and Markdown `/* */`
or `<!-- -->` around each line. In a Vue file they are those of the part the line is in: the template, a script or a style. In a PHP file they are `//` in PHP and `<!-- -->` in the HTML around it, and a line with a `<?php` alone stays as it is. PHP inside `<!-- -->` still runs: only what it writes is hidden in the page. In a Blade template they are `{{-- --}}`, which never reaches the page and stops the PHP in it, and `//` in PHP; a line with `@php` or `@endphp` alone stays as it is. They go at the region's least indentation, with a space after.
A new comment after code goes one space after it. JSON and plain text have no comments, so `M-;`
says so and changes nothing.

In Ruby, `RET` at the end of a line that opens a block (`def f`, `if a`, `xs.each do |x|` and
their kin) adds the block's `end` on a line below and leaves the cursor on the indented line
between, as Vim's endwise does. It adds none where the block already has its `end`, after a
modifier such as `x if y`, on a line that closes itself (`if a then b end`, `def f = 1`), and
inside a string, comment or heredoc. `C-z` takes the `end` back with the line break. Turning
`electric-indent-mode` off turns it off too.

Brackets and quotes go in pairs, as with Emacs's `electric-pair-mode` or smartparens: typing `(`
gives `(|)` with the cursor between, typing `)` there steps over the closer, and `DEL` between an
empty pair deletes both. With a region shown, `(` or `"` wraps it. `'` pairs only in languages
whose strings or characters it quotes (not Rust, not Haskell, not OCaml, not prose), and `` ` `` in Markdown, Go,
JavaScript, TypeScript, Ruby, Haskell and shell scripts, and in commit, pull request and review messages,
a session's composer and a brief, which are read as Markdown. Nothing pairs before a letter or a digit, or a
quote inside a string. In OCaml, `*` typed between `(` and `)` makes a comment, `(* | *)`. Pairing is on by default; turn it off with:

```toml
[editing]
auto-pair = false
```

`M-x electric-pair-mode` turns it off and on until oso quits.

In an OCaml file, `C-c C-a` goes from `tide.ml` to its interface `tide.mli` in the same directory, and back.
If there is no such file, oso says so and makes none.

`windmove-swap-states-left`, `-right`, `-up` and `-down` swap the selected window with the one
in that direction, as in Emacs: each takes the other's place with its buffer, cursor and scroll,
and you stay on your buffer. They have no keys of their own, as `windmove-left` and the others
have none; bind them in your configuration:

```toml
[keys.global]
"S-s-h" = "windmove-swap-states-left"
"S-s-j" = "windmove-swap-states-down"
"S-s-k" = "windmove-swap-states-up"
"S-s-l" = "windmove-swap-states-right"
```

From a session's composer or its conversation, the whole session trades places, and you stay where you
were in it. The Spaces pane and a review's two panes are never swapped, and the browser area's windows
only with each other: oso says there is no window that way, as Emacs does at the frame's edge.

`C-c <left>` (`winner-undo`) undoes a change of the window layout, as Emacs's `winner-mode`
does: a split, `C-x 0`, `C-x 1`, a resize, or another buffer in a window. Each press goes one
layout further back, and says how far ("Winner undo (2 / 5)"). `C-c <right>` (`winner-redo`),
straight after, puts back the layout from before the undos. Windows come back with their
cursors, and a window whose buffer you killed since stays out. Each space keeps its own layouts,
and so do a zoom and a review's layout. Moving the cursor or selecting another window is no
change. The layouts are not kept over a quit or a restart. The keys work in a terminal too; to
send them to its program, type `C-q C-c <left>`.

A copy or kill from a file that may hold secrets (such as `.env` or a `.pem` key), from a terminal
while it asks for a password, or from text yanked from one, goes to the clipboard marked
concealed, which clipboard managers that honour the marker leave out of their history. 45
seconds later oso clears it from the clipboard, if nothing was copied since, and says "Cleared
the secret copy from the clipboard". Quitting or restarting oso clears it at once. `C-y` in oso
still yanks it from the kill ring.

Lines longer than the window go on past its right edge, unless the buffer wraps them (`C-x x t`).
A row cut there ends in a dim `›` over its last cell; with the cursor in that cell, its character
shows instead. In a window scrolled sideways (`C-x <`), a row whose text is all to the left starts
with `‹`, so it does not look like an empty line. The marks are only drawn: copying and search see
the text.

### Jumping by label

`M-j` reads a few characters and, half a second after the last, puts a label on each match in
view, in every window: type a label to go there. `M-g f` labels the start of each line instead,
and `M-j` in isearch the search's matches. `C-g` ends a jump with nothing moved.

At the labels, one of these keys before the label acts on that place, and you stay where you are:

| Whole line | Expression | What it does |
|---|---|---|
| `W` | `w` | copies it |
| `K` | `k` | kills it |
| `Y` | `y` | copies it and yanks it at the cursor |
| `T` | `t` | moves it to the cursor |

An expression is what `C-M-f` would pass from there: a word or a symbol, or a bracketed or quoted
group whole. From the middle of a word it is the rest of the word. Blanks before it are left
alone, and so are the spaces around what you kill. Where none starts on that line, nothing
changes and oso says `No expression there`. `SPC` sets the region from the cursor to the label,
going there, and `c` adds a cursor there.

`[jump]` in `config.toml` sets the labels' keys and the wait. The keys above cannot be labels:

```toml
[jump]
keys = "asdfghjl"  # the default
timeout = 0.5      # seconds, 0.1 to 5
```

### Which keys work here

`C-h b` lists the keys that work in the buffer you are in, in `*Help*` beside it: a section for
each keymap, the one that takes a key first at the top. Your own keys from `[keys.global]` have
their section above the global keys. A key a keymap above takes from one below is listed in
both, marked `(shadowed by …)` in the lower one, so a key of yours that a mode takes says so,
and a key you set to `false` shows as `undefined`. `C-h m` lists the mode's keys alone, each with
what its command does. `?` shows it in a review, a git status and the lists that had their own
key list, and `h` in Dired. `q` in `*Help*` closes it.

`C-h f` asks for a command's name and shows in `*Help*` what it does and which keys run it in
the buffer you are in, your own keys among them. `C-h w` says just the keys, at the bottom of
the window. `C-h a` asks for a word, a few words or a regular expression, and lists the
commands whose names match in `*Apropos*`, each with its keys and what it does; `C-h f` then
describes one.

### The mouse

A click on a window's text moves the cursor there. A drag selects the text from where you
pressed, as `C-SPC` there and a move would: the region shows, and `M-w` or `C-w` copies or
kills it. Nothing is copied by the drag itself. A drag past the window's edge stops at its last
row or column.

A drag in the gap between two windows moves their edge, a whole column or row at a time, as far
as each keeps its smallest; with `[ui] pane_cards = false`, a drag on the divider does. Over such
a gap or divider the pointer turns into a resize arrow, and keeps it while you drag. Only that
edge moves, and no window is selected. The edges of the side window and of the browser area to
the tree's do not move this way; `C-x }` and `C-x {` resize those.

A float that shows a buffer, such as the browser's page list, the calendar, the usage view or
the side questions, takes the mouse as a window does: a click or a drag in it acts there and
keeps it open, and the wheel over it scrolls it. A click outside it closes it, and then acts
where you clicked. The completion popup and a language server's description at point stay
open for a click over them too.

### Reading a float's text

In a float that shows text to read, a test's results, side questions or the usage view, the cursor
moves and the text can be used as in a window: `C-n`, `C-p`, `M-<`, `C-v` and the other motions,
`C-SPC` and `C-x C-x`, `M-w` to copy, `C-s` and `C-r`, `M-s l`, `M-g g` and the avy jumps. `SPC` and
`DEL` scroll. Your own keys for these commands work there too.

`C-g` ends a search, then hides the region, then closes the float; `q` closes it at once. `C-x o` and
the `windmove-` commands close it and go to the other window. Any other key does nothing there, and
the echo area says that `q` closes the float. `M-x` opens over it, and what you name there runs only if
it is one of these commands. Text that comes while you read leaves the cursor and the region where
they are; with the cursor at the end, the float follows what comes.

## Saving

`C-x C-s` adds a final newline if the file lacks one. It can also delete trailing spaces and tabs,
as `[save]` in `config.toml` says:

```toml
[save]
trim-whitespace = "all"   # every line, and the blank lines at the end
# trim-whitespace = true  # only the lines edited since the file was read or saved
# trim-whitespace = false # nothing (the default)
```

`true` leaves the lines you did not touch alone, so a diff of someone else's file holds only
your changes. `"all"` cleans the whole buffer on every save, as Emacs's `whitespace-cleanup`
before a save does. Either way, whitespace before a cursor on its own line stays, so you can save
and type on. In a Markdown file, two or more spaces after text stay, as they are a line break
there. One `C-z` after a save puts back what the cleanup deleted. `M-x delete-trailing-whitespace`
cleans the buffer, or the region, once, whatever the setting. A save leaves a CSV or TSV file's blanks alone, as they belong
to its fields.

`C-x s` goes through every file with unsaved edits and asks about each, such as
`Save src/app.rs? (1 of 3)`:

| Key | Does |
|---|---|
| `y` | Saves it, and asks about the next |
| `n` | Leaves it, and asks about the next |
| `!` | Saves it and all that are left |
| `.` | Saves it, and asks no more |
| `q` / `C-g` | Stops; what was saved stays saved |

`C-u C-x s` saves them all without asking, as `!` does. If a save found that a file changed on
disk, both leave it for a question of its own, `Save over src/app.rs?`, so nothing goes over
another program's changes unseen. In the end the echo area says what happened, such as `Saved 2
files, 1 left unsaved`. `C-x s` cleans whitespace and adds the final newline as `C-x C-s` does, but
it does not reindent and does not have a language server format the file, which the settings below
do for `C-x C-s` only. A buffer with no file, such as `*scratch*`, is not asked about.

oso indents a file as it is written. How deep a level is, and whether it is spaces or tabs, comes from
the first of these that says:

1. the `.editorconfig` files that apply to the file;
2. the file's own text, as it is read from the disk. It counts only if the lines then fit clearly
   better than without it, so a file that fits either way, a new one or a mixed one may not say;
3. `[modes.<mode>]` in `config.toml`, as you like new files to be;
4. the mode's usual width.

`M-x describe-indentation` says which it was. So a file you wrote at 2 columns stays at 2 after you
set 4 for its mode. A file that may hold secrets is not read for this, nor are Go, Dart and
Markdown files. To turn a file to another width, say it and
then move the lines: `M-x set-indentation` asks for 1 to 32 spaces a level, `tab`, or `auto` for the list
above, and `C-x h C-M-\` reindents the file. Its prompt shows what is in force; `RET` alone leaves it.
What you set goes over the whole list for this buffer, until you close it or restart oso.

In a YAML file, as a `docker-compose.yml` indented by 4, the width is that of the lines under its keys. `RET`
after a key goes that far in, and `TAB` takes the line through the places it could stand at, those of the
lines around it among them. A save moves no line of it. Where a language server formats YAML, it is
asked for this width too: for 4 in such a file, where it was asked for 2.

To go by your settings alone:

```toml
[indent]
from-text = false

[modes.c]
indent-size = 4
# indent-style = "tab"
```

A save can also reindent, by the same rules as `TAB` and `C-M-\`:

```toml
[save]
indent = true      # only the lines edited since the file was read or saved
# indent = "all"   # every line, as C-x h C-M-\ does
# indent = false   # nothing (the default)
```

It works in the modes `TAB` reindents in (Rust, TOML, CSS, SCSS, Terraform, GraphQL, LaTeX, Perl, JSON, HTML, XML, JavaScript, TypeScript,
Go, Ruby, C, C++, C#, Dart, Swift, Java, Kotlin, Groovy, Objective-C, Vue, PHP, Blade, SQL and shell scripts), never in Markdown, YAML or plain text. Lines inside a string
or a heredoc stay as they are, and so does a blank line with the cursor on it. In a PHP file the HTML around the PHP stays too, and a
LaTeX package or class (`.sty`, `.cls`) stays whole. It reindents first,
then cleans whitespace, and one `C-z` puts back both (in a file past 256 KB, where the cleanup
waits, an edit made while it waits keeps them apart). An `.editorconfig`'s `indent_style` and
`indent_size` apply. `C-x C-w` reindents by the mode the buffer had before it. In a file past
about 6 MB, only its first part is reindented, as `C-M-\` can reindent no more at once; the save
goes on either way.

The save says how many lines it moved, as `Wrote src/main.c (312 lines reindented)`. A file that
may hold secrets gets no number, as agents may read `*Messages*`.

In a trusted project, a save can first have the file's language server format it. Dart files are
formatted this way unless you say otherwise:

```toml
[save]
format = ["dart"]           # the default
# format = ["dart", "go"]   # any mode whose server formats
# format = []               # nothing
```

The save waits at most a second for the server, and you can type on meanwhile. The file is written
whatever comes: if it could not be formatted, the echo area says why, such as `Saved, not
formatted: syntax errors`. `C-g` writes it at once as it is, and so does an edit made while it
waits, which is written with the rest. A formatted buffer is not reindented as well; the cleanup
and the final newline follow, and one `C-z` puts back all three. A buffer that may hold secrets,
and `C-x C-w` to a new name, are not formatted. A file an agent saves through oso is written as the
agent left it, and shows `waits: format` until your next `C-x C-s` there.

## Files in Shift_JIS and EUC-JP

oso finds out from a file's bytes that it is in Shift_JIS or EUC-JP, opens it as text, and says so in the header, as `Shift_JIS CRLF`. Such a file is read-only, as oso cannot save these encodings yet.

`C-x RET r` reads the file in another encoding, where oso took it for the wrong one: `utf-8`, `shift_jis` or `euc-jp`. `undecided` lets oso find out again. The choice holds until the buffer is killed. An EUC-JP file without any hiragana or
katakana looks the same as a Korean one, so it shows as `\xNN` until you choose `euc-jp` there.

## Switch projects

`C-c p p` lists the projects oso knows: those of your spaces, sessions and open buffers, then
those of the files you visited last, then those under the directories you name in
`config.toml`. `RET` opens the project's root in dired. `C-c p f` finds a file in the current
project, as `C-x p f` does.

```toml
[projects]
search-path = ["~/src"]   # where to look for projects
search-depth = 2          # how deep below each: 2 finds ~/src/work/app
```

## Search a project and keep the results

`M-s r` searches the files of the project as you type. `M-s o` in its prompt closes it and lists what it
found in a buffer, `*search: NAME*`, in this window:

```text
3 lines in 2 files for "old_name" in oso

src/app.rs
   42  let old_name = open(path);
  107  old_name.close();

src/loader.rs
    9  use crate::old_name;
```

| Key | Does |
|---|---|
| `n` / `p` | Goes to the next line, or the one before |
| `M-n` / `M-p` | Goes to the next file, or the one before |
| `RET` | Goes to the line's place |
| `C-o` | Shows the place in another window, and stays in the list |
| `g` | Searches again |
| `q` | Hides the list |
| `C-c C-p`, `C-x C-q` or `e` | Lets you edit the lines |

While you edit, only the text of the found lines takes typing. A changed line has a coloured
background. Nothing changes in a file until you apply the changes.

| Key while editing | Does |
|---|---|
| `C-c C-c`, `C-x C-s` or `C-c C-e` | Applies the changes |
| `C-c C-r` | Gives back the changed lines in the region, or the one at the cursor |
| `C-c C-u` | Gives back every changed line |
| `C-c C-k` | Gives back every changed line and ends the editing |
| `C-x C-q` | Ends the editing if no line was changed |
| `M-n` / `M-p` | Goes to the next file, or the one before |

Some lines cannot be edited: one too long to show whole, one of a file that may hold secrets or is not
UTF-8 text, and one with a carriage return inside. A new search does not take the place of a list with
changes; `C-x k` and quitting ask first.

`C-c C-c` opens the files that are not open, without showing them, and changes their buffers. Then it
saves them. `C-z` in a buffer takes back all of its changes at once; save it again after that. What the
save itself added or cleaned is a step of its own, which the first `C-z` takes back.

The save is the usual one: it adds a missing line break at the end of a file, and cleans the ends of lines
if `[save]` says so. So it can touch lines you did not change in the list. A file is not saved if it had
unsaved changes before, if you edited it meanwhile, if it is gone, or if it changed on disk. The list says
so beside its path, its buffer keeps the change, and you save it yourself.

If a file changed since the search, oso looks for the line again. It changes the line only if it finds it,
with the lines before and after it, in exactly one place. A line it cannot find so is refused, and so is
one of a file that is gone, read-only, or a link to a file outside the directory searched. If some lines
are refused, oso asks before it changes the others. The list then marks each changed line with `✓` and
each refused one with `!` and the reason. A refused line keeps what you typed, so you can apply it again.

`C-c C-z` in the list takes back everything its last `C-c C-c` changed, in all the files, and saves them
again. A file that you or an agent edited since stays as it is, and the list says so; undo that edit and
press `C-c C-z` again. Only the last apply that changed something is taken back. It works until you list anew, with `g` for example, or close the files' buffers. A
redo in a file brings its change back.

One change takes at most 200 files. `C-g` stops it while the files are opening.

A file you have open with unsaved edits is searched as you see it, not as it is on disk. A file that
may hold secrets shows the numbers of its lines and no text. At most 10,000 lines are listed, and the
first line says so if not everything was searched. A project has one list: the next `M-s o` there takes
its place. `M-s o` works in the prompt even if you bound `M-s` to a menu; that menu does not open
while the prompt is open.

`M-s o` in the prompt of `M-s l` does the same for the lines of one file. If you typed nothing, it lists
every line that is not empty. The list works like a project's, and your changes go to the buffer you
listed. If the file had unsaved changes before, it is changed but not saved, and oso says so. A buffer
with no file has no such list, nor has a file that may hold secrets.

`M-s o` also works in the list that `M-?` opens, and in the ones for several definitions or
implementations. What you typed there decides which places are listed. A place outside the project, such as
one in a library, is listed too, but a change to it is refused. `g` does not work in this list: use `M-?`
again.

The diagnostics (`M-g d`) and the errors of a run (`C-c c l`) can be listed with `M-s o` too. Each line has
its messages under it, in their colour, and you edit the line and not the message. So you can mend several
errors in one buffer and apply them all with `C-c C-c`. The messages stay until you list them again: `g` lists
the diagnostics the servers report now, and for a run's errors, run again and press `C-c c l`.

## SQL files

`.sql`, `.ddl`, `.dml`, `.pgsql`, `.psql` and `.mysql` files open in SQL mode. Say in `config.toml` which
SQL your files hold, by default and by directory:

```toml
[sql]
dialect = "postgres"      # or mysql, mariadb, sqlite

[sql.projects]
"~/src/app" = "sqlite"    # the longest directory that holds the file wins
```

`.pgsql` and `.psql` files are always `postgres`, and `.mysql` files `mysql`. `M-x sql-set-dialect` says
it for one buffer. The header shows it, as `SQL[postgres]`. With none said, oso assumes none.

The colours are the same in every dialect, and so are `M-g i`'s list of the file's tables, views,
indexes, functions, triggers and types, and `C-M-a` and `C-M-e`, which go by them. The code in
`$$ … $$` is coloured as code. Fenced code and Org blocks named `sql`, `sqlite`, `postgres`, `mysql`
and the like are coloured too.

`TAB` and `C-M-\` put a query's clauses (`FROM`, `WHERE` and the like) at the statement's column and
what follows them one level in, and `RET` puts `FROM` in its place as you leave its line.

## CSV and TSV files

`.csv`, `.tsv` and `.tab` files open in CSV mode: the first row, which names the columns, is bold, numbers have a colour, and
the separators and quotes are faint. Nothing of this changes the file.

oso finds out from the first rows whether a comma, a semicolon, a tab or a bar parts the fields. The header says it where it is no
comma, as `CSV[semicolon]`, and says `CSV[no separator]` where the rows do not agree on one; the text then shows as it is. Two commands say it by
hand, for the buffer you are in:

- `M-x csv-set-separator` takes `comma`, `semicolon`, `tab`, `bar` or `none`.
- `M-x csv-toggle-header` says that the first row does not name the columns, or that it does again.

The columns are lined up on the screen, with numbers at the right and a line between two columns. The file has none of that: it stays as it is, and search and copying go by
its text. `C-c C-c` shows the text as it is written, and lined up again. Where long lines wrap (`C-x x t`), it shows as written.

The row with the names stays at the top as you scroll down.

A column is at most 40 cells wide, and a longer field ends in `…` there. `RET` shows all of it, over several lines in the same column, and cuts it again; so does leaving it. It also opens as you type in it, and as a search finds something in the part that is
hidden. In a field that is not cut, `RET` breaks the line as elsewhere, and `C-j` does in any field.

`TAB` and `S-TAB` go to the next field and the one before, over the rows' ends. The header says which column the cursor is in, as `売上 (5/6)`.
`C-c M-w` copies the column's values, a line each, without its name and the quotes around them (files of up to 4 MiB).

`C-c '` opens the value of the field at the cursor in a buffer of its own, such as `*Field: sales.csv note (3)*`, without the quotes around it. There `RET` breaks a line and a comma is a comma. `C-c '` writes the
value back and returns to the table, `C-x C-s` writes it back and stays, and `C-c C-k` drops it. oso puts the quotes that the value needs around it. Save the table's file to have it on disk.

`C-c ^` lists the rows sorted by the column at the cursor, and `C-c /` asks for words and lists the rows that have them. The list is a read-only buffer, `*Table: sales.csv*`, in the table's place. The file keeps its order. An arrow
at the column's name shows the way the rows go, and the line numbers at the left are the file's. In the list:

| Key | Does |
|---|---|
| `s` | Sorts by the column at the cursor; again, the other way round; a third time, as the file has them |
| `/` | Leaves out more rows; with no words, all are back |
| `RET` | Goes to this row in the table |
| `o` | Opens a long field |
| `g` | Reads the table again, once it changed |
| `q` | Goes back to where you were in the table |

Sort by one column and then by another, and rows that are equal in the second keep the order of the first. Numbers go by amount, `file2` comes before `file10`, and empty fields come last. Kanji go by their code, not by their reading.

| Words | Rows that |
|---|---|
| `tea green` | have both, in any column |
| `!tea` | do not have it |
| `"green tea"` | have it with the blank |
| `shop:kobe` | have it in the column `shop` |
| `shop=Kobe` | have just that there |
| `sales>10000` | have a larger amount there (`<`, `>=` and `<=` too) |
| `#3>10000` | the same, for the third column |

It lists files of up to 64 MiB and sorts up to 4 million rows; past that, filter first. `C-g` stops it.

Where tabs part the fields, `M-i` types one, as in a new row of a TSV. A `"` at a field's start brings the one that closes it, and typed again there steps over it.

## Language servers

In a trusted project, visiting a file starts its language server for the project, if it is
installed: rust-analyzer (found on `PATH` or in `~/.cargo/bin`), gopls (or in `~/go/bin`),
typescript-language-server for a TypeScript before 7 (the project's in `node_modules`, or the
one on `PATH`) or `tsc --lsp` for TypeScript 7 or a project with none (the project's, or the one
on `PATH`, unless that one is before 7, when typescript-language-server on `PATH` runs instead; Vue files are below),
texlab, sourcekit-lsp for Swift and Objective-C, taplo, marksman, ruby-lsp, clangd for C and C++, and bash-language-server
for shell scripts but zsh's, ty and ruff for Python, the Dart SDK's own server, jdtls for Java, kotlin-lsp for Kotlin, haskell-language-server for Haskell, `ocamllsp` for OCaml, `phpantom_lsp` for PHP and Blade and `lemminx` for XML (all below). One that is not installed is said once. ruby-lsp writes `.ruby-lsp/` into the project and
installs its own gems there with Bundler, which can reach rubygems.org. bash-language-server
runs ShellCheck and shfmt when they are on `PATH`, and oso says once a project which one is not
installed. clangd reads the project's `compile_commands.json` (CMake writes one with
`-DCMAKE_EXPORT_COMPILE_COMMANDS=ON`), at the root or in `build/`, or its `compile_flags.txt`;
without one it guesses the flags, which oso says once a project. The header says `lsp` after
the project's name: dim while it starts,
`lsp 34%` while it indexes, `lsp!` if it stopped after crashing three times. `*LSP*` says what
the servers did. `M-x lsp-restart` starts the buffer's server again, `M-x lsp-shutdown` stops it
until `M-x lsp-start`, and untrusting the project stops it. In a buffer a server follows,
`M-.` goes to the definition at point, `M-,` goes back, and `C-M-,` forward again; each window
keeps its own history. The two keys go back and forward in every other buffer too, after any jump such as one to an error of a run, but not in a terminal. Once
there is no place to go back to, `M-,` shows the previous buffer there. To have it always do that, bind it to `previous-buffer` in `[keys.global]`. Where the definition is an interface's method with no body, a Go interface's, a Rust
trait's, a Swift protocol's, or an abstract one, `M-.` goes on to its implementation. If there are several, a
list opens with them first, then the method itself. Implementations in test files and in generated files do
not count, and stand last in the list. `C-u M-.` goes to the method itself. So does `M-.` if only tests implement it, if the
server takes more than 2 seconds, or if the interface is outside the project, such as the standard library's. With several definitions, and for `M-?`, the references, a list opens,
each row `path:line: text` with a preview of its place; `RET` goes there. `M-x
lsp-find-implementation` goes to the implementation of what is at point, a library's too, such as the types that
implement a trait, or lists several the same way; it has no key, and a server that finds no
implementations says so. A place a jump goes to, here or from a review, a list, a register or
`M-g g`, shows in the middle of the window if it was out of view or in another buffer; one
already in view stays where it is. An agent can look at
the list you have open, its rows and the preview's lines, but never opens one itself. A file outside any
project that they lead to, such as the standard library's, joins the server until its buffer is
killed. `C-M-i` completes the word before point in a popup under it, as Corfu does, and so does
typing three letters of a word and pausing, or one of the server's characters such as `.`. `C-M-i`
first puts in what all the items start with, or the only item whole with no popup. Typing
narrows it, the items that start with what you typed first, `C-n` and `C-p` move (from the last
back to the first), `TAB` and `RET` insert the selected item, the first until you move, and
`C-g` closes it. Off the first row, the word shows as the selected item would make it, with
nothing changed yet; any other key puts that item in first and then does its work, so typing
goes on after it, and `C-g` leaves the word as you typed it. A click on a row puts that item in,
the wheel over the popup scrolls its rows, and a click or a wheel turn elsewhere puts the shown
item in first, as another key does. No popup opens when the only item is the word you typed, so
`RET` after it breaks the line. An item that needs a `use` line adds it as it goes in, or a moment later if the
server is slow, while you type on (then a step of its own to undo); when that
line is out of view, the echo area says which it is. In C, C++, Objective-C, Rust, Go, Swift, PHP, Blade, Dart and Java, a function goes in with its
parentheses and the names of its arguments (in Swift their labels and types), the first selected: type over it, `TAB` goes to the
next and `S-TAB` back, and after the last one `TAB` goes past the `)`, as typing `)` does. `C-g`, or
moving out of the call, ends that, and a name you did not type over stays as text. A thin frame is
around each argument you have not come to yet. A function you complete in an argument brings its own
arguments: `TAB` goes through those, then past its `)`, then on to the next one of the call around it. With the popup open over an argument,
`TAB` leaves what you typed and goes on to the next one, and `RET` puts the row in. Once you moved in the list with `C-n` or `C-p`, `TAB` puts the row in too. The list's last row says which `TAB` does. With several cursors, each that has the same word before it
gets the call, and you type an argument in all of them at once; the other cursors come back at the
end. Before a `(` that is there already, only the name goes in. In Objective-C a message goes in with all its parts, and `TAB` goes through what stands after each colon. `M-RET` puts in only the name of any row, and the
list's last row says so; after a `&` that takes a function's address, the name goes in alone by
itself. The list has templates too, such as `for` and `while`: their lines are indented to where
they go. In Rust and Go some rows stand after a value, such as `match` after `cart.size.`: they take the value in, as `match cart.size { }`, and
with several cursors they go in only at the one the list is at. `M-RET` puts such a row in whole, as the name alone would lose the value. In Rust and Java a call that gives nothing back brings its `;`, unless one is there. Where the server adds a `;` or a `,` after the call, `TAB` goes past that too, and a typed `)` stops before it. `snippets = false` under `[lsp.servers.clangd]` turns it off; `snippets = true` under
another server's name tries it there.

More is filled in this way where a server offers it. In XML an element comes with the attributes it must have, and the values an attribute can have open in the list.
Bash has templates such as `if-else` and `for-range`, a Dockerfile its instructions with their arguments, a justfile its functions. In TOML a key
comes with its `=`, if the file has a schema, and in LaTeX `\begin` with its `\end`. An argument of a justfile's function that you need not give is selected with its comma: `DEL` takes it out.

**Your own snippets** are files in `~/.config/oso/snippets/`, one for each. `snippets/rust/tfn` with this text gives Rust the word `tfn`:

```
#[test]
fn ${1:name}() {
    $0
}
```

- **The folder names the language,** as `config.toml` does. A file in `snippets/` itself is for every language. The file's name is the word: letters, digits, `_` and `-`.
- **The places to fill in** are `${1:name}`, `${2:other}` and so on, and `$0` is where you end up. The same number again takes the same text. `${1|public,private|}` offers a list: `TAB` keeps the first one,
  `C-n` and `TAB` takes the next and goes on. A `$` of the text itself is written `\$`.
- **They come first in the list,** marked `snippet mine`. `TAB`, `S-TAB` and several cursors work as in a completed call.
- **With no language server** the list opens with them alone after three letters, but in Markdown, Org and plain text only when you press `C-M-i`.
- **A head** says more, above a line `---`: `description = "A test"` stands in the row, `modes = ["go", "c"]` adds languages, and `word = "->"` is what you type where the
  file's name cannot be it.
- **`M-x new-snippet`** reads a word and opens the file for it, in the language of the buffer at hand, with the selected text in it, if you selected any. Put in the
  places to fill in and save: `C-x C-s` makes the folder too, if it is not there. If the snippet is there already, its file opens as it is.
- **A file you add, change or remove** counts a moment later. What is wrong with one is said in `*Messages*`, with its line, and the others still work.

The items you put in before come first, after your own snippets,
those you put in last and most often leading, one history for each major mode, as
corfu-history does; an exact match of what you typed still leads. oso keeps the history across
restarts in `completion/completion-history` in its state directory, the labels only, never from
a buffer that may hold secrets, and `M-x completion-history-clear` empties it.
`C-c C-r` lists the server's code actions for the region, or for point, such as a fix for the
error there or a refactoring, the one the server prefers selected; `RET` applies the one picked
to the buffers it changes, each as one step to undo, and the echo area says what changed. One the
server disabled is faded, with its reason. `C-g` stops the wait for the list. An action that changes a file no buffer holds asks
first, `apply to N files, M not open?`; `y` opens them, unshown and unsaved, and applies it. An
action that runs a command of the server's applies what the server then changes.
`C-c t i` (`lsp-inlay-hints-mode`) shows inlay hints, and hides them again: the types of variables
and the names of parameters, in quiet italics inside the line where the server gives them; letters
your font has no italic for, such as Japanese, stay upright. They are not in the file: motion,
search and copying go by the text alone, and a line that holds a cursor shows none. It changes every
buffer; `C-u C-c t i` changes only this one. They are off when oso starts, unless `config.toml` says
otherwise (below).
`M-x lsp-rename` renames what is at point, as Eglot's `eglot-rename`: the prompt names the old
name, which `M-n` gives, and `*lsp-rename*` then shows every line the rename changes, in every
file, as it is and as it would be. `y` applies it, each buffer's edits one step to undo, opening
the files no buffer holds unshown; nothing is saved, and `C-x s` saves. `n`, `q` or `C-g` leaves
everything as it was, and `C-g` while the server works stops it. It has no key, as `C-c` and a
letter are yours to bind.

For a `.swift`, `.m` or `.mm` file, and a `.h` that oso opens in Objective-C mode as its first lines have an
`#import`, a `@class` or the like, the server is Xcode's `sourcekit-lsp`, or that of a toolchain earlier on `PATH`. A
Swift package needs no settings: the server builds it in the background, under `.build/`, which runs
the package's own code, so trust only what you would build. It also takes the settings a trusted
project keeps for it in `.sourcekit-lsp/` and `.bsp/`, without asking again; to have it pass them
over, set `bypassWorkspaceTrust = false` under `[lsp.servers.sourcekit-lsp.options]`. In Objective-C it shows no
errors while it has no compile flags for the file. It reads no
`.xcodeproj` or `.xcworkspace`: such a project needs a `buildServer.json`, and oso says once a
project that there is none. `M-x swift-bind-xcode` makes one: install `xcode-build-server` first, build
the project once in Xcode, then run the command and choose the scheme (`M-RET` takes a name as you typed
it). The file holds this computer's paths, so you may want git to ignore it. The command asks Xcode for
the project's settings, which may use the network, and `C-g` stops it. oso tells it of each file you save, and of
each open file that another program changes, so it builds that module again; errors in your other
open files go at your next key there. After a new file made outside oso, use `M-x lsp-restart`.

For a Python file, the server is `ty`: the project's own `.venv/bin/ty`, then the one on `PATH`, then
`~/.local/bin/ty`, where `uv tool install ty` puts it. It finds the project's packages in `.venv` at
the project's root. A worktree with no `.venv` uses its main repository's packages, when you trust
that repository too; `*LSP*` says so. The `VIRTUAL_ENV` of the shell oso was started in is not used.
After you make or change an environment, use `M-x lsp-restart`. Trust only a project whose `.venv` you
would run: its `ty` runs, and its settings can have `ty` run `uv`, which can fetch and build packages.
For another server, such as basedpyright, which then replaces `ty`:

```toml
[lsp.servers.basedpyright]
modes = ["python"]
command = ["basedpyright-langserver", "--stdio"]
```

`ruff` runs beside it, to lint and format, if it is installed: the project's own `.venv/bin/ruff`, the
one on `PATH`, or `~/.local/bin/ruff`, where `uv tool install ruff` puts it. A worktree does not use
its main repository's. If there is none, only `*LSP*` says so. The errors and warnings of both show
together, and `C-c C-r` lists the actions of both: ruff's fix for what is at point, one that turns the
rule off for the line, and ones that fix the whole file or sort its imports. The list opens once both
answered, or a second after the first that has some. `M-x lsp-format-buffer` formats with ruff, and a
save does too once `"python"` is in `[save] format`. The header's `lsp` shows the worse of the two,
and `lsp-restart`, `lsp-shutdown` and `lsp-start` act on both. ruff takes up its settings, in
`ruff.toml` or `pyproject.toml`, when you save them in oso, or when another program changes one that is
open here; after any other change use `M-x lsp-restart`. An error in the syntax shows twice, once from
each. To have no ruff:

```toml
[lsp.servers.ruff]
enabled = false
```

For a Java file, the server is Eclipse's `jdtls`, the one on `PATH`; oso installs neither it nor a Java, and
it needs a Java of version 25 or later to run, whatever your project uses. It is not started on Windows.
Before you trust a Java project, know this:

- **Opening a Java file in a trusted project runs its build.** The server imports the project, which runs
  its Gradle build scripts and downloads what a Gradle or Maven build asks for. Trust only what you would
  build yourself. In a restricted project nothing starts.
- **`M-x java-reload-project` runs the build again,** each time you use it. Use it after you save a
  `build.gradle` or a `pom.xml`, from that file or any other of the project. A save alone imports nothing: the
  echo area then names the command, once until you use it or the server starts again.
- **It takes a gigabyte of memory or more** for each project, and each worktree is one. The server's own
  heap is 2 GB at most. A Gradle project has a Gradle daemon besides, which ends after 10 idle minutes.
- **Once a day at most it asks `services.gradle.org`** which versions of Gradle there are, in a project with no
  Gradle too.
- **Jars in `lib/` are not used** in a project with no build file: each name from them shows an error, such
  as `priv cannot be resolved`. The server would send a hash of each jar to a public site to look up its
  source. If you accept that, this brings them back:

  ```toml
  [lsp.servers.jdtls.options.project]
  referencedLibraries = ["lib/**/*.jar"]
  ```

`M-.` on a name from a library, such as `ArrayList`, opens that class read-only, from its source or, where
there is none, decompiled. `M-,` goes back. `M-.`, `M-?` and `C-c C-d` work in it too, and `M-?` lists where
your project uses the name, not where libraries do. Agents cannot read these buffers.

In a project with no build file, a server started from a new, unsaved file may say that each `package` "does
not match the expected package". Save the file, then `M-x lsp-restart` puts that right.

For a very large project, give it more memory, here 4 GB at most:

```toml
[lsp.servers.jdtls]
command = ["jdtls", "--jvm-arg=-Xms256m", "--jvm-arg=-Xmx4G", "--jvm-arg=-Djava.import.generatesMetadataFilesAtProjectRoot=false"]
```

Keep the last word: without it the server writes `.project`, `.classpath` and `.settings` into the project.
`JAVA_HOME` is not passed on; `env = ["JAVA_HOME"]` in the same table passes it. To import nothing, set
`enabled = false` in `[lsp.servers.jdtls.options.import.gradle]` and in the same table for `maven`: the
project's files then show errors in their syntax only. The server's own data is in `jdtls/` in oso's state
directory, and oso removes that of a project that is gone the next time a Java server starts. When you
rename a class, its file keeps its name, which the echo area says.

For a Kotlin file, the server is JetBrains' `kotlin-lsp`, the one on `PATH`; oso does not install it.
`brew install --cask kotlin-lsp` does. It is about 370 MB to download and is in Alpha. It runs on a
Java of its own, but the builds took the one installed on the system when oso was tried with it.
Before you trust a Kotlin project, know this:

- **Opening the first Kotlin file in a trusted project runs its build, once.** The server imports the project,
  which runs its Gradle or Maven build and downloads what that asks for. Trust only what you would build
  yourself. In a restricted project nothing starts.
- **Later only `M-x kotlin-reload-project` runs it,** each time you use it. Use it after you save a build file,
  from that file or any other of the project. A save or a new start imports nothing: after a save the echo area
  names the command, once until you use it or the server starts again. If the first import fails, as with no
  network, use it too. `*LSP*` shows what the build wrote.
- **It takes 1 to 2.5 GB of memory** for each project, and each worktree is one. A Gradle project has a Gradle
  daemon besides, of about 1 GB, which can stay for 3 hours after its last build.
- **One oso at a time** has the server for a project. A second one says so in `*LSP*`, and keeps the colours and
  the indentation.
- **Its index** is in your cache folder, 130 to 185 MB for each small project, and stays there when the project
  is gone.
- **Renaming a class or function that Java code uses** is refused, and formatting always indents by 4.

`M-.` on a name from a library, such as `listOf`, opens its class read-only, in Kotlin or in Java. It is the
library's source, or, where the server has none yet, its declarations without the bodies. `M-,` goes back.
`C-c C-d` works in it too. In a Kotlin one `M-.` goes on to others, and `M-?` on a class's name lists where your
project uses it; on a function's it finds nothing. Agents cannot read these buffers.

`JAVA_HOME` is not passed on; `env = ["JAVA_HOME"]` in `[lsp.servers.kotlin-lsp]` passes it, for a build that
needs an older Java. Builds of the server are reported to stop working some weeks after their release: `*LSP*`
then shows what it says as it ends, and `brew upgrade` gets a new one. oso was tried with it on macOS.

A literate Haskell file (`.lhs`) has Haskell's colours, outline and keys in its code: on lines that start with `>`, and
between `\begin{code}` and `\end{code}`. The text around it is plain. `RET` on a line with a `>` starts another with a
`>`; to go back to text, delete it. `TAB`, `DEL` and `M-;` count from behind the `>`.

Terraform's files (`.tf`), OpenTofu's (`.tofu`) and others in HCL (`.hcl`, as Packer's) have colours for blocks, labels, arguments, functions, strings
and the code in them, and `M-g i` lists the outer blocks with their labels. `M-;` writes `#`. `TAB` and `RET` indent by two columns. A `.tfvars` file is in the same mode but has no colours, as it may
hold secrets. A `.tfstate` file is plain text, for the same reason.

GraphQL's files (`.graphql`, `.graphqls`, `.gql`) have colours for types, fields, arguments, variables (`$x`), directives (`@x`) and values, in schemas and in
queries, and `M-g i` lists the definitions. `M-;` writes `#`. `TAB` and `RET` indent by two columns. oso has no server for them.
GraphQL in a JavaScript or TypeScript file, or in a Vue file's script, has its colours too: in `` gql`…` `` and `` graphql`…` ``, in `` gql(`…`) ``, and after a comment `/* GraphQL */`.

C#'s files (`.cs`, `.csx`) have colours, and `M-g i` lists the namespaces, types and members. `M-;` writes `//`. Every branch of an `#if` has colours, but only the first one's
definitions are in the list.
`TAB` and `RET` indent C# by four columns, as .NET's own formatter does. A line that goes on with a statement keeps its distance from the statement's first line, and the lines of strings and directives stay as they are.
A `{` typed on a line of its own goes under its statement at once. Its server is off until you turn it on, see [Language servers](#language-servers).

Perl's files (`.pl`, `.pm`, `.psgi`, a `cpanfile`, and a script whose first line runs `perl`) have colours for code, strings, patterns, heredocs and POD, and `M-g i` lists the
packages, the `sub`s and POD's headings. `M-;` writes `#`. A `.t` file is Perl only if its text says so, and a `.pl` file with a line that starts with `:-` is Prolog's and stays plain. oso runs no
Perl, so it guesses what a `/` is where only running the code would tell; a wrong guess ends with the line, or at the next `sub`. oso has no server for it.
`TAB` and `RET` indent Perl by four columns. A line that goes on with a statement keeps its distance from the statement's first line, and the lines of heredocs, quoted texts and POD stay as they are,
as does a comment at the line's start. So does a table that a program wrote, whose lines stand further out than the bracket around them.

A LaTeX file (`.tex`, `.sty`, `.cls`, `.ltx`) has colours for commands, environments, math, comments, and text as it stands, as in `verbatim` and `\verb|…|`.
`M-g i` lists the parts, chapters and sections by their titles. `M-;` writes `%`. A formula being typed colours its own paragraph at most.

`TAB` and `RET` indent what stands in an environment by two columns; text outside environments and in `document` stays where it is. An environment whose first line stands
below its `\begin` with no blanks before it keeps its lines that way; a comment does not count as the first line. Formulas over several lines, text as it stands and what
stands in braces over several lines stay as you wrote them. A line that stands deeper than its environment's first one stays as much deeper, so `TAB` does not pull back a line that stands too
deep: take its blanks away yourself.

With `indent = "all"` under `[save]`, the first save of a file that somebody else wrote can move many lines; the next one moves none. `indent = true` reindents only the lines you
edited, and an `.editorconfig` with the file's own `indent_size` leaves more of them in place. A save never moves the lines of a `.sty` or a `.cls` file; `TAB` and `RET` indent there too.
oso learns the environments of text as it stands that a file defines itself, as by `\lstnewenvironment`, up to 32 in a file. It reads those past that as ordinary text, so a save may move their lines.
In a long file, `TAB` knows those defined in the first 64 KB, as in a preamble; a save knows them all.

A `.scss` file has colours for its selectors, properties, variables (`$x`), mixins, functions and `#{…}`, and `M-g i` lists the mixins, the
functions and the rules of the two outer levels. `M-;` writes `//`. `TAB` and `RET` indent by two columns; a value over several lines
goes one level in from its first. A `;` that is missing spoils the colours and the indentation of the statement after it. `.sass` and `.less` files stay plain.
A `<style lang="scss">` in a Vue file has the same colours, comments and indentation.

A `.env` file (`.env`, `.env.local` and the like, and `*.env`) has colours for its names, values and comments, `M-;` and pairs of quotes. oso
takes it to hold secrets: no agent, server or log gets its text, and the colours are made as it is drawn and kept nowhere. A value is
one colour, whatever is in it. A value in quotes over several lines has its colour on the first line alone; the next are read as any others.

A `.cabal` file and a `cabal.project` have a small mode of their own: colours, `M-g i` for the sections, and `M-;` to
comment out the line you are on, as Cabal has no comment after a value. No server reads them.

So have dune's files (`dune`, `dune-project`, `dune-workspace` and `*.dune`): colours, `M-g i` for the stanzas, and `RET` and `TAB` indent as
`dune format` writes, by one column, whatever your settings say. A `dune` file written in OCaml's syntax gets wrong colours.

And so have opam's files (`opam`, `*.opam`, and `*.opam.template` and `*.opam.locked`): `M-g i` lists the fields and the
sections such as `url`, `M-;` writes `#`, and `RET` and `TAB` indent by two columns.

An OCaml lexer (`.mll`) and parser (`.mly`), for ocamllex and for menhir or ocamlyacc, have both languages' colours: that of
the file, and OCaml's in the braces, where `$1` and `$startpos` have one of their own. `M-g i` lists the rules, and a lexer's
named patterns. `RET` keeps the column of the line above and `TAB` goes to the next tab stop; oso does not indent these files. No server reads them.

For a Haskell file, the server is `haskell-language-server`, by the `haskell-language-server-wrapper` on
`PATH`; oso does not install it. It needs `ghc`, and `cabal` or `stack`, on `PATH` too, and a build of the
server for the very GHC your project uses. If none fits, the echo area shows what the server says, and it does
nothing more. Before you trust a Haskell project, know this:

- **Opening a Haskell file in a trusted project runs its code.** The server runs the project's build with Cabal or
  Stack, any program its `hie.yaml` names, and the Template Haskell in its files. That may download packages and,
  with Stack, a compiler. Trust only what you would build yourself. In a restricted project nothing starts.
- **It takes about 1.3 GB of memory** for a project, however small, and each worktree is one. While it loaded a
  bigger one, it and the programs it ran took 5.5 GB for a moment.
- **It checks the files you open,** not the whole project.
- **Its caches** are in `hie-bios` and `ghcide` in `~/.cache`, or in `XDG_CACHE_HOME`, and stay there when the project is gone.
- **`M-.` stays in the project:** it does not open a library's code.
- **A `.hsc` file** gets no server.

Its style hints, from `hlint`, are among the errors and warnings. To turn them off:

```toml
[lsp.servers.haskell-language-server.options.plugin.hlint]
globalOn = false
```

With Stack's own defaults the server asks the network for a list of compilers even when the right one is
installed. `system-ghc: true` and `install-ghc: false` in your own Stack configuration make it use yours.
oso was tried with version 2.15.0.0 and GHC 9.12.4 on macOS.

For an OCaml file, the server is `ocamllsp`: the one of the project's own switch, `_opam/bin/ocamllsp`, or else the one on
`PATH`. oso does not install it: `opam install ocaml-lsp-server ocamlformat` in the project's switch does. Each switch needs
its own, as a server is for one version of the compiler. Before you trust an OCaml project, know this:

- **Its own switch runs.** The server starts with `_opam/bin` first in its `PATH`, so the `dune` and `ocamlformat` there run
  too. A switch that is a link, as `opam switch link` makes, is not used, nor is one that others can change; `*LSP*` says why.
- **Opening a file runs the project's compile-time programs** (ppx), as a build left them in `_build`.
- **The server does not build.** Until the first `dune build` it marks the project's other modules as unbound. After a build it
  sees what changed at your next edit.
- **`.ocamlinit` and scripts** with no `.ml` in their name get no server.
- **A worktree** has a switch only if you make one there. Without one it gets the server on `PATH`. In one that lies in `.claude/worktrees` of its
  repository, build with `dune build --root .`: a plain `dune build` goes to the main repository and fails, though the server advises it.

If the server answers nothing any more, a compile-time program may be hanging: put the code right, then `M-x lsp-restart`.
`M-x lsp-format-buffer` needs a `.ocamlformat` in the project. If that asks for another version of `ocamlformat` than you have, the
server says so, but for a large file it says nothing, and oso gives up after 30 seconds.

The server takes its settings only from a message that oso does not send, so `options` under `[lsp.servers.ocamllsp]` change
nothing. oso was tried with version 1.28.1, OCaml 5.5.2 and dune 3.25.0 on macOS.

For an SQL file, the server is `sql-language-server`, the one on `PATH`, then `~/.local/bin`'s, never
one from the project. It is the program from
[basmilius/language-server-sql](https://github.com/basmilius/language-server-sql); an older program of
the same name does not work here, and `*LSP*` then shows what it says as it ends. oso does not install
it. It is source-available, not open source, and has no build for Macs with Intel processors. It
completes and finds the tables your project's `.sql` files create, reports errors in the buffer's
dialect, so set that first (see [SQL files](#sql-files)), and formats with `M-x lsp-format-buffer`. It
never connects to a database. Formatting keeps your keywords as you wrote them; for upper case:

```toml
[lsp.servers.sql-language-server.options.format]
keywordCase = "upper"
```

For a Dockerfile, the server is `docker-langserver`, the one on `PATH`, never one from the project. oso does
not install it: `npm install -g dockerfile-language-server-nodejs` does. oso asks no server for completions in
a `FROM`, as a server may look the image up on the network, which sends its name out. `C-M-i` there says so.

For a Justfile, the server is `just-lsp`, the one on `PATH`, then Cargo's (`cargo install just-lsp` puts it
in `~/.cargo/bin`), never one from the project. oso does not install it. `C-c C-r` lists the file's
recipes. Picking one asks `Run recipe build in justfile? It runs this project's code`, and `y` runs it in
the justfile's directory with the `just` on `PATH`. Its output streams into `*Async Shell Command*`, as an
`M-&`'s does (see [Shell commands](#shell-commands)). `just` reads the file as last saved, and the question
says so when the buffer has changes. Run these in a terminal instead: a recipe with a parameter that must be
given, one marked `[confirm]`, and one that asks for something as it runs. Taking the project's trust back
ends a recipe that runs. `M-x lsp-format-buffer` formats with `just`.

For Terraform's files, the server is `terraform-ls`, the one on `PATH`, never one from the project. oso does not
install it. oso never sends it a `.tfvars` file, but it may read those of the project by itself.

oso starts `terraform-ls` without `terraform`, so it knows only the providers it brings itself. On Windows, where oso cannot keep `terraform`
from it, it does not start. Nor does it start through a version manager's shim, as mise's and asdf's, which may hand it a `terraform`: name the
program itself by `command = ["/path/to/terraform-ls", "serve"]` (`mise which terraform-ls` and `asdf which terraform-ls` say where it is).
`runs_terraform = true` gives it `terraform`, and with it the exact providers of your project:

```toml
[lsp.servers.terraform-ls]
runs_terraform = true
```

Then, as soon as you open a file of a trusted project:

- `terraform` contacts the project's remote backend with your credentials and reads the state, which may hold secrets.
- The provider programs in the project's `.terraform/` are started.
- A mistake in a `.tfvars` file puts that line, with its value, into `*LSP*`. Agents cannot read that buffer, but it is on your screen.

A `terraform` that you name in the server's own `options` does the same. oso itself never runs `plan`, `apply`, `destroy`, `import` or `init`.

For C#'s files, the server is `roslyn-language-server`, the one on `PATH`, then that in `~/.dotnet/tools`, where
`dotnet tool install --global roslyn-language-server --prerelease` puts it, never one from the project. oso does not install it. It needs .NET 10 or later.

**It is off until you turn it on** in your own `config.toml`. Where it is installed, oso says so once. It starts as soon as you save this:

```toml
[lsp.servers.roslyn-language-server]
enabled = true
```

Know this first:

- **In a project you trust, it runs the project's build steps** as soon as you open a file. A step may start any program.
- **It stored the Mac's and the disk's serial number** in a file in the home when oso was tried with it, with its telemetry turned off, as oso turns it off too.
- **It looked up an address on the network at each start,** also with its telemetry turned off. We found no setting that stops either.
- **oso keeps it from fetching packages.** Run `dotnet restore` or a build yourself: until then names from packages are unknown.

`enabled = false` stops it at once, and oso says nothing more of it. If you only take the line away, a server that runs goes on until `M-x lsp-restart`.
Your own `command` and `options` win, as for every server: a `command` without `--telemetryLevel off` leaves its telemetry on, and
`options = { dotnet_enable_automatic_restore = true }` lets it fetch packages by itself, from the addresses that the project names.

For a `.dart` file, the server is the `dart` of the first SDK found: the one `[flutter] sdk` names;
the project's fvm one, by the link `.fvm/flutter_sdk` that `fvm use` makes, in the package's
directory or above it, or in the main repository for a worktree; the one `flutter` or `dart` on
`PATH` is in; and fvm's default. The fvm link must lead under fvm's `versions` directory
(`~/fvm/versions`, or in `$FVM_CACHE_PATH`), which only you can change; for an SDK kept elsewhere,
set `[flutter] sdk`. A project with an `.fvmrc` and no link says to run `fvm use` in a terminal,
and uses the next SDK found until you do. oso never runs fvm or downloads an SDK: with a new one,
run its `flutter` once in a terminal, then `M-x lsp-restart`.

```toml
[flutter]
sdk = "~/flutter"                  # the SDK's directory; unset, oso looks for one
device = "iPhone 16"               # the device, by id or name, where you chose none
env = ["HTTPS_PROXY"]              # more variables of oso's that Flutter's tool gets
reload-on-save = false             # a save reloads no app; true if not set
```

Once you visit a file of a Dart or Flutter package, in a project you trust, `C-c f` opens the Flutter
menu. Until then the key is unbound, and the commands are not in `M-x`.

| Key | Does | Command |
|---|---|---|
| `f` | run the app | `flutter-run` |
| `r`, `R` | reload its code, or restart it | `flutter-hot-reload`, `flutter-hot-restart` |
| `k` | end it | `flutter-quit` |
| `l` | show its log | `flutter-show-log` |
| `s` | turn reload on save off, or on again | `flutter-toggle-reload-on-save` |
| `d` | choose the device | `flutter-select-device` |
| `g` | get the packages | `flutter-pub-get` |

`flutter-pub-get` runs `flutter pub get` in the package's directory, which reaches the network. The echo
area says how it ended. What it wrote is in `*flutter pub get: PACKAGE*`, which shows by itself only when
it fails, and which agents cannot read. `C-u C-c f g` ends one that takes too long.

`M-x flutter-select-device` chooses the device a Flutter package runs on. The prompt lists the
devices, then the emulators that are not running, and says which device is kept now; an emulator you
choose is started, and becomes the device once it is up. On macOS it lists your iOS simulators by name;
one that is off is turned on beside the code, as by `device-open` below, with no window of Apple's.
Your Android emulators too are listed by their names and start there, with no window of their own.
oso asks the SDK's own `flutter daemon`,
only in a project you trust, and stops it after 10 minutes with no question; an Android emulator that
was started stays on. The choice is kept over restarts, for the package in every worktree of the
repository, in `flutter/projects` in oso's state directory. `M-x flutter-forget` forgets it, and
`C-u M-x flutter-forget` forgets every package's.

`M-x flutter-run` runs the app of the file's package, the nearest directory with a `pubspec.yaml`, on
the device kept for it, else on `[flutter] device`, else on the simulator or emulator that is on in oso, else on the
only one there is. With several, or when that one is not there, it asks for the device and runs on what
you choose. If your device is a simulator or an emulator that is off, oso turns it on beside the code first; `C-g` ends
the wait, and the app does not run. Only in a project you trust.

- What the tool and the app write goes to `*flutter: PACKAGE*`, its last 8 MiB, never on disk. `M-x
  flutter-show-log` shows it in another window. It also shows by itself, without taking the cursor,
  when the app does not start or fails, when a reload fails, and at the app's first error since its
  start or the last reload. By itself it never takes the place of what you type in. Errors are in the
  error colour.
- In the log, `r` reloads the app and `R` restarts it; `n` and `p` go by the lines that name a place
  such as `package:app/main.dart:34:12`, `RET` opens it, if it is in the project or the Flutter SDK, and
  `M-,` comes back; `q` closes the window, not the app.
- `M-x flutter-hot-reload` and `M-x flutter-hot-restart` do so from the project's other buffers. They
  take the files on disk, so save first. The echo area says how long it took.
- Your save of a `.dart` file of the app's package reloads the app by itself, if it runs in debug mode.
  Several files saved at once are one reload. A save during the first build, or during a reload, is one
  more after it. If reloads go on failing, only the first of them shows the log. `C-c f s` turns this off
  in every project, until oso ends or you change `reload-on-save` in `config.toml`.
- A file changed on disk, as by an agent's own tools, reloads nothing by itself. But each reload takes
  every changed file of the app, so your next save there runs what the agent wrote too. If you want to read
  that first, turn it off. An agent's save through oso reloads nothing either: the modeline says `waits:
  reload` until you save that file or the app reloads.
- The headers of the project's Dart files say how the app does: `flutter: building`, `flutter: iPhone
  16`, `flutter: reload failed`.
- `M-x flutter-quit` ends the app: it is asked to stop, and what still runs 5 seconds later is ended.
  A build under way is ended at once.
- One app runs for a project, or a worktree, and at most 4 in all. `C-x k` on its log asks before it
  ends the app. `C-x C-c` and `oso-restart` name the apps that run, and end them.
- `C-u C-c f f` asks for more arguments first, such as `--flavor dev -t lib/main_dev.dart`.
  They are kept for the package as the device is, and later runs take them too; the echo area then
  says `with kept arguments`. `C-u` shows them again, to change or to empty. Quotes keep a blank in one
  argument, and no shell reads them. Those that give a value, with `--dart-define`, `--web-define` or
  `--web-header`, or into which you yanked a secret, are not written to disk and last until oso quits.
- Agents can read the log, but never run, reload or end an app through oso. They cannot read it once
  a run there was given such an argument, or a `--dart-define-from-file` with a name such as `.env`:
  the log's header then says `private`, until you kill the log. oso does not look for secrets in what
  the app prints, nor in a file of values with another name.
- Not on Windows yet.

For Groovy, `build.gradle` among it, oso has no server built in: those tried missed errors or showed false ones.
If you have one, name it in `config.toml`; it starts in a project you trust. Read first what it does there, as
some run the project's build:

```toml
[lsp.servers.my-groovy]
modes = ["groovy"]
command = ["/opt/groovy-lsp/bin/groovy-lsp"]
```

A `build.gradle.kts` is Kotlin, and `kotlin-lsp` serves it (above).

A server can be changed in `config.toml`:

```toml
[lsp]
start = "manual"                   # only lsp-start starts one

[lsp.servers.rust-analyzer]
command = ["/opt/rust-analyzer/bin/rust-analyzer"]

[lsp.servers.rust-analyzer.options]
check.command = "clippy"

[lsp.inlay-hints]
show = true                        # false, and C-c t i shows them
modes = ["rust", "go"]             # every mode if left out
```

### An iOS simulator beside the code (macOS)

`M-x device-open` shows a simulator in the other window, in a black frame, and the cursor stays in the
code. It lists the simulators that Xcode has, those that are on first. One that is off is turned on,
which takes most of a minute the first time; no window of Apple's opens. In a Flutter package, the
package's own simulator comes first. With one window, the frame is
split: to the right if it has 80 columns or more, else below.

It is a still picture, about two seconds behind: a new one comes 2 seconds after the last, while a
window shows the device and oso has the focus, and after `flutter-hot-reload` and `flutter-hot-restart`.
While the window is selected, its header says the picture's time.

Where the picture is live, the mouse touches the device: a click is a tap, a drag is a drag, and the
wheel is a finger that drags under the pointer. While you hold the button, a faint circle shows where the
finger is. A click on the black frame only selects the window.
`live · no touch` in the header means that the simulator does not take touches from oso.

`device-open` lists your Android emulators too, if you have an SDK with the emulator. oso starts one that is off without
a window of its own, and shows it live. The mouse touches it, and the keys below work but for `f`. Turned with `o`, an app lies on its side unless auto-rotate is on in the device: switch that on
there, in its quick settings, or click the small round button that Android shows in a corner after a turn, which turns the app. oso takes the SDK that `ANDROID_HOME` or `ANDROID_SDK_ROOT` names, or the one in `~/Library/Android/sdk`, or yours:

```toml
[device]
android-sdk = "~/android-sdk"
```

An emulator that was started elsewhere often cannot be shown: close it there and open it here.

`z` folds an emulator of a Pixel Fold, a Pixel 9 Pro Fold or the like, and the header says `closed` or `half open`. Its image must be one with
Google APIs or Google Play. Other foldables stay open: their Android follows a fold only in an emulator with a
window of its own. As the device closes, Android may show its lock screen: drag up to go on.

| Key | Does | Command |
|---|---|---|
| `g` | take a new picture now | `device-refresh` |
| `h` | go to the home screen | `device-home` |
| `b` | go back, on an Android emulator | `device-back` |
| `t` | show the apps used last, on an Android emulator | `device-recents` |
| `l` | press the lock button: the screen goes off, or dims, or comes on again | `device-lock` |
| `o` | turn it on its side, or upright again | `device-rotate` |
| `z` | close a Pixel Fold's emulator, or open it; `C-u z` sets it half open | `device-fold` |
| `s` | save a picture as a new PNG file, without the frame | `device-save-picture` |
| `f` | put letters on what can be pressed, and tap by them; not on an Android emulator | `device-hints` |
| `a` | lend the device to an agent, after a question, or end the loan | `device-lend` |
| `i`, `RET` | give the device your keys | `device-hand-over` |
| `C-g` | take them back | `device-take-back` |
| `M-v` | paste into the device | `device-paste` |
| `k` | shut the device down, after a question | `device-shutdown` |
| `q` | close the window; the device stays on | `quit-window` |

`f` searches the device's screen for buttons, fields and the like, which takes about a second, or
up to four the first time in an app, while the header says `looking`. Then each has a letter or more at its
corner, and typing them taps it.

- A text field gets your keys too, as after `i`: `f`, its letters, and then type. `C-g` takes them back.
- You need not wait for the letters: what you type meanwhile counts. If it names one thing, that is tapped at
  once, and what follows goes into it if it is a field. That can press something you have not seen yet.
- `DEL` takes the last letter back. `C-g`, `ESC`, a click and any key that is no letter end it, and such a key
  does nothing else.
- `It moved: nothing was tapped` means that the thing is no longer where its letters were: press `f` again.
- What the app does not mark as something to press gets no letter; the mouse still reaches it.

After `i` or `RET`, what you type goes to the device, and the name in the header and a ring around the
device are orange. oso cannot tell whether a field is for a password.

- oso keeps `C-x`, `C-c`, `C-g`, `C-q`, `C-u`, `C-h`, `M-x`, `M-v`, the zoom keys and those with Super.
  `C-q` sends the next key to the device, whichever it is.
- Your input method is off there, and a character with no key of its own, such as `あ`, is not typed.
  Copy it and use `M-v`.
- `M-v` pastes the newest kill, or what another app copied later, at most 1 MiB of text. The device may ask
  first: click the button there that allows the paste. A copied secret goes there too, and stays on the device's
  pasteboard. On an Android emulator any app in front can read it there, unasked, and a field may take less of a
  long text; oso pastes at most 100,000 bytes there, as Android may drop a longer text and paste an older one.
- If the device's keyboard still underlines what you typed, a click on another field may not hold: look where
  the cursor is before you type a password.
- What you type goes to no list of recent keys, keyboard macro or log.

- While a device you see turns on, `C-g` stops waiting. The device goes on turning on; `g` looks again.
- oso asks before it shuts down a device it turned on: when you kill its buffer, and once for all of
  them when you leave oso, also those you left on before. `n` leaves them on. An exit you told to
  wait, with `w`, asks nothing and leaves them on. A device that was on already stays on, and
  nothing is asked. `oso-restart` keeps the buffer and asks nothing.
- When the device is turned off elsewhere or removed, the picture goes and the window says so, within
  about ten seconds.
- An agent of a session in oso can ask you for a simulator or an Android emulator, with its tool `device_ask`, to check an app it builds.
  Claude Code or opencode does not ask before it, as oso asks you itself; a rule of your own that asks or refuses wins.
  The question waits until you go to it with `C-c C-j`. `y` shows the device and lends it to look, `A` to act as well, and
  turns it on first if it is off; `C-g` then stops waiting and ends the loan. If the session is in another space, the device
  shows there beside it, and the agent acts on it once you go there. `d`
  chooses another one and asks again, and `C-g` at the question puts it off. After `n` that session cannot ask again until you
  lend it a device yourself or oso restarts. The agent installs its app from its
  own shell. After the loan the device stays on: `k` in its window shuts it down.
- Otherwise agents cannot see the device or run these commands through oso. `a` lends the device to one agent, and the header
  says `lent` until you press `a` again, the device goes off, its buffer is killed, the agent leaves or oso restarts.
  `*Device log*` lists the asks, the loans, each look and each act. An agent has one device at a time.
- An agent looks at the device you lent it with its tool `device_look`: at the picture, and at the names of what is on
  the screen, never the value of a field as text. It may look while you type there too, and can then see a password's
  last character, which iOS shows for a moment. Lend an agent a simulator of its own, where you are signed in to
  nothing private.
- Answer `A` instead of `y` to let the agent act too: the header says `lent to act`. With its tool `device_act` it taps,
  types into fields, password fields too, scrolls and presses Home, as you, and oso does not ask before each act. It
  acts only while a window shows the device, and a frame with the word `agent` shows where. While you use the device it
  waits. Your touch ends its scroll or its typing.
- On an Android emulator an agent sees the picture, and after `A` it presses Home, Back and Recents and scrolls. It cannot tap or
  type there through oso. One that is on takes about 5 GB of memory, and the question says so.
- An agent that runs commands on this Mac can do more on an Android emulator without a loan: Android's own tool `adb` lets it look,
  tap, type and install apps, on every emulator that is on. oso cannot prevent that and does not tell you. Do not sign in to anything
  private on an emulator while such an agent works.
- To type, oso changes the device to its English keyboard, and back afterwards. If you take over meanwhile, the English
  one stays: tap the globe key to change it.

Vue files (`.vue`) are read by TypeScript's own server, from TypeScript 7.1 on. The project needs the package
`@vue/content-mapper`, named in its `tsconfig.json`:

```json
"contentMappers": [{ "package": "@vue/content-mapper", "extensions": [".vue"] }]
```

The package's program runs in Node, so `node` must be on `PATH`. If TypeScript is older or `node` is missing, oso
says so once and the file gets no server. If the package is not named there, the file opens but the server says nothing
about it. The server does not format Vue files. A rename changes the script, the template and the other components that
use the name, but misses a template's short forms, `<Child :count />` and `{{ { count } }}`; the server marks those as
errors at once.

In a trusted project, `tsconfig.json` can name a program that runs, even when you open only a TypeScript file. This
turns it off, and the server's help in Vue files with it:

```toml
[lsp.servers.typescript]
options = { runExternalCode = false }
```

For PHP and Blade templates the server is `phpantom_lsp`, the one on `PATH`, then Cargo's (`cargo install phpantom_lsp --locked` puts it there).
It needs neither PHP nor Composer. **In a project you trust, opening a PHP file or a Blade template can run the project's own tools:** it
starts PHPStan by itself, seconds after a file is opened, and a formatter such as Pint when you ask it to format. Its
release 1.1.0 does not ask first. To turn them off, say so in `.phpantom.toml` at the project's root, or for every
project in `~/.config/phpantom_lsp/.phpantom.toml`:

```toml
[phpstan]
command = ""

[phpcs]
command = ""

[formatting]
pint = ""
php-cs-fixer = ""
phpcbf = ""
```

A project's own file wins over yours, and may name another program as a tool's command. `enabled = false` under
`[lsp.servers.phpantom_lsp]` in oso's configuration is the sure way: no server for PHP at all.

In a Blade template the server helps in the PHP, and with the names of views, routes and components, not in the HTML. Its
completions come only with a space before the `}}`: in `{{ $order-> }}`, not in `{{ $order->}}`. `SPC` right after
typing `{{` or `{!!` leaves one there: it goes on both sides of the cursor, and `DEL` takes both back. The server
marks each variable it does not know, also one that may be missing, as in `{{ $title ?? 'Orders' }}`, so oso leaves that
one mark out there. **A mistyped variable then has no mark in a template.** To see them all, from the server's next start:

```toml
[lsp.servers.phpantom_lsp.leave-out]
blade = []                         # oso's own: ["unknown_variable"]
```

Any server takes such a table: for a mode, the codes of the diagnostics you do not want to see there.

For XML the server is `lemminx`, the one on `PATH`. The releases of `vscode-xml` have it as a program that needs no Java;
the file in them has a longer name, so rename it to `lemminx`. oso starts it so that it fetches nothing, so a file whose
schema is only on the web gets a check of its tags alone, and the server's own action to download one does nothing. To let
it download the schemas and DTDs that a file names, from whatever address that is, give it a command of your own:

```toml
[lsp.servers.lemminx]
command = ["lemminx"]

[lsp.servers.lemminx.options.downloadExternalResources]
enabled = true
```

If you change `command` for another reason, copy these arguments too if it should stay off the network:
`"-Dhttp.proxyHost=127.0.0.1", "-Dhttp.proxyPort=9", "-Dhttps.proxyHost=127.0.0.1", "-Dhttps.proxyPort=9", "-Dhttp.nonProxyHosts="`.

## Agent sessions

A session is Claude Code run by oso, in a buffer named `*claude: NAME*`; one on opencode is `*opencode: NAME*`. In a project you
trust, or a space's orchestrator, it is a native session: its conversation shows as oso's own
rows, and you write to it in a composer under them (see [Native sessions](#native-sessions)). In a restricted project, or
with `mode = "tui"` in [Session settings](#session-settings), it is Claude Code's own TUI in an
oso terminal. oso tracks its state (needs input, working, done, stopped and so on), and gives
it oso's own tools through `oso mcp`.

`C-c a` opens the Agents menu, in every buffer and in every terminal. Press the key of a head;
`q` closes the menu, and `C-u` before `C-c a`, or inside the menu, goes to the head you press.

| Key | Command | What it does |
|---|---|---|
| `c` | `claude` | Start a session in the current project. Where sessions already run there, a float offers them first: `+ New session`, then those sessions, newest first, each by the name Claude Code gave it, else its recap, else its name; ten of them and `N older`. `RET` starts the new one or shows the session, resuming it if it stopped; typing narrows the rows; `TAB` marks a session and `C-k` archives the marked ones, else the selected one. With `C-u`, it asks for a directory and a name. |
| `w` | `session-worktree` | Start a session in a new git worktree (see below). |
| `r` | `session-resume` | Resume the stopped session whose buffer this is. |
| `a` | `session-adopt` | Bring a session started outside oso into oso. |
| `s` | `sessions` | Show the `*Spaces*` pane, or hide it; the window you are in keeps the keys. |
| `o` | `sessions-select` | Move into the `*Spaces*` pane, showing it first, or back from it. |
| `b` | `session-switch` | Show a session, picked by name: the space in front's first, the one you used last first. A session of a space of several repositories names its repository after its space. |
| `l` | `space-session-switch` | Show a session of the space in front, picked by name, the one you used last first. In a space of several repositories, each row names its session's repository, and typing part of one keeps its sessions. |
| `n` | `session-next-waiting` | Show the next session that waits for input: the longest waiting of those you have not gone to, then those you left. |
| `Q` | `notify-quiet` | No sound for what waits for you, for an hour or as many minutes as a prefix argument says; again ends it |
| `d` | `session-next-done` | Show the session that has been done longest. |
| `f` | `session-follow-message` | Show the session that sent this one its newest message. |
| `m` | `session-send` | Paste the region, or a note, into a session. |
| `!` | `session-send-diagnostics` | Paste the language server's errors and warnings of the region, or of the buffer, into a session. |
| `x` | `session-fix-error` | Ask a session to fix the error at point: its message, the 10 lines either side, and "Fix this error.". |
| `@` | `session-mention` | Insert a session's name as `@NAME`. |
| `e` | `session-explain` | Explain why this session has the state it shows. |
| `q` | `side-question` | Show the side questions asked of this native session and their answers in a float; with none yet, ask one. From any other buffer, pick the running native session first. |
| `j` | `space-switch` | Switch to another space. |
| `z` | `space-zoom` | Show the selected window alone, and back. |
| `p` | `space-pulls` | List the pull requests the space in front's worktrees opened, removed worktrees' too, in a float; `C-u` lists every open space's. |
| `O` | `space-new` | Make a space for what you describe and start its orchestrator. Its repository is read with completion over the repositories oso knows, the selected buffer's first, so `RET` keeps it; type any repository's path, or pick `Another directory…` to complete one with `TAB`. One oso does not trust is asked about first: `y` trusts it, `n` makes no space. |
| `S` | the space menu | Add or remove a repository, instructions, directory, rename, close, reopen. |
| `K` | `session-stop` | Stop this session. It asks first while the session works or needs input. |
| `P` | `session-pin` | Pin or unpin this session; dim outside a session's buffer. |
| `A` | `session-archive` | Archive this session, or bring it back; dim outside a session's buffer. |
| `T` | `sessions-tidy` | List the sessions to archive in `*sessions tidy*` and ask once: the stopped and failed sessions of closed spaces, and stopped sessions untouched for 7 days (`C-u N`: N days). Pinned and running sessions are never listed; `y` archives them, with their buffers. |
| `R` | `session-rename` | Rename this session, or the one on the `*Spaces*` row: the prompt holds its name. |
| `t` | `session-switch-mode` | Hand this native session to Claude Code's TUI, in a terminal, or take a TUI session back to native, once it is idle. |
| `U` | `claude-usage` | Show your Claude Code plan usage in a float: each limit's share and reset, the credits, this session's cost and tokens, and what spends the limits. `g` asks again, `b` turns the breakdown on or off. With no native session running, a `claude` is started only to ask, with no prompt, so it costs no tokens. |
| `v` | `review-layout` | Continue the review you left last, where you left it; from the layout's slot, back to the review. |
| `D` | `review-session` | Review what changed in this project since its baseline. |
| `V` | the review menu | The review menu, as `C-u C-c a v` opens it. |

So `C-c a r` resumes a session, and `C-c a S` opens the space menu.

A session's project is the one whose root it starts in, whichever buffer you started it from:
`C-c a c` from `*scratch*` with `C-u` and a project's root as the directory gives the session
that project, and its tools act under the project's trust as they would from a buffer of it.
A directory inside a project, or a space's own directory, gives none.

A space's orchestrator can be let answer some of its native workers' permission requests for
you. In `config.toml`, `[spaces] orchestrator-answers = ["Read", "Grep", "Glob", "Edit", "Write"]`
lists the tools it may allow; none are listed unless you set it. A name allows that one tool:
`Edit` does not allow `Write`. To allow every tool of a kind, list the kind: `kind:read`,
`kind:search`, `kind:edit` (`Edit`, `MultiEdit`, `Write` and `NotebookEdit`), `kind:run` (`Bash`) or
`kind:fetch` (`WebFetch` and `WebSearch`). It sees each worker's request
with its input, and whether it may answer it: never questions, plans, MCP tools, a file whose
name may hold secrets, a path outside the worker's directory or in its `.git`, `.claude` or
`.mcp.json`, nor a command that matches the built-in deny patterns (pushes, merges, `curl`,
`ssh`, `sudo`, `rm -r`, `kill`, `claude`, `oso` and Claude's settings, among others) or one of
yours in `orchestrator-answers-deny` (patterns, case ignored, that add to the built-in ones,
which you cannot take away). A file's path must be absolute, and a search must name its
`path`. These checks read names and commands as written, so they are a help, not a wall:
list `Bash` or `kind:run` only if you trust the orchestrator's judgment with any command. A bad value of
either key is said in `*Messages*`, and the orchestrator answers nothing until you fix it.

It answers with `session_answer`, once per request, and you see each answer: the call's row in
the worker's buffer reads `allowed by` and the orchestrator's name, or `denied` and, at its end, `by`
and the name, and the echo area says it too. An allow lets that one call run and changes no
permission for later ones. You can still answer first: a request you answered, or whose `C-u y`
question or note you have open, is refused to the orchestrator. It may deny a request it may not
allow, but never answers questions or plans.

Inside a session's own buffer, the header says `Session`, and the most used heads are `C-c` and
the head's letter with Control, `C-c C-n` for `n`:

| Key | What it does |
|---|---|
| `C-c a` | The Agents menu, as anywhere. |
| `C-c C-n`, `C-c C-d` | The session that waited longest, the one done longest. |
| `C-c C-b`, `C-c C-l` | Show a session, picked by name: of any space, or of the space in front. |
| `C-c C-p` | Show or hide the `*Spaces*` pane, as `C-c a s` (`s` in the menu); `C-c a o` moves into it, or back. |
| `C-c C-r`, `C-c C-a` | Resume, adopt. |
| `C-c C-t` | Copy mode: the screen and scrollback frozen into a read-only copy to search and copy from, as in any terminal. `C-c a t` takes this TUI session back to native (`session-switch-mode`). |
| `C-c C-w` | Start a session in a new worktree of this session's project. |
| `C-c C-e`, `C-c C-f` | Explain this session's state; show who sent it its newest message. |
| `C-c C-z` | Zoom the selected window. |
| `C-c C-v` | The review layout, as `C-c a v`: from the layout's slot, back to the review. `C-c a D` reviews what changed in its project since its baseline. |
| `C-c @` | Insert a session's name as `@NAME`; in a native session's conversation, into its composer. |
| `C-c +`, `C-c -` | Let the agent channel read a TUI session's screen, or take that back. |
| `C-c C-u` | A prefix argument for the next key, as `C-u` elsewhere: `C-c C-u C-c a m` sends the place only. |
| `C-c C-y` | Attach the image on the clipboard: oso keeps it in a private file and pastes `@` and its path into the prompt, or a native session's composer, for you to send. A TIFF is converted to PNG. macOS only for now. |
| `C-c ?` | Say these keys in the echo area. |

The other heads have no such key, as the terminal or Emacs keeps theirs: `C-c a c` starts another
session, `C-c a m` sends, `C-c a j` switches spaces, and `C-c a K`, `C-c a P`, `C-c a A` and `C-c a R` stop,
pin, archive and rename this session.

In a native session, `C-c C-c` sends your message and `C-c C-k` interrupts the turn (see
[Native sessions](#native-sessions)). In a TUI session's terminal, `C-c C-c` sends Claude Code
a `Ctrl-C`, and `C-c M-d` switches to char mode, where every key goes to Claude Code until
`M-RET`. Any other
`C-c` key that is not listed here sends nothing. To change these keys, see
[Session settings](#session-settings). `C-z` would suspend
Claude Code with nothing to resume it, so oso keeps it back; `C-q C-z` sends it. Every other key
Claude Code uses reaches it as you type it, but `C-x`, `C-y` and `C-s`, which stay oso's: `C-q C-x C-e`
sends Claude Code's `Ctrl-X Ctrl-E`, `C-q C-y` its own yank, and `C-q C-s` its stash, as `C-s`
searches the terminal in copy mode.

In any terminal, `C-c a` is oso's, and so is every key with Super (Option on macOS, the logo key elsewhere), which programs
rarely read; `C-q` and the key sends it to the program. So a key of your own with Option, or with
a keyboard's Hyper key, works in terminals too. Hyper (Shift, Command, Control and Option
together) reads as `C-M-s-` and an upper-case letter:

```toml
[keys.global]
"C-M-s-A" = { menu = "agents" }    # Hyper-a opens the Agents menu
"C-x a" = { menu = "agents" }      # C-x a, as oso had it before
```

A session's buffer belongs to the project its session runs in, so `C-c a v`, `C-x p f` and
`C-c a w` work from it.

A TUI session starts in the permission mode your own Claude Code settings give it: oso passes
it no permission option. A native session shows its mode in its composer, and `S-TAB` in its
buffer or composer changes it. A session starts the agent channel, which its tools need.

### The spaces pane

`*Spaces*` shows in a window 44 columns wide at the frame's left while you have sessions;
a frame with no room for that narrows it, down to 24 columns. It lists your spaces, each name in
bold with its sessions under it: the orchestrator, then those in the main checkout, then each
worktree's, the newest first. In a space of several repositories they are under their repository's
name, which ends with `/`. `▾` marks what is open and `▸` what is folded.

A session is one line: its mark, its name, and at the right how long since it last changed state
(`now` under a minute). `done`, `failed`, `to review` or `stopped` comes before the age where the
mark may not tell. `failed` is a session whose `claude` ended with an error, or, in oso's own view, whose
last turn did: that one still runs, takes your next message, and is failed until you look at it. While a session in oso's own view works, what it does now comes before the age:
the tool it runs, such as `Edit` or `Bash`, `Read ×3` for three at once, `3 tools` for different
ones, or `thinking`, `writing` or `compacting`. An MCP server's tool is `tool`. A session in a
terminal shows its age alone. A session that needs you takes a second line with what it waits for,
such as `approval · Bash`, and a stopped one that could not resume takes one with the reason. A
worktree and its only session are one row, called by the worktree's name; a worktree of several
sessions is a heading over them. In a space, after a session's name, dim, come only its
worktree's pull request, `outside` for one run outside oso, `earlier` for an orchestrator before
the space's present one, and `3 nested` for those folded under it. `C-c a e` on a row says who
started its session, and `M-x worktree-list` says each worktree's branch. `may be old` before an
age says that the session's terminal is scrolled back and oso could not read its screen.
Worktrees with no session wait in a folded `N other worktrees`, but for those with a pull
request.

The space you are in has its name in blue and bold, and shows all it has. Another opens by itself
only while a session in it needs you or failed, and shows those sessions alone; then it folds again
to one line. Each row says at its right what it hides, the most urgent first: `⚠  1   ▶  2   ●  3` is
one session that needs you, two that work and three that are done and not seen. Where what it hides
is idle or stopped, it says only how many, such as `2`, or `2 more` on an open one. What you fold or open by hand stays so, until `S-TAB`. While the pane
has your keys, nothing opens or folds by itself, and the order of spaces never changes by what
sessions do.

Only a few things have a colour: the name of the space you are in, the marks of sessions that need
you (amber), failed (red), work (green; the mark turns while it is in view), are to review
(purple) or are done (blue), what a session waits for, and the row of the session your window
shows, which has a faint fill and an accent bar at its left edge. Each time that
session changes, what holds it opens so that its row is in sight.

Sessions run outside oso are listed too, under their worktree, or in a folded `Other projects`
group with the name of their directory. Closed spaces wait in a folded `Archived spaces` group.
`s` groups the sessions by state instead. The marks, at a row's start and at its right edge, the
same marks in the session switches' rows and the header's counts, and a fold's `▼` in any buffer,
are drawn as small pictures; the text is still the character, for copying and search. `[ui] marks =
"text"` in `config.toml` draws the characters instead.

`C-c a s` (or `C-c C-p` in a session's terminal) shows the pane, or hides it to give the frame
its width back; the window you are in keeps the keys. `C-c a o` moves you into the pane,
showing it first; pressing it again, or `q`, takes you back to the window you came from. It works
in every buffer, terminals among them. While the pane has your keys, the row at point has an accent fill and the bar, and the pane's header
says `q back · TAB fold · ? keys`; otherwise it says `C-c a o to enter`, or the keys you
bound `sessions-select` to. A click on the pane moves you into it at that row; a second click, or `RET`, acts on the row. A
click on a `▾` or `▸` folds.
The
header shows `● N` while sessions are done or ready for review, or their last turn failed. While something waits
for your answer, a chip there says who, for what, how many more do and the key that goes to it: `⚠ fix-login approval ·
+2  C-c C-j`. It blinks three times as something comes to wait and as you come back to oso, and again every 5 seconds until all of
it is answered. A narrow window's says `⚠ 3  C-c C-j`, and a very narrow one's `⚠ 3`. What the conversation you are in waits for is not in it. When a session needs you and you are looking elsewhere, oso says so in the echo area
and asks the desktop for your attention. In the pane, a session waiting for your answer (a
permission, a question, a plan) blinks: its mark, or that of the folded row it is in, until you
answer or show it.

In `*Spaces*`:

| Key | What it does |
|---|---|
| `RET` | Show the session on this row. On a space, go to it; on a closed one, open it again. On a worktree, show its session, or go to its space, or find a file in it when it has neither. On a repository or a group, fold it. |
| `n`, `p` | Next and previous row. |
| `M-n`, `M-p` | Next and previous space, repository, worktree or group. |
| `TAB` | Fold or unfold a space, a repository, a worktree, a group or the sessions nested under a session. On a space that shows only its busy sessions, open the rest. |
| `S-TAB` | Fold every space, then open everything in them, then let them open and fold by themselves again, in turn. |
| `<right>`, `<left>` | Open a folded row, or go into an open one; fold an open row, or go to the row this one is under. |
| `q` | Back to the window you came from. |
| `a` | Add a repository to the space in front. |
| `c` | Start a session in this row's worktree: a project's main checkout, the worktree, or the session's worktree. |
| `w` | Start a session in a new worktree of this row's project. From a worktree, the new branch starts at its branch; from a session, it is also that session's child. |
| `/` | Switch to a session by name, as `C-c a b`. |
| `<`, `>` | The pane 4 columns narrower or wider, from 24 to 80, for this oso. |
| `g` | Refresh. |
| `s` | The tree, or grouped by state. |
| `P` | Pin or unpin: pinned sessions come first. |
| `A` | Archive, or bring an archived session back. On a space, close it, as `C-c a S` `c` does, and go to `Archived spaces`; on a closed one, `RET` opens it again. |
| `F` | On a space, show the plan of its finish, as `C-c a S` `f` does for the one in front. |
| `D` | On a closed space, show the plan of its deletion, as `space-delete` does. |
| `M` | On a linked worktree, move it to another open space, read with completion; the space its branch names comes first, as `space X?` on a worktree's heading or on its row with no session says. Its sessions, archived ones too, and its pull requests go with it, and nothing on disk moves. A space that lacks its repository is asked about once, then given it. Refused while a session in it runs: stop it, move it, then resume it. `no space` takes it out of its space, its sessions with it; its pull requests stay with the space. On a session's own row, move the session: one in no space into a space, or into a new one for its folder, also while it runs; one in a space out to `no space`. A space that lacks its repository or folder is asked about once. |
| `r` | Resume a stopped session. |
| `k` | Stop the session. It asks first while the session works or needs input. |
| `R` | Rename the session: the prompt holds its name, `M-p` empties it. |
| `e` | Explain its state. |
| `v` | Show the report that the worker on this row filed, as `M-x session-report-show` does. |
| `o` | Open this row's pull request in the browser area, the selection staying in the pane; with the system's browser where oso has none. On a worktree, or a session under one, the worktree's: the open one, else the newest. On an orchestrator, the space's newest open one, else its newest. |
| `y` | Copy the address of the pull request `o` opens. |
| `?` | Say what the marks mean, and these keys. |

On a row that is a worktree's and its session's at once, the keys act on the session: `k` stops it
and `A` archives it, and neither touches the worktree, as the echo area says. `M`, `o` and `y` act
on the worktree, and `c` starts another session in it.

A worktree's row shows its branch's open pull request, with its review and checks. Once its newest pull request is merged or closed, the row says `PR #12 landed`,
`PR #12 merged into develop, not landed`, `PR #12 merged` until oso has judged it, or `PR #12
closed`, from what oso kept of the space's pull requests (see `C-c a p` below, and "Merged is
not always done").

`C-c a c` and `C-c a w` in the list work as `c` and `w`. `C-x o` skips the list. `C-x k` in a
session's buffer stops and archives the session.

`R` renames a session in oso and its buffer at once, to a name no other session or space has. A
running Claude Code keeps the name other sessions message it by until you resume it; type
`/rename NEW` in a TUI session's terminal to change that now. A space's orchestrator keeps the space's slug,
which never changes; `space-rename` changes the name you see.

A new session's name is unlike that of every session not archived, whichever directory or
space it is in, `-2` and on added as needed. It may match an archived session's, or one from
before this rule. Where two sessions share a name, `C-c a b` tells them apart as `name@space`,
with the space's slug, and a buffer made then is called `*claude: name@space*`; a buffer keeps
its name. An agent's session tools take `name@space` too.

### Spaces

A space is the workplace of one issue: its repositories, the worktrees made in it, their
sessions, and its own windows. oso keeps spaces from one start to the next. `C-c a j` switches
spaces, and the windows of the space you leave are kept for when you come back. A space you
go to the first time since oso started shows the session of its own you used last beside the
file of its repositories you used last, with the session's window selected, or `*scratch*`
when it has neither. Showing a
session of another space switches to that space. A worktree made in a space stays in it. A
session started in a repository joins the space in front when that space has the repository,
else the space you were in last that has it, else a new space of that repository. In a folder
that is no repository, it joins a space that has a folder above, else a new space of the folder.
A space of your home folder takes only sessions started right in it. A session you start while
spaces are off is in no space (see [Spaces off](#spaces-off)). Each
repository you used before spaces came becomes a space of its own. The selected window's
header names the space in front.

`C-c a O` makes a space: describe what it is for, then give the issue it is for, or `RET` for
none, and the space is made with the selected buffer's repository (with none, it asks for one),
entered, and its orchestrator started there; the buffer you were in stays in its own space.
The issue may be an issue's or pull request's address, `OWNER/REPO#N`, `#N`, read against the
space's first repository's remote on GitHub once oso trusts it (kept as typed until then, or
with no such remote), or any other text, such as a tracker's key, kept as typed. With a
number, the slug starts with it, `12-fix-login`, and the display name ends with `#12`; `*Spaces*`
names any other issue on the space's row. `o` on the space's row opens the issue in the browser
area and `y` copies its address: oso builds it and never fetches the issue, and only for
`github.com` or the host `GH_HOST` names. A new space for an issue another space has, open or
closed, or named as an open space but for a `-2`, asks first: `y` makes another, `n` enters the
one there, reopening it if it is closed. `*Spaces*` marks each space that shares its issue with
another with a quiet `⧉ NAME` after its name, and a worktree whose branch starts with another open space's slug
and `/`, as an orchestrator names its workers' branches, with a quiet `space NAME?` after its
name where no session shares its row; `M` on it moves it there. A space has two names: a
display name, which
`*Spaces*`, the header and `C-c a j` show and you can change at any time to any text, wide
characters and emoji too; and a slug, lower-case ASCII, which never changes. The slug names the
space's directory, `~/spaces/<slug>` (set `[spaces] root` in `config.toml` to put them
elsewhere), its orchestrator, which other sessions message by that name, and the space as agents
name it. Both are made from the description: your own `claude` summarizes it into the two names, with no
tool and nothing kept, in a few seconds; where it cannot, the slug comes from the
description's first English words, else the repository's name, and the display name from its
start. Set `[spaces] naming = "local"` in `config.toml` to skip `claude`. oso makes the directory readable by you
alone, and refuses a root that other users can write. When the directory or the start is
refused, the space stays, and `o` in the space menu starts its orchestrator once you fixed what
the echo area said.

`C-c a S` opens the space menu. Its keys act on the space in front, but for `c` and `R`, which
read a space:

| Key | Command | What it does |
|---|---|---|
| `a` | `space-add-repo` | Add a repository, by completion or its path; it must be a main checkout. |
| `r` | `space-remove-repo` | Take a repository out; refused while a session of the space runs in it. |
| `u` | `space-use-repo` | Choose the repository that `session-worktree`, `worktree-list` and `worktree-remove` use from the orchestrator's buffer, when the space has several trusted ones. |
| `i` | `space-instructions` | Edit the goal the space's orchestrator is given. |
| `d` | `space-directory` | List the space's directory. |
| `p` | `space-pulls` | List the space's pull requests, as `C-c a p` does. |
| `n` | `space-rename` | Give the space a new display name, unlike every other space's: the prompt holds its name now. Its slug, directory and orchestrator's name stay. |
| `I` | `space-set-issue` | Set the space's issue, or clear it with an empty answer: the prompt holds it now. The slug stays; the display name's `#N` changes, unless you renamed the space since. |
| `c` | `space-close` | Close a space, by completion, the one in front first: `RET` alone closes it. Its idle sessions are stopped, and its sessions archived; its worktrees, branches and directory stay. Refused while one of its sessions works or needs input. Closing another leaves the one in front as it is. A permanent space asks first. |
| `R` | `space-reopen` | Open a closed space again. |
| | `space-delete` | Delete a closed space, by completion, as `D` on its row of `*Spaces*` does: `*delete: spaces*` shows the plan, naming the space with its issue, how long it has been closed, whether `handoff.md` is in its directory, its instructions, and where its directory goes, into `.deleted` beside it as `SLUG-YYYYMMDD`. `x` or `y` asks once; `q` leaves. On `y`, the directory moves there, the instructions are copied into it as `instructions.md`, and the space's record, its pull requests and its archived sessions' records are forgotten; their conversations stay in Claude Code's files. Refused while the space holds a worktree or a session not archived. oso never removes anything in `.deleted`: empty it yourself. A new space never takes a deleted one's slug. |
| | `spaces-delete-closed` | The same plan for every space closed 30 days ago or more, or a prefix argument's days (`C-u 0` for all), but permanent ones: one question deletes them all. A space that still holds a worktree is listed as kept. |
| `f` | `space-finish` | Finish the space in front: `*finish: SPACE*` shows the plan, its worktrees fetched and read first. A worktree whose branch landed, with nothing uncommitted and nothing on this machine only, is marked `x` and removed, naming what git ignores there, which goes with it; every other is kept, saying why; its branch is kept either way. Then its sessions, all archived, the busy ones named, and their buffers. In the plan, `m` turns the worktree on its line: one marked `x` is kept, and one kept only as its branch has not landed or holds commits on no remote is removed, its branch kept; `x` or `y` asks once, naming the busy sessions it stops and how many worktrees you marked; `g` reads it again, keeping your marks; `q` leaves. On `y`, its sessions are stopped and archived, the marked worktrees removed one by one, each checked again, and the space closed. A session that holds a draft or runs a background shell is never stopped, and keeps the space open. A permanent space is not finished. A closed space's row in `Archived spaces` says how many worktrees it kept. |
| `P` | `space-toggle-permanent` | Mark the space permanent, or no longer: a space that lasts, such as one that coordinates others. `*Spaces*` lists permanent spaces first, each marked `permanent`; no agent closes one, and `c`, or `A` on its row, asks you first. |
| `o` | `space-orchestrator-start` | Start the space's orchestrator again, the session you talk to about the work, in the space's directory, with each trusted repository as a working directory. `C-u` makes a space directory that is gone again at its place. |
| `O` | `space-orchestrator-replace` | Replace the orchestrator by a new one that takes over from it, once it is idle: the old one is stopped and kept as `NAME-was-N`, and the new one is told to read `handoff.md` first. Asks first when there is no `handoff.md`. |

`C-c a p` lists the pull requests the space's worktrees opened, in the float `*pulls: SPACE*`, in three
groups: the open ones, the merged ones that have not landed, and those that landed or were closed,
the newest first in each. A line has its number, with the repository's name when the space has
more than one; the worst of its checks (`✗ 2` failed, else `● 1` still run, else `✓ 13`
passed); its title; its review, the branch it was merged into, or when it ended; the session that
worked there; and its branch. oso keeps them after the worktree is removed, so the list still
finds them; the session's name then says `(gone)`. A pull request counts as the space's when
its head branch is the branch of a linked worktree the space holds. An open one also does when that
worktree's branch was pushed under another name, as `git push origin fix:fix-v2` does: oso knows it
by the branch's upstream or push target, or by a commit made on the branch. A fork's never does,
nor the main checkout's. Once found, it stays the space's, whatever you commit later.

The list shows what oso kept at once and reads the space's repositories again with `gh` if it did
not in the last minute. Its header says when they were read, and under it, for each repository
that gave nothing, why: `gh` runs only in a repository oso trusts, whether or not a file of it is
open. An empty list says how many pull requests are open in the space's repositories, which `+`
adds by number; "or more" follows the number where `gh` gave its newest 100 only. Then oso also asks
for the ones you opened yourself, if a worktree of a space has none; another account's older one is
missed, and `+` adds it.
oso also reads them:

- when you enter `*Spaces*`, by its key, a click or `windmove-*`;
- when you open the list of `C-c a v`'s `p`;
- when `worktree-list` or a removal finds a branch merged;
- after `N c` makes a pull request in one of the space's worktrees;
- once a native session's `gh pr create` has its result, in the worktree it runs in.

These reads too happen at most once a minute per repository. A terminal session's
`gh pr create` is not seen: the next read finds its pull request.

The bar is on one pull request, which the keys act on. The float's last row names its keys, dim
where one does nothing now; a narrow float names fewer, and cuts the last columns off. Any key not below closes the list and does
what it does in the window beneath, and so does a click outside it:

| Key | What it does |
|---|---|
| `RET`, `o` | Open the pull request in the browser area, or with the system's browser where oso has none, and close the list. |
| `w`, `y` | Copy its address. |
| `v` | Show it in `*pr: #N*`, with its checks and threads, and close the list; it needs a trusted project of its repository. |
| `+` | Add a pull request the space waits on that oso did not find from its worktrees, such as the one that carries `develop` into `main`: type its number, or `REPO#NUMBER` when the space has more than one repository, or paste its address on GitHub. `REPO` is the repository's name in the space, which the prompt lists, its name on GitHub or `OWNER/REPO`; letter case counts only between two names that differ in nothing else. oso reads it once with `gh pr view` in that repository, which it must trust, and keeps it with the others; its row says `added by hand`. If it is not added, the reason stands under the header until the next `+` or `g`. |
| `D` | Forget it. One added with `+` is gone; one a worktree's branch opened comes back at a read while the worktree is there. GitHub is not touched. |
| `g` | Read them again, at most once a minute. |
| `a` | List every open space's, or from there the space in front's again. `+` adds only in one space's list. |
| `n`, `p`, `C-n`, `C-p`, `<down>`, `<up>` | The next and the previous pull request. |
| `C-v`, `SPC`, `M-v`, `DEL` | Scroll. |
| `q`, `C-g` | Close the list. |
| `?` | Close it and list its keys in `*Help*`. |

The orchestrator is told the space's repositories, its description and its instructions, and to
keep a `handoff.md` in its directory for whoever takes over. Its row is right under its
space's, and `RET` on the space's row shows it. A repository added to the space, or trusted,
while it runs is given to it with no question: once its turn ends and its input box is empty,
oso types `/add-dir PATH` there and sends it; a native orchestrator is resumed with it instead,
once its turn ends. If Claude Code then asks you to trust the folder, oso says so and leaves
the answer to you. In
Claude Code, `/permissions` and its Workspace tab list the directories it was given.

A new orchestrator, whether `C-c a O`, `o` or `O` starts it, is a
[native session](#native-sessions) unless `mode = "tui"` in
[Session settings](#session-settings): with no message, its composer is selected for your
first one, and a successor's brief is its first message. It asks no trust question, and it
reads your own Claude Code settings alone: none of the space directory's `.claude/` settings,
hooks, MCP servers, commands or `CLAUDE.md`, nor a `CLAUDE.md` in `~` or `~/spaces`, which a
TUI orchestrator reads. Put what every orchestrator should know in the space's instructions
(`i`) or your own settings. Its memory is the space's, as a TUI one's is. An orchestrator
already running as Claude Code's TUI stays one until you switch it (`C-c a t`) or replace it.

The orchestrator works through sessions: its tools name a repository of the space with
`repo`, and it sees the space's sessions only. A worker it starts belongs to the space, and
its brief says to report to the orchestrator by the space's name. `space_status` gives any
session of the space the space, its repositories with their trust, and its sessions, and
tells it its own part: orchestrator, worker, or former orchestrator, and the pull requests
the space waits on. A former orchestrator,
such as one you replaced and resumed, or one of a closed space, names no repository of the
space; its refusals say why it is a former one, and it can still give a trusted repository's
path to `worktree_list` and `worktree_remove`. With
`with_dirs`, the orchestrator lets a worker also read another trusted repository of the space or
one of its worktrees; the question you answer lists them.

Reviews go through the orchestrator too. Ask it to review a worker's change, and say how: the
viewpoints (security, design, performance, spec, tests). It starts each reviewer with
`session_start` in the worker's worktree, with no "Start here anyway?" question (when oso asks
you about the start at all, the question says another session runs there), and told not to
edit, commit or push; that is its brief, not something oso enforces. It checks their reports
against the code, merges and ranks them, and tells you what holds and what it dropped. When you
ask it about code under review, it reads the code first and cites `file:line`, and says when an
answer is the implementer's.

### Spaces off

`C-c t s` (`spaces-mode`) turns spaces off, and on again, at once. Off, `*Spaces*` is hidden and
the frame shows windows of its own, `*scratch*` alone the first time: oso is used like plain
Emacs, with files, windows and buffers and no space in front. On again, the spaces' windows come
back exactly as you left them, and `*Spaces*` with them unless you had hidden it; off again, the
plain windows do. Each side keeps its own zoom and review layout, and buffers are the same on
both.

Sessions run on while spaces are off. `C-c a b`, `n` and `d` show a session in the windows you
are in, and a session you start comes up there too. It is in no space, and what its agent starts is
in none either; only in a space's own directory does it join that space. `C-c a s`, `C-c a j`, `C-c a O` and the space menu say that spaces are off. Set
`[spaces] enabled = false` in `config.toml` to start oso with spaces off; a change of it applies at
the next start. `oso-restart` keeps whether spaces are off; a quit forgets it.

Once spaces are on, `*Spaces*` lists the sessions in no space below the spaces, under `No space`,
by their folders. Showing one of them puts the windows of spaces off in the frame, with no space
in front; `C-c a j`, or a space's row in `*Spaces*`, takes you back to a space and its windows.
What you start there, or from a row under `No space`, is in no space too.

A page a session shows you and a file it opens go to the session's space, not to the windows you
are in. The echo area says so, as in "Opened notes.md in space docs; C-c t s turns spaces on".
You find them there once spaces are on, and the page in the list of every page (`C-u C-c w t`)
before that. The session's other tools act on its space's windows too. So while spaces are off,
a session in a space cannot read the screen you look at, act on your windows or take a picture
of them, as while you are in another space. If you want it to, turn spaces on and go to its
space. An agent you started outside oso still acts on the windows you are in.

A session in no space has the windows of spaces off as its own. So while spaces are off, its agent
can read the screen you look at and act on your windows. While you are in a space it cannot: what it
opens and does goes to the windows of spaces off, and you find it there.

### Send work to a session

Select a region and press `C-c a m`, then pick the session. The region goes as its path, its
lines and its text. With `C-u`, only the path and lines go (`path:10-20`), and the agent reads
the file itself. With no region, oso asks for a one-line note. The paste is not submitted:
oso shows the session, and you read the paste and press Enter. A session that is asking a
question is refused until you answer it.

In a buffer a language server follows, `C-c a !` sends its errors, warnings and notes, one line
each (`path:line: severity: message`): those in the region, or the whole buffer's. `C-c a x`
sends the most severe one at point, the server's message in a fence of its own, its 10 lines
either side and "Fix this error.". Hints never go, and neither does anything of a buffer that
may hold secrets.

`C-c a @` gives a session's name as `@NAME`, which an agent uses to message that session.

### Adopt a session started elsewhere

`C-c a a` lists the Claude Code sessions oso does not host: those still running elsewhere, then
those of the last 30 days. Pick one, and oso resumes it in a new session buffer: natively if
it ran at the root of a project you trust, as a new session starts, else in a terminal. Stop it
in the other program first: oso cannot move a running process, so it refuses a live one and offers a
fork instead. If the session was in the middle of a turn when it stopped, ask it to go on.

## Worktree sessions

A worktree session works on its own branch in its own directory, so parallel sessions do not
change the same files. The project must be trusted, and so must its main repository.

1. With a file of the project selected, press `C-c a w`.
2. Give a branch: an existing local one, or a new name. A new branch starts at `HEAD`. With
   `C-u`, oso asks for its base too.
3. Write the task in `*Brief*`. `C-c C-c` sends it, and `C-c C-k` drops it.

oso makes the worktree in `.claude/worktrees/` of the repository and starts a session there with
the brief as its first prompt. It copies the git-ignored files that `.worktreeinclude` names,
such as a local `.env`. No hook of the repository runs, so run any setup the repository needs
yourself, in the worktree's terminal.

If a session does not start, the echo area says why. What you wrote to it, the brief too, is in the
kill ring, so `C-y` brings it back.

`M-x worktree-list` lists the repository's worktrees in `*Worktrees*`: each one's branch, its
changes, whether its branch is merged, and its sessions. For a branch that is not merged, a line
says whether it would merge into its landing branch cleanly, as in `merges into "origin/main":
conflicts in 2 files: a.rs, b.rs`. oso works that out with `git merge-tree` (git 2.38 or later)
when you list, without touching the branch, the index, the work tree or the repository's
objects. A repository whose configuration defines a merge driver is not checked, as oso would
have to run it. In `*Worktrees*`, `g` lists them again and `D` removes the worktree at point. `M-x worktree-remove` removes a worktree only when:

- it has no uncommitted or untracked files,
- no buffer under it has unsaved changes and no brief for it is unsent,
- no session in it is busy,
- and no session in it is one that oso left alone because it does not know the session's driver.

It asks first, naming the git-ignored files that go with the worktree. When its branch is not
merged, the question says so: how many commits only the branch holds, or that it has no commit
of its own, and which sessions there are ready for review, which `y` stops and archives. A pull
request merged on GitHub counts as merged, when `gh` is set up. A worktree with no branch checked
out is kept. It stops the idle sessions there, never forces, and never deletes the branch.

Merged is not always done. Work merged into an integration branch, such as `develop`, has not
*landed* until it is in a landing branch: `main` or `master`, else the branch the remote's `HEAD`
names. Until then the question says where it is: "Branch "B" is merged into "origin/develop"
(pull request #12) but not yet in "origin/main"". Work lands by ancestry, by its pull request's
merge commit, or by a later pull request from the integration branch into a landing branch,
squashed or not. Set the landing branches in `config.toml`:

```toml
[git]
landing = ["main", "master"]   # the default

[[git.repository]]
root = "~/src/service"         # a main checkout
landing = ["production"]
```

To judge this on fresh refs, oso fetches a repository's main and landing branches, and nothing
else, into their remote-tracking refs: for `*Worktrees*` at most once a minute, for an agent's
`worktree_list` or a removal of work not yet landed at most once in five minutes. No tags, no
hooks, no prompt; it never prunes and never moves a local branch. A fetch that fails keeps the
refs as they were, and the row says so.

The space's pull requests are judged the same way, their worktrees gone or not: each read of
them (`g` in `*Spaces*`, entering the pane, `g` in `*pulls*`, at most once a minute) judges up
to eight merged ones not yet landed, after the same fetch. `*pulls*` says `landed`, or has
it under "Merged, not landed", with the branch it is in and how long ago that was checked. Once
landed, a pull request stays landed.

An agent's `worktree_remove` reaches a worktree of any repository oso trusts, not only its own
session's; a worktree outside its repository's root only while `*Worktrees*` lists that
repository. It removes a worktree whose branch has landed with no question. For one
whose branch has not landed, merged into an integration branch or not, it asks you each time, whatever your configuration lets agents do
without asking, and only your `y` removes it; `n` refuses it. It asks you the same
way, merged or not, when a session of a space other than the agent's own is in the worktree (for
an agent in no space, any other session): the question names each one and its space, and
says what `y` does to it. One that runs is stopped
and archived, a stopped one is archived, and an archived one only loses its directory. That
space stays open; its row of the worktree goes from `*Spaces*`, and its sessions there wait
under `Archived`. While such a session starts, works, needs input or holds text in its input
box, the call is refused and names it. Your own `M-x worktree-remove` never looks at spaces. Once git has removed the worktree,
the sessions that were in it are archived, and the echo area says how many: they wait under
`Archived` in `*Spaces*`, where `A` brings one back. As oso starts, it also archives the stopped
sessions whose directory is gone from inside one of your spaces' repositories, such as a
worktree removed outside oso, and `*Messages*` says how many. While a removal runs, its row in
`*Worktrees*` says `removing…`. `M-x worktree-remove-stop` stops it: before git runs, nothing is
removed; once git may be deleting, it asks first, as the worktree is then left half removed.

## Review changes

`C-c a V` and `C-u C-c a v` open the review menu for the current file's project, and
`C-c a v` does while no review was ever left or saved:

| Key | Reviews |
|---|---|
| `D` | What changed since the baseline (see below) |
| `w` | Uncommitted changes, untracked files included |
| `u` | Unstaged changes |
| `s` | Staged changes |
| `b` | The branch against its base |
| `c` | One commit |
| `r` | A range of commits, `FROM..TO` |
| `p` | A pull request, by its number, through `gh`: it opens on the worktree its head is checked out in, else here, and says why |
| `B` | Take a new baseline now |
| `T` | Trust this project: shown only while it is not trusted, and it asks first |

Each is a command too, such as `M-x review-uncommitted`. Reviews run git, so the project must
be trusted. `C-c a c` takes a baseline when it starts a session at the root of a trusted
project, so `D` shows what that session changed.

In a space with an orchestrator, `C-c a v` (with no review left or saved, or `C-u C-c a v`) opens
a small menu of what to review in the space's trusted repositories. Each row names its
repository, so picking it picks the repository:

| Key | Reviews |
|---|---|
| `p` | A pull request of the space, as `C-c a p` lists them, open ones first: pick a row, or type a number (of the current file's repository) or `NAME #N`. As it opens, oso reads them from GitHub again, at most once a minute, and says so; the rows it knows can be picked at once. It opens on the worktree its head is checked out in, so `RET` goes into that worktree's files; else on the repository's main checkout, and says why |
| `w` | A worktree of any of the space's repositories, by completion, then the review menu above for it |
| `.` | This checkout: the selected file's worktree, then the review menu; from elsewhere, the one repository's main checkout, or with several, `w`'s list |

So the menu works from the orchestrator's terminal too, which is in no repository.

A review opens in the review layout: the review at the left, and one window at the right, the
slot, which shows one thing at a time. `RET` shows the source there, `M-RET` the line's
side as the review read it, `C-u RET` the old side, and `C-c C-c` the message
of your comments, each in place of the last, so windows do not pile up. Until then the slot
shows what your window showed, but never a file of another checkout than the review's, and no
file at all in a review of a commit or of the staged changes, which no file there is known to
be. `C-c a v` is the one key for the rest:

- in the slot, it goes back to the review, where you were;
- in the review, it puts back the windows you had before the review, exactly, as `q` does;
- anywhere else, it continues the review you left last, in any space: it enters that review's
  space, then shows the review with its cursor on the same row and the same rows above it. A
  review you closed with `C-x k`, or left before quitting oso, opens again from its saved file,
  once oso knows its project and trusts it; a commit you stepped to from a pull request opens
  that commit again, or the pull request's review if the commit is gone.

The slot is two fifths of the frame; `C-x }` and `C-x {` resize it. Each space keeps its own
layout, and `C-c a z` zooms inside it. `|` shows the two panes at the layout's left.

In a review buffer:

| Key | What it does |
|---|---|
| `RET` | Its line in the file as it is now; where the review is of a commit, a range, the staged changes or a pull request not checked out here, the file only if it is the version under review, else that version, read-only. For a pull request whose head no worktree holds, as after a rebase not pushed yet, the file compared is that of the worktree of its branch, where its language server works. In a read-only version, `M-.` and `M-?` say which version it is and that `o` opens the checkout's file |
| `o` | Its line in the checkout's file now, whatever its version |
| `M-RET` | Its line as the review read it, read-only |
| `C-u RET` | The old side, read-only |
| `n`, `p` | Next and previous hunk |
| `N`, `P` | Next and previous file |
| `c` | Comment on the line or hunk at point, or reply to the comment at point |
| `e` | Edit your comment at point |
| `k` | Remove your comment at point, with its replies |
| `r` | Resolve the thread, or open it again |
| `}`, `{` | Next and previous comment |
| `a` | Fold the agent's comments, or show them whole |
| `A` | Accept the hunk at point, or the file's on its header: stage it |
| `x` | Reject it: put its old lines back in the file and save it (in the staged review, unstage it) |
| `v` | Mark it viewed, or clear the mark |
| `u` | Undo the last decision |
| `\|` | Two panes, the old side and the new side lined up, or one stream again |
| `M-n`, `M-p` | In a pull request's review: its next and previous commit, each reviewed alone |
| `l` | In a pull request's review: its commit list, above the review |
| `g` | Read the files again now |
| `C-c C-c` | Gather your comments not sent yet into a message to the session, or to the space's orchestrator |
| `Q` | Ask the space's orchestrator about the hunk or line at point, or the region's lines |
| `q` | Put back the windows from before the review layout, or bury the review |
| `?` | Describe the review's mode and its keys (`describe-mode`) |

`A` and `x` work in a review of your work tree or index, not of a commit, branch or range, and
on a modified file's hunks, not a new, deleted, renamed, binary or linked file's. `x` asks first
when the file's buffer holds unsaved edits, as it saves the whole buffer. A hunk's header says
what you decided, the file's header how many of its hunks you decided, and the header how far
you are; a file says when decisions dropped because the agent changed their hunks.

A review shown reads its files again by itself when they change: when the agent saves, ends a
turn, or edits from a shell, and when you save. Your cursor stays on its line. A hunk new since
the last reading, or of a file new to the review, says `· changed` until your cursor has been
in it. `g` reads now.

A pull request reads a commit at a time too. `M-n` in its review shows its first commit alone,
with the commit's message above its files, and `M-n` and `M-p` go on to the next and the
previous commit, and from the first back to the whole pull request. Merges and commits that
change no file are stepped over. Each commit's review keeps its own comments and viewed marks;
`C-c C-c` in any of them gathers the comments of the whole pull request and of each commit into
one message, a group each, and tells the agent that a commit's lines are as that commit left
them. `l` shows the commit list above the review: the whole pull request first, then a row a
commit, `▶` on the one shown, `✓` once every hunk of it is viewed (`◐` for some), `●N` for its
comments not sent, and `↑` for a commit not pushed yet. `RET` there shows a row's review, `SPC`
shows it and stays in the list, and `l` or `q` closes the list.

Pasting a pull request's comments records its head as your last review of it, and so does
`M-x review-checkpoint`. Once the head moves on, after a push or a rebase, the commit list's
second row is `Since last review`: `RET` there reviews only what changed since, its new commits
marked `new`, and `M-n` steps to the first of them. Set the mark on one commit's row and go to
another's, and `RET` reviews that range of commits.

A comment opens as a draft at the top: `RET` breaks a line, `C-c C-c` keeps it, and `C-g` drops
it into the kill ring. `C-x k` closes the review, and in the review layout puts back the windows
from before it.

A review is saved as it changes: its comments, decisions, viewed marks, layout and cursor come
back when you open the same review of the project again, after closing it or restarting oso,
carried to the changes as they are then. A comment whose line went is kept as outdated.
`M-x review-resume` picks a saved review to open again, and `M-x review-forget` removes one; a
review not opened for 30 days is removed. Nothing is saved of a file that may hold secrets but
your comments on it. `C-x k` and quitting ask about comments only when the review could not be
saved. `oso-restart` opens again the reviews its windows showed.

`C-c C-c` in the review gathers your comments that were not sent, outside threads you resolved,
into `*review message*`: each with its file, its line or hunk and the hunk's lines. Read it and
change it as you like, then `C-c C-c` there pastes it into the agent session that runs in the
review's worktree, without pressing Enter: read it in the session and press Enter there.
`C-u C-c C-c` picks another session, which the review then keeps; with no session the message
stays, and the echo area says how to pick or start one. `C-c C-k` drops the message. A message
holding text yanked from a secret is not sent.
Sent comments are drawn dimmed, and an edit makes one unsent again. A session that is asking you
something takes no paste: answer it first, and the message waits.
In a space with an orchestrator, the message goes to the orchestrator instead, naming the
review's worktree, and the orchestrator has the comments acted on there; `C-u C-c C-c` still picks
any session. With the orchestrator stopped, the message stays and the echo area says how to resume
it.

`Q` in the review asks a question about the hunk or line at point, the lines the region spans, or
an unchanged line around a hunk. Type it in the prompt and press `RET`: it goes at once, with the
review's worktree, the file, the line numbers and the lines, to the space's orchestrator, and is
submitted, as you confirmed it in the prompt. The orchestrator's terminal shows in the layout's
slot while you stay in the review, so you read the answer beside the diff. Outside a space with an
orchestrator, or for a repository that is not one of the space's, it goes to the review's session.
A file that may hold secrets sends its place alone. oso reads the orchestrator's input box on its
screen: while it shows, the question is pasted and submitted, and text you had typed there goes
with it; with no input box showing, as while it asks for permission, nothing is sent. Its terminal then shows so that you see
why, and `M-p` in the prompt brings the question back. A stopped orchestrator is offered to be
resumed, and the question waits for it for two minutes.

In `*pr: #N*`, `x` sends the check on the line to the agent, `X` every failing one with the end
of its log, `c` the review thread on the line and `C` every unresolved one. They open in
`*review message*` as a review's comments do, under a line telling the agent GitHub's words are
data. Only your comments and those of the repository's owners, members and collaborators are
in; `C-c C-t` adds the others. `C-c C-c` pastes it into the session in the worktree where the
pull request's head is checked out, or `C-u C-c C-c` into one you pick.

A pull request's review (`p`, or `r` on one in `*pull requests*` or in `*pr: #N*`) shows what
GitHub's "Files changed" shows: its head against where it left its base. When its head is checked
out where the review opens, the work tree shows instead, with your changes not yet pushed; a branch
behind it shows its head. oso finds the worktree by the head branch's name; else, as work may be
pushed under another name (`git push origin fix:fix-v2`), by a branch that goes there or made the head
commit; else by one worktree being at that commit, and then says "checked out here by its commit
alone". Its commits are fetched from
the remote when this clone lacks them, moving none of your branches and leaving `FETCH_HEAD`
as it was; closing the review stops the fetch, and `g` asks `gh` again. Its comments go to the
session in the worktree its head is checked out in. A review you left before its head was in a worktree
reopens where it was; the echo area then names the worktree, and the review menu's `p` opens it there.

`|` shows the review as two panes that scroll together, each file whole, as ediff shows it: the
old file at the left and the new one at the right, one file after another with no hunk header,
side by side when the review's area is 104 columns wide or more, else one above the other. In
them only the current hunk is in strong colours with its changed words marked and a bar beside it
in the line numbers, the others muted, the bands running across the line numbers from one pane to
the other; `n` and `p` go to the other pane when the hunk has no line on this one's side. Shaded
rows (`░`) keep the panes lined up across from a line only the other side has; the cursor skips
them. A comment shows in the pane of its side, a hunk's in the new side's. `|` again, or
`q`, goes back to one window. Until you press `|`, a review shows as two panes side by side in an
area 104 columns wide or more and as one stream below 96, judged when the width changes; `C-u |`
goes back to that.

The gutter shows the files' line numbers: the old side's and the new side's in the one stream,
each pane its own side's. A changed line, one oso pairs with a line of the other side that shares
most of its words, is on a band of its own colour, beside its pair in the panes, its changed words
red on the old side and green on the new; a line that pairs with nothing is on a red or green
band. The hunk you are on is the current one, the first as the review opens: the header says
`diff 3/8`, with `accepted` or `viewed` once it is, then how many of your comments wait to be
sent, how many hunks are done and how many viewed, as
`diff 3/8 accepted · 1 to send · 2 done · 1 viewed`.
`n` and `p` show the hunk they go to a quarter of the window down.

## Source control

`C-x g` shows the git status of the current project, also from a review of it, as magit's: the
head, the untracked, unstaged and staged files, then the unpushed, unpulled and recent commits.
It runs git, so the project must be trusted.

Each heading and each file has an icon. Past a file's numbers, a bar says how large its change is
beside the largest one: filled for lines added, an outline for lines removed. A narrow window has
the numbers without the bars, and `[ui] marks = "text"` in `config.toml` turns icons and bars off.

| Key | Does |
|---|---|
| `TAB` | Show a file's hunks, or fold a section |
| `s` / `u` | Stage or unstage what point is on: a section, a file, a hunk, or a region's lines |
| `S` / `U` | Stage every change of tracked files, or unstage everything; `C-u S` stages the untracked files too, but never ignored ones |
| `k` | Discard it, after a question; a copy is kept for two weeks (`M-x git-discarded`) |
| `c` | The commit menu: `c` commit, `a` amend, `e` extend, `w` reword, and `f` fixup or `s` squash for the commit at point |
| `P` | The push menu: `p` where git pushes, `u` the upstream, `e` elsewhere; `- f` forces with a lease, after a question |
| `F` | The pull menu: `p` from where git pushes (refused with no push target: set `branch.NAME.pushRemote` or `remote.pushDefault`), `u` the upstream, `e` elsewhere, read as `REMOTE/BRANCH`; fast-forward only, `- r` rebases, `- m` merges |
| `C-c C-c` | Go on with a merge, rebase, cherry-pick, revert or `git am` that stopped |
| `C-c C-s` / `C-c C-k` | Skip the commit it stopped at, or abort it, after a question |
| `z` | The stash menu: `z` stash, `i` stash the staged changes alone, `x` stash keeping the staged ones, `a` apply, `p` pop, `k` drop the stash at point; `- u` takes untracked files (not with `i`) |
| `b` | The branch menu: `b` check out, `c` make and check out, `n` make, `m` rename, `k` delete |
| `m` | The merge menu: `m` merge a branch into this one with a merge commit, `s` squash it into the index for `c c` to commit; each asks first |
| `t` | The tag menu: `k` delete a tag here, `p` push one to a remote, `K` delete one from a remote; each asks first, naming the tag and the remote |
| `l` | The log menu: `l` the graph of the branch, `a` of every ref, `o` of another; `C-x v l` from anywhere |
| `N` | The pull request menu, through `gh`: `v` the branch's pull request, `k` its checks, `o` open it in the browser, `c` create one (`- d` a draft, `- b` into a base you name), `m` merge it, `l` the open ones, `i` the open issues (`C-x v i` from anywhere; there `w` starts a worktree session from one); `r` in a pull request's buffer, or on one in the list, reviews its changes |
| `f u` / `f a` | Fetch the upstream's remote, or every remote |
| `RET` | Visit the file, or review the commit at point |
| `d` / `=` | Review what point is in: the unstaged changes, the staged ones or the commit; elsewhere every uncommitted change |
| `$` | Show what git's runs wrote; `C-g` stops one |
| `g` / `q` / `?` | Read it again, leave it, list the keys |

`C-x v g` annotates the current file, as Emacs's `vc-annotate`: each line after the commit
that last changed it, its author, its date and its number, the line's text coloured by its age,
red the newest of the file's commits to blue the oldest. Unsaved and uncommitted lines say `uncommitted`. `C-u C-x v g`
annotates the file as a revision you name holds it. There `RET` goes to the line in the file,
`v` hides or shows the columns, `g` reads it again and `q` leaves it. Once you edit the file the
annotation is marked stale, and saving reads it again. `p` and `n` step to the previous and the
next revision of the file, following renames, `a` to the revision before the line's commit,
`j` to the line's commit and `w` back to your text; `l` shows the file's log from the line's
commit, following renames, as Emacs's `l` does, and `L` the line's commit in the repository's
graph; `d` or `=` reviews it for this file and `D` for all its files; `f` shows the file as the
line's commit holds it, read-only, at that line.

In the graph, `RET` reviews the commit at point, `w` copies its id, `a` shows every ref or the
branch again, `g` reads it again, `n` and `p` move a line, and `q` leaves it. `m` marks a commit,
and `RET` with two marked reviews the range; `c` checks out the branch on the line, `b` makes a
branch there, `t` a tag, `C` cherry-picks the marked commits or the one at point, and `V`
reverts it, asking first where it matters.

When a merge or a rebase stops on a conflict, the status says so under its head and lists the
files under Unmerged paths: resolve each ([Conflicts in a file](#conflicts-in-a-file)), `s`
stages it, and `C-c C-c` goes on. Commits run the
repository's hooks, with no time limit. A push, a pull or a fetch can ask for no
password or passphrase: set up a credential helper or `ssh-agent`, or push from a terminal.

### Patches and diff files

A `.diff`, `.patch` or `.rej` file opens in diff mode, and so does a file named for no mode
whose first lines are a unified diff's (`diff --git`, a `git format-patch` mail, or `---` above
`+++`). Each line takes its colour from how it starts, as a review's and the status's hunks
do, and the file opens read-only, so that its keys are letters:

| Key | Does |
|---|---|
| `n` / `p` | The next hunk, or this one's start and then the one before (`M-n` / `M-p` too) |
| `N` / `P` | The next file's header, or this one's and then the one before (`}` / `{`, `M-N` / `M-P` too) |
| `RET` / `o` | Visit the file this line changes, at its line (`C-c C-c` too); `C-u RET` the other side |
| `SPC` / `DEL` | Scroll |
| `<` / `>` | The start or the end |
| `q` / `?` | Leave it, list the keys |
| `C-x C-q` | Let it take typing, or make it read-only again |

`RET` on a removed line goes to the old file, on any other to the new. The file is looked for
under the diff's directory and then its project's root, with git's `a/` and `b/` and without
them; an absolute path is taken as written. When it is not there, the echo area says where it
looked. `M-x diff-mode` turns the mode on in any buffer.

### Conflicts in a file

A file that holds a whole conflict as git writes it, its upper marker, the middle one and the
lower one at line starts, opens in smerge-mode, as Emacs's: the modeline says `SMerge` after the
mode, the upper side takes the removed lines' band, a base (git's `diff3` style) the changed
lines' band, the lower side the added lines' band, and the markers the headers' band, their text
faded. It turns on too when a reload from disk or an undo brings a conflict back, and not in a
file that may hold secrets. Its keys are under `C-c ^`:

| Key | Does |
|---|---|
| `C-c ^ n` / `C-c ^ p` | The next conflict's upper marker, or this one's and then the one before |
| `C-c ^ u` / `C-c ^ l` | Keep the upper side, or the lower |
| `C-c ^ b` / `C-c ^ a` | Keep the base, or all of it with no markers |
| `C-c ^ RET` | Keep the side point is on |
| `C-c ^ C` | Join this conflict and the next one, the lines between going into each side |

A keep acts on the conflict each cursor is in, and one undo takes it back. The echo area says
what was kept and how many conflicts are left; after the last, the mode turns off and says to
save and stage the file, which `s` does in the status. oso never runs git for it.
`M-x smerge-mode` turns the mode off, or on in any buffer. In a CSV or TSV file these keys go before the one that sorts,
`C-c ^`, until no conflict is left; `M-x csv-sort` sorts all the same.

## What an agent in oso can do

A session oso started connects to oso without a question. Its `oso mcp` server gives it these
tools besides oso's editing ones:

| Tool | What it does |
|---|---|
| `session_list`, `session_state` | Read the sessions oso hosts and their states. |
| `session_start` | Start a session in the repository or one of its worktrees. Asks you first. |
| `start_worktree_session` | Start a session in a new worktree, with a brief. Asks you first. |
| `session_resume` | For a space's orchestrator: resume a stopped session of its space with its conversation, as `C-c a r` does, bringing it back first if it is archived. Asks you first. |
| `session_rename` | Rename its own session or one it started; a space's orchestrator also its space's sessions. Asks nothing, and the echo area says it. |
| `session_archive` | Archive a session it started; a space's orchestrator also its space's sessions, never an orchestrator or a pinned one. Its buffers close, as `archive_closes_buffers` says. A stopped session is archived with no question. One that runs is stopped first only when it is idle, done or ready for review and Claude Code says its process is idle, with no shell left running in the background; that stop asks you first. Its worktree is kept, and `A` under `Archived` brings the row back. |
| `session_wake` | For a space's orchestrator: choose which turn ends of a worker of its space wake it, as `session-wake` does. Asks nothing, and the echo area says it. The start tools take the same as `wake`. No agent turns wakes off or back on: `session-wakes-toggle` and `[sessions] wakes` are yours. |
| `session_report` | For a session another session started: file a report of its work. Asks nothing, and nothing in oso acts on it. oso adds what it saw itself: the changed files, and how each command the report names ended. Only the newest report is kept, until the session is archived. |
| `session_report_read` | For a space's orchestrator, and for the session that started the worker: read a worker's report and every command it ran, never what a command printed. A command that may hold a secret is given without its text. |
| `session_message` | For a space's orchestrator, to a worker of its space, and for a session, to one it started: write one message to a worker on opencode. A session on opencode also reaches a native worker on Claude Code so; two sessions on Claude Code use `SendMessage`. Asks nothing, but opencode asks you before a session on it uses the tool. It goes once the worker is idle and nothing of yours is in the way, below a line of oso's that says whose it is. While it waits it stands in the worker's queue, below your own messages, and `d` there drops it. It answers no question and allows no tool. |
| `session_answer` | For a space's orchestrator: allow or deny, once, the permission request a native worker of its space shows you, for the tools you list in `orchestrator-answers` (none by default). Asks nothing; the call's row and the echo area say who answered. |
| `space_add_repo` | For a space's orchestrator: add a repository's main checkout to its space, as the space menu's `a` does. Asks you first, unless the setting below allows it for a trusted repository oso already knows; any other always asks, and one oso does not trust joins restricted. Once it is trusted, oso types `/add-dir PATH` into the orchestrator and sends it once its turn ends, or resumes a native one with it, asking you nothing. |
| `worktree_list` | List the repository's worktrees, as `M-x worktree-list` does. Given a trusted repository's path as `repo`, that repository's. |
| `worktree_remove` | Remove a finished worktree of any repository oso trusts, under the same rules as `M-x worktree-remove`. A branch that has not landed, or a session of a space other than the agent's in it, asks you first. |
| `space_status` | Read the session's issue space: its repositories, their trust, the orchestrator's name, its sessions, and its pull requests with their state, base and whether they landed, never their titles. |
| `space_finish` | Ask you to finish an open space, its own or another, as `space-finish` does: its plan opens in front of you, the echo area naming the session. You may mark it with `m`; `x` or `y` asks the one question, which names the session too. `n`, `q`, killing the plan or showing another buffer in its place refuses the call, and the agent is told. A session never marks a worktree. A finish of the session's own space waits for its turn to end once you said `y`, and stops and archives it with the others. A permanent space is refused. |
| `space_pull_add` | For a space's orchestrator: add a pull request its space waits on, of a repository of the space, as `+` in `*pulls*` does. oso reads it once with `gh pr view`; it asks nothing and changes only oso's record. At most 10 a session an hour. No tool forgets one: `D` in `*pulls*` does. |
| `space_new` | Make a new space over one repository's main checkout, the caller's own if it names none, for what its description says, and start its orchestrator there, as `space-new` does but behind you: the space in front stays, and the new one shows in `*Spaces*` as made by that session. Asked as `space_add_repo` is: without asking only as `agents_start_without_asking` lets the session and for a repository oso already knows and trusts; one oso does not trust always asks and joins restricted. Its orchestrator is told the description as that session's words, not yours, and starts as a session that session started, so one made without asking asks you before each of its own starts. With `issue`, the space is linked to that issue as yours would be, the issue being that session's words. A space another space duplicates, as your `space-new` would ask about, is refused, naming it; with `duplicate`, you are always asked. A session makes at most 2 spaces an hour, and at most 4 spaces agents made are open at once. |
| `space_close` | Close an open space by its name, as `space-close` does: its idle sessions stop, its sessions are archived and their buffers closed, the space is archived, and its worktrees, branches, directory and conversations stay; `space-reopen` opens it again. Asks nothing; the echo area says which session closed which space. Refused, naming the session, while one of the space's sessions works, needs input, has text in its input box or still runs a shell in the background, and for a space you marked permanent. A session closing its own space closes it once its turn ends, checked again then; such a close is dropped if the turn does not end within 10 minutes, or if you turn the agent channel off or oso restarts. |
| `tell_person` | Tell you something you asked to be told, such as that a build has finished: see [Having an agent tell you something](#having-an-agent-tell-you-something). Asks nothing. |
| `draft_set` | Give back the commit message draft `C-c C-d` asked for. It goes in your message buffer; nothing is committed. |

A tool that starts a session, or adds a repository to a space, asks you in oso first. The question names the session that asks
and what would start. `y` allows it, `n` refuses it, and `?` shows the whole brief of a start. A refusal
holds for the same request for a minute. To let sessions you started start sessions without the question, see
[Session settings](#session-settings).

To stop a session that runs away, each session makes at most 30 calls a minute of the tools
that ask or change something. Past that, oso tells the agent how long to wait. Normal work,
even an orchestrator's round over a whole space, stays well under it, and nothing you do is
limited.

Claude Code run in a plain `M-x terminal`, or outside oso, is not a session. If you gave it
`oso mcp` as an MCP server yourself, it reaches oso only after `M-x agent-channel-start`, and
each connection asks you first.

A question an agent asks you never opens by itself: the header's chip says who asks,
`⚠ fix-login asks  C-c C-j`, and so does the echo area. `C-c C-j` goes to whatever waits
for you, an agent's question or a session that needs input, wherever you are (in a session's
conversation, that session's own request comes first; a terminal in char mode sends the key to its
program, and `M-x request-go` serves there). Press it again to go to the next: what you have not gone
to comes first, the longest waiting before the rest, then what you left unanswered. `C-g` puts a question off,
and it waits on; `n` refuses it. Of the session tools, it gets the reading ones, and
`move_to_space`.

### Having an agent tell you something

Ask for it in the conversation: "make the dist, and tell me when it has finished". Claude starts the work, waits for its end and then calls
oso's `tell_person`. You see it wherever you are in oso:

- **A sign** in the header of the window you are in: `✓ make-dist tells you  C-c C-j`, in blue, or `✗ make-dist failed  C-c C-j`. What waits for your answer comes first there; then the mark `✓ 1` beside it
  counts the sessions that told you something.
- **A line** in the echo area, or a toast: `make-dist says “The dist is ready, 14 min”`. It goes after five seconds or at your next key.
- **A block** at the end of its conversation, with its words.

`C-c C-j` goes there, once nothing waits for your answer. It asks nothing, so no key answers it. The sign goes once the block was in view for two seconds and you used oso shortly before it came, or since: a
conversation you left open while you were away still shows it when you are back. The block stays, without its ground, until the next turn.

If Claude's process ends by itself while something it started still runs in the background, nothing is left to tell you of that. oso says so in the same places:
`make-dist ended with work still running`. It says nothing of this when you stop the session, archive it, quit or restart oso.

Only sessions in oso's own view on Claude Code can do this so far. A session tells you at most six things an hour, and one a minute. A worker that an agent started tells that agent, unless you wrote to the worker yourself.
A sign that you had not seen is still there after `oso-restart`.

**Claude can forget,** or say "I will tell you" and wait for nothing. And what a session left running ends with oso: after you quit, nobody is there to tell you.

### Moving a session into a space

To move a Claude Code session started outside oso into one of oso's spaces, open the space in
oso, then tell the session "move to oso's space NAME". Its `move_to_space` asks you in oso: the
question names the session, the directory it runs in, and the repository it adds to the space
if the space does not have it yet. The repository must be one oso trusts.

On `y`, the session ends its turn and stops by itself where it runs. If it does not (on
Windows, or when its turn does not end, as at a permission prompt), type `/exit` there. Once
that process has ended, oso resumes the conversation in the same directory, in that space, as
`session-adopt` does (natively at the root of a project you trust), with your own settings:
flags the outside run had, such as `--model` or a permission mode, are not carried.
While oso waits, a buffer `*moving: NAME*` says so; kill it with `C-x k` to cancel. If the
process still runs after 5 minutes, or you close the space or stop trusting the repository
meanwhile, oso resumes nothing; use `session-adopt` once it has stopped.

## Writing for git and other programs in a terminal

`git commit`, `git rebase -i`, `crontab -e` and other programs start an editor and wait for it. In a terminal of oso's that editor
is the oso you are in, with nothing to set up. The file opens in the terminal's place, and the header says `*terminal* waits`.

| Key | Does |
|---|---|
| `C-c C-c` / `C-x #` | Save, and let the program go on. With several files, the next one opens |
| `C-c C-k` | Give up: `git` makes no commit, or stops the rebase where it is |
| `C-x C-s` | Save, and stay |
| `C-x k` | Ask: `y` done, `w` give up, `n` go on writing |

- **If you went elsewhere,** as while a long check ran before the commit, your keys stay where they are. oso says that the terminal waits, and the file is
  there when you come back to the terminal.
- **Saved as you typed it:** `[save]`'s cleaning, reindenting and formatting leave such a file alone. It gets a final newline.
- **In a commit's message** `M-p` brings back an earlier one, also one you gave up.
- **A rebase's list** is plain text: change `pick` to `squash`, or move lines. If it has `exec` lines, the echo area says how many, as being done runs them.
  After giving up midway, `git rebase --abort` undoes the rebase.
- **If the program goes first,** a file you changed stays open as an ordinary one. So do the other files that you changed when you give one up.
- **If the file is open already,** it is read again. With unsaved changes of yours it is not: a save then refuses to write over the program's text and says what
  you can do, and `M-x revert-buffer` takes that text.
- **`oso-restart` and `C-x C-c`** ask first. They end the wait as if you gave up; after a restart your words are in the new oso, unsaved.
- Inside `tmux`, and for another user with `sudo`, `vi` opens, as oso cannot tell that you are there. An agent's command that wants an
  editor fails at once, and never waits for you unseen.

oso sets `EDITOR` in its terminals. An `EDITOR` or `VISUAL` of your own wins: in your shell's startup file, or passed on with `[terminal] env`. So do git's own `GIT_EDITOR` and `core.editor`. With zsh, oso leaves it
alone if its own path has `vi` in it, as zsh would then read its command line with vi's keys; `*Messages*` says so.

From the floating terminal the file opens in the window beside it. Not tried yet: `crontab -e`, `sudo`, `vi` in `tmux`, and the key `C-g` with which Claude Code's own
interface opens your prompt in an editor, which should work the same way.

## Copying from a terminal

`C-c C-t` in a terminal freezes its screen and scrollback into a read-only copy, shown in its
place, as ghostel's copy mode does; the program keeps running meanwhile. The copy looks as the
terminal did, in its colors and at its width, and its header says `Copy`.

- Every text command works there: `C-s`, `M-s l`, `M-j`, the mark and `M-w`, which copies the
  region and goes back. `q`, `C-g`, `C-c C-t` or `C-c C-j` goes back; a typed key or `RET` goes
  back and is sent.
- `C-s` in a terminal enters it and searches its lines, as `M-s l` does: `RET` goes to the line
  picked and stays in the copy, `C-g` goes back to the terminal. `C-r` stays your shell's.
- `C-SPC` in a terminal enters it with the mark at the cursor, and a mouse drag with what you
  dragged over as the region.
- Links a program marks (OSC 8), such as `ls --hyperlink`'s file names, are underlined.
  `C-c RET` in a terminal enters the copy on the newest link on the screen and shows where it
  leads; in the copy, point on a link shows it and `C-c RET` opens it. With Command held, the
  pointer over a link shows where it leads, and a click opens a link already shown. A plain
  `https` link opens in the browser, and a `file:` link on this machine in the next window. Any
  other, such as an `http` one, is copied to the kill ring and the clipboard instead, and the
  echo area says why. `M-x terminal-copy-link` copies where a link leads.
- `C-c M-p` and `C-c M-n` go between prompts, and `C-a` to a prompt's input, where your shell
  marks its prompts. oso's shell integration does that: load it last in your shell's startup
  file, after a prompt theme such as starship.
  - bash, at the end of `~/.bashrc`: `[[ $TERM_PROGRAM == oso ]] && eval "$(oso shell-integration bash)"`
  - zsh, at the end of `~/.zshrc`: `[[ $TERM_PROGRAM == oso ]] && eval "$(oso shell-integration zsh)"`
  - fish, at the end of `config.fish`: `test "$TERM_PROGRAM" = oso; and oso shell-integration fish | source`
  - With `oso` not on your `PATH`, write the script once (`oso shell-integration bash > ~/.config/oso/oso.bash`)
    and load that file instead; write it again after updating oso.
- It also tells oso the directory your shell is in, which `C-x C-f` starts from.

## The floating terminal

`` C-` `` shows a terminal in a float over the windows, as Emacs's popterm does, and hides it
again. The first time, it starts your shell where `M-x terminal` would. Hidden, the program keeps
running, and the next `` C-` `` shows it as it was. It is 62% of the frame wide, at least 100
columns, and 62% high. While the Spaces pane is open, it is centred beside the pane and takes its
share of the columns there.

- Keys go to the program as in any terminal. `` C-` `` is oso's in every terminal, so the float
  always hides; `C-q` `` C-` `` sends it to the program.
- `C-M-p` in the float moves it to the top, the center or the bottom, at once. It shows there
  until oso quits, `oso-restart` included.
- Another key of oso's, such as `C-x b` or `M-x`, hides the float and does what it does in the
  window beneath. A click outside it hides it too.
- Copy mode (`C-c C-t`, `C-s` or `C-SPC`) stays in the float: the copy shows there in the
  terminal's place, and every text command works in it, isearch and `M-j` among them. Going
  back shows the terminal there again. `` C-` ``, a click outside it, or a key that shows another
  buffer or window leaves copy mode and hides the float. The window beneath is not touched.
- A click, a drag or the wheel in it goes to the terminal, as in a tiled one: to the program if
  it asks for the mouse, else a drag selects cells, and its release enters copy mode in the float
  with them as the region.
- When its shell exits, its buffer goes, and the echo area says how it ended. The next `` C-` ``
  starts another if none is left.
- `C-~` shows it and types `cd` to the directory of the buffer you were in, quoted, and `RET`
  (from a terminal, the directory that terminal started in). It types nothing while a program
  runs there or reads a password, where your shell marks its prompt (OSC 133) and something may be
  typed there, or for a shell other than sh, bash, zsh, fish, dash or ksh; the echo area says why.
  Without such marks oso cannot tell what is typed, so clear a half-typed line first.
- ``C-M-` `` shows the same terminal in a window below the whole frame, 30% of its height, and
  ``C-M-` `` again deletes it. Any of the three keys hides it wherever it shows.
- The buffer is `*float-terminal*`. `C-x b` shows it in a window; `M-x terminal` never switches
  to it.

### Several floating terminals

- `C-u` `` C-` `` starts another floating terminal and asks for its name. `RET` takes the next
  free number, `*float-terminal*<2>`; `build` names it `*float-terminal*<build>`. `C-u` works on
  `C-~` and ``C-M-` `` too. From inside a terminal, `C-u` goes to the program, so use it from
  another buffer or with `M-x`.
- With several and none showing, `` C-` `` asks which one to show. The prompt lists them by
  name, `1` for `*float-terminal*`, with the one shown last first, so `` C-` `` `RET` shows it
  again. `C-~` and ``C-M-` `` ask the same way. Each row says `running` or when you last used
  it, its directory, and, while something runs, the title its program set, in quotes.
- `M-x terminal-float-find` always asks.
- `C-c C-n` and `C-c C-p` in the float show the next and the previous one in its place, in the
  order they were made, and around. In a tiled terminal they stay the program's keys. With
  `M-x terminal-float-next` or `terminal-float-previous`, the one in the window below the frame
  gives way too, and with none showing, the one after or before the last one shown shows.
- They all show at the same place, which `C-M-p` moves. When one ends, the others stay.
- Each space has its own floating terminals, and so do spaces off. In a space, the first is
  `*float-terminal: SPACE*`, after the space's name, and the next `*float-terminal: SPACE*<2>`.
  Switching spaces hides the float; `` C-` `` there lists only that space's. `C-x b` still
  reaches every one.
- Closing or finishing a space ends none of its shells: its floating terminals go on as ordinary
  terminals, which `C-x b` reaches. A finish's plan lists them as kept.

## Shell commands

`M-!` runs a shell command, as Emacs's `shell-command` does, from any buffer: a file, a dired
listing, `*scratch*`. The prompt names the directory it runs in, `Shell command in ~/src/oso: `,
which is the buffer's (a terminal's is the one it started in). It runs as `$SHELL -c COMMAND`,
your `[terminal] shell` if you set one, with no input and no terminal, its errors mixed with its
output in the order written.

- oso keeps working while it runs. The echo area counts the seconds, and `C-g` stops it once
  nothing else takes the `C-g`; a second `C-g` kills it at once.
- One line of output is said in the echo area, with `(exit N)` after it if it failed. Longer
  output is shown in `*Shell Command Output*` in another window, where `q` closes the window.
- `C-u M-!` puts the output in at each cursor instead, in one undo step, and refuses a read-only
  buffer.
- `M-&`, or a command that ends in `&`, runs in the background: its output streams into
  `*Async Shell Command*`, shown in another window, which says how it ended. `C-c C-c` there
  interrupts it, and `C-x k` asks before ending it. Another `M-&` while one runs there asks
  whether to use a new buffer. At most 8 run at once, a Justfile's recipes and a session's `!` commands among them.
- When a command ends, a dired listing of its directory is listed again.
- `C-x C-c` and `oso-restart` name the commands that run, and end them. A command that asks for
  a password fails at once, as there is no terminal to ask on: run it in `M-x terminal`.
- Agents never run a shell command through oso, nor read its output buffers. Only a session's `!` command's output goes to
  that session, with your message.
- Not on Windows yet.

## Running a build or tests

`C-x p c` runs a command at the root of the buffer's project, such as `just ci` or `cargo test`, and `` C-x ` `` then goes to
its errors one by one, as Emacs's `compile` and `next-error` do. In a session's buffer the command runs in the
session's worktree, so you can check what an agent wrote. `C-c c` opens a menu of all of it:

| Key | What it does |
|---|---|
| `C-c c c`, `C-x p c` | Run a command, typed or picked among those that ran here before; an empty answer runs the last one, `C-u` runs it in the buffer's own directory |
| `C-c c t` | Run the test at the cursor, or the one above it; in a justfile or a makefile, the recipe or the target at the cursor |
| `C-c c f`, `C-c c a` | Run the tests of the file, or all of them |
| `C-c c s` | Run the last tests again at each save, or no more |
| `C-c c r` | Run the last command again; with `C-u`, edit it first |
| `C-c c k` | Stop the run; asked twice, kill it at once |
| `C-c c v` | Show what the run wrote, or the tests that failed in it |
| `C-c c m` | Give the last run to an agent session, with your next message there; `m` in the run's buffers does the same |
| `` C-x ` ``, `C-c c n` | Go to the next error |
| `C-c c p`, `C-c c 1` | Go to the previous error, or to the first |
| `C-u RET` in `*run: NAME*` | Choose again between files of one name |
| `C-c c l` | List the errors and warnings, with a preview, and go to the one you pick |
| `M-g n`, `M-g p` | After a run that failed, the next or previous error; else the next or previous diagnostic of the language server |

- The command runs as `M-&`'s does (see [Shell commands](#shell-commands)), on the files as they are on disk.
- **The prompt lists** the project's last 20 commands, the newest first. What you type runs as you typed it, even while rows
  match: `C-n` moves to a row. oso forgets them when it ends; `oso-restart` keeps them. It never lists one that you yanked a secret into.
- **In a project you trust,** the commands that its files name come below: the recipes of a `justfile`, the targets of a
  `Makefile`, the scripts of `package.json`, and the build and tests of cargo, go, swift, cabal, stack and dune. The row is just what runs. For dune it is `_opam/bin/dune`
  if the project has a switch of its own, else the `dune` on `PATH`. In another project oso reads none of these files, and the prompt says that `M-x trust-project` lists more.
- **In a justfile or a makefile** of a project you trust, `C-c c t` runs the recipe or the target that the cursor is in, or on the comment right above.
  The first time for each one oso shows the command, such as `just ci`, and `RET` runs it. Then the key runs it at once, a `deploy` too, until oso ends or restarts.
  Only what `C-c c c` lists there runs: no private recipe, and none that needs an argument. Between two recipes nothing runs.
- **Tests** of Rust, Go, Python, Ruby, JavaScript, Dart, Swift, Haskell, Java, Kotlin and C or C++ run by those languages' own tools, only in a project you trust. The first time in a project oso shows the command, a
  long one on several lines with what it may download below, and `RET` runs it; `C-u C-c c t` always shows it. With no test at the cursor or above it, the test command that ran last runs
  again, so you can mend the code and press `C-c c t` there. The end says what ran: `a::tests::adds passed`, `2 failed, 14 passed`
  or `No test ran: 1 ignored`. In Rust a file's tests are those whose path has the file's module, so those of `ba::x` run with `a`'s.
- **Tests at each save:** after a test ran, `C-c c s` turns it on for the project, and the header says `tests on save`. Each save of yours there
  then runs the last test command again. Files saved together run it once, and a save during the run starts it anew. While another file has unsaved
  edits, nothing runs and oso names the file. `C-c c s` again turns it off, and so does the end or a restart of oso. An agent's save runs nothing, but your
  next save runs what an agent wrote in the project, perhaps before you looked at it: leave it off while one works there.
- **Python's tests** run by `pytest` if the project's `.venv` has it, else by `unittest`. The Python is `.venv/bin/python` in the
  project's root, or `python3` from `PATH` where there is no `.venv`. If others can change it, oso says so and runs nothing.
  A worktree with no `.venv` uses its main repository's, which you must trust too: **the packages there may be another branch's.**
- **Ruby's tests** run by `rspec` for a `_spec.rb` file, else by `ruby` and, for all of them, `rake test`; with a `Gemfile.lock`, by
  `bundle exec`. Rails' own `bin/rails test` is not used.
- **JavaScript's and TypeScript's tests** run by what the `test` script of `package.json` names: `node --test`, `vitest` or `jest`. With
  more in the script, oso says that it does not know it, and `C-c c c` runs it. If it is `node --test` with files, `C-c c a` runs
  nothing. vitest and jest are the project's own, in `node_modules/.bin`; if others can change one, oso says so and runs nothing.
  **vitest also runs other files whose path holds this file's path,** as `sub/a.test.js` for `a.test.js`; the end says how many files ran.
- **Dart's tests** run by `dart test` of the SDK that Dart's server uses, and a Flutter package's by its `flutter test`. Both may get the
  package's dependencies first, as the prompt says. Files in `integration_test/` are not run: oso says so, and `C-c c c` runs a command.
- **A Swift package's tests**, XCTest's and Swift Testing's, run by `swift test`, which may get the package's dependencies first. The
  file must be in `Tests/TARGET/`. A test with its name in backquotes is not run at the cursor: `C-c c f` runs the file. Stopping
  can take up to 30 s, as `swift` ends the tests itself; **stop it a second time, and a test that hangs may go on without it.** So may
  one of a `swift test` that you typed, or that a recipe runs. The tests of an Xcode project with no `Package.swift` are not run.
- **A Gradle project's tests**, in Java and Kotlin, run by the project's own `./gradlew`, or by `gradle` from `PATH` where there is none. **`./gradlew`
  may download the Gradle that the project names;** the first prompt says so. If others can change it, oso says so and runs nothing. The file must be in
  `src/test/`, and Gradle must be 7.6 or newer. oso adds a small script of its own, so that Gradle says why a test failed. Gradle's background process
  ends after 10 idle minutes. Tests of an Android app are not run here: `C-c c c` runs a command.
- **A Maven project's tests**, in Java and Kotlin, run by the project's own `./mvnw`, or by `mvn` from `PATH` where there is none, as Gradle's do. `./mvnw`
  may download the Maven that the project names. The parts of the project that the file's part needs are built first. With `C-c c a`, a
  part that needs one whose tests failed is left out. A Kotlin test whose
  name has other signs than letters, digits, `_`, `$` and blanks does not run at the cursor: `C-c c f` runs the file.
- **The tests of a CMake project**, for C and C++, run by `C-c c a`: `cmake --build build`, then `ctest` if that went well. The project must be
  set up first, as with `cmake -B build`; oso says so if it is not. The build may have any name, such as `cmake-build-debug`, and be in the
  project's directory, in `build/` or in `out/build/`. **With several, oso lists them;** the selected one shows its kind, such as `Debug`. `RET` runs it, and
  `C-c c a` then runs the same one until oso ends. `C-u C-c c a` shows the list again. One that was copied or renamed is left out. A build may get what the project depends on. The name of a
  test is only in CMake's files, so none runs at the cursor or by its file. A failure has a place if the test's program wrote one. A
  build with several configurations, as Xcode's, runs nothing here: `C-c c c` runs a command.
- **Haskell's tests**, hspec's, tasty's and HUnit's, run by `stack test` where a `stack.yaml` is, else by `cabal test`. Both may get
  packages first, and `stack` a compiler, as the prompt says. `C-c c f` runs **the whole test suite that the file is in,** as neither tool runs
  one file; if the `.cabal` file does not tell which suite that is, oso says so, and `C-c c a` runs them all. With a `package.yaml` and no `.cabal` file yet, only
  `C-c c a` runs: Stack makes the file as it builds, and then the others run too. A test at the cursor
  runs by its name and those of the groups around it in the file, in a suite of hspec or tasty alone; HUnit cannot run one.
- **A dune project's tests**, for OCaml, run by `dune test`, with the project's own `dune` if it has a switch in `_opam`. oso reads what alcotest, OUnit2 and inline
  tests (`let%test`, `let%expect_test`) tell. `C-c c t` runs one test of alcotest's alone, if its group is a list that is written out and the `dune` file
  gives the test no `deps` or `action`. For all others it runs **the whole file, or the whole library of an inline test,** as `C-c c f` does: dune runs no single test. With a dune
  older than 3.22 it is the file's directory. dune may get packages first, if the project uses it for that. It says nothing of tests that pass, so the end may say `The tests passed, and told no counts`. Where a test's expected output
  changed, oso shows the difference; `dune promote`, which you type, writes the new one into your files.
- **Your own commands** can take the place of these: see [Your own test commands](#your-own-test-commands).
- **A test whose name is made as it runs,** such as `it "each #{n}"`, is not run at the cursor: oso says so, and `C-c c f` runs the file.
- **When tests end,** `*tests: NAME*` takes the output's place: how many failed and passed, and of each test that failed its name,
  its place and the first 8 lines of why. There `n` and `p` go by the tests, and the code beside follows; `RET` goes to the code,
  `o` shows the whole output at that test, and `o` again comes back, `g` runs the tests again, and `q` closes the window and puts
  the code back where it was. A failure opens it if it is closed and you are in that project; tests that all pass open nothing. An
  output in which you moved the cursor stays. If the tests did not build, the output shows the errors.
- **With unsaved edits** in files of the project, oso asks once before the run: `y` saves them all and then runs, `n` runs
  with what is on disk, and `C-g` runs nothing. If a file cannot be saved, nothing runs, and oso says which one. A file
  that changed on disk is not saved over: `C-x s` asks about it.
- Its output streams into `*run: NAME*` beside, which keeps the last 8 MiB. There `n` and `p` go by the lines that
  name a place in a file, warnings too, `RET` opens it, `g` runs again, `C-c C-k` stops the run and `q` closes the window.
- While a command runs, the header says how long: `run 0:42`. Once it wrote nothing for 5 minutes it says that too, `run 12:42, no output for 5 min`:
  it may hang, or work without a word, and oso stops nothing. If it fails, the header says `✗ 3 errors`, or
  `✗ 2 failed` of tests, until you look at the output or run again; a web page's header says that too, without the time. A
  pass is only said once, as it ends.
- **To have an agent mend what failed,** press `m` in `*run: NAME*` or `*tests: NAME*`, or `C-c c m` anywhere, and pick a session. The run
  stands in its conversation: how many tests failed and passed and those that failed, or a build's errors; with `C-u` all that it wrote. Write your message,
  and it goes along. The row under your text says so, `d` on the run's lines takes it out, and `+` puts it in. One that may hold a secret
  waits for that `+`; some secrets do not look like one, so read before you send. Agents cannot ask for a run, and a session in a terminal cannot take one.
- An error is a place such as `src/a.rs:12:5`. `` C-x ` `` passes over warnings, notes, and files that are not in the project;
  `RET` opens those too. `M-,` goes back.
- The calls that led to one failure, such as a Python traceback, are one error: `` C-x ` `` goes to the call in your project
  nearest the failure, and `RET` opens any of them.
- After you edit an open file, `` C-x ` `` still goes to the right line. If oso cannot tell where the line is now, as another
  program changed the file, it goes to the line the run named and says `changed since the run`.
- Some tools name a file with no directory. oso then looks for it among the project's files, and asks you which one if
  several have that name. It takes the one you picked from then on, until oso ends or you pick
  another with `C-u RET` on the name in `*run: NAME*`.
- `M-g n` and `M-g p` go by the diagnostics again once a run passes, while one goes on, or after you pick one in `M-g d`'s list.
- One command runs for a project, and 4 in all; a worktree is a project of its own. The same command again stops the one
  before; another one asks.
- `C-x C-c` and `oso-restart` name a run that goes on, and end it. After `oso-restart` the last command is still there for `C-c c r`,
  and the tests run without showing their command again; what the runs wrote is gone. When oso ends, all of it is forgotten.
- Agents never start a run through oso, nor read what it wrote. A run has your rights: what an agent wrote runs as your
  own code does.

### Your own test commands

In `config.toml` you can say what runs the tests of a language or of one project, and what builds it:

```toml
[run]
env = ["JAVA_HOME"]               # more variables that every run gets from oso, by name

[run.tests.python]                # in place of oso's own command
at-point = ["pytest", "-x", "{file}::{test}"]
file = ["pytest", "{file}"]
all = ["pytest"]
reads = "pytest"                  # whose output it is, so that oso can count

[run.projects."~/src/shop"]       # one project and its worktrees; it goes before the language's
compile = "just ci"               # as you type it; a row in the prompt of `C-c c c`
all = ["just", "test"]
```

- Name only what you want to change. The languages have the names of `[modes]`, such as `rust`, `go`, `typescript` or `java`.
- `{file}` is the file's path from the project's root, where the command runs. `{test}` is the test's name with the modules or classes
  around it in the file, such as `Sums::test_adds`, in Java and Kotlin `SumsTest$Inner.adds` with no package. `at-point` needs a `{test}` and `file` a `{file}`.
- `C-c c t` works in the languages whose tests oso finds: Rust, Go, Python, Ruby, JavaScript, TypeScript, Dart, Swift, Haskell, OCaml, Java and Kotlin. In others `C-c c f` and
  `C-c c a` do.
- The words go to the program as they are, with no shell. The program is a name on `PATH` or a whole path outside the project, not
  the project's own `./gradlew` or `./mvnw`, which oso takes by itself. It runs only in a project you trust, and oso shows it the first time.
- **`reads`** is `cargo`, `unittest`, `pytest`, `rspec`, `minitest` or `xcodebuild`, with its usual output, for `unittest` with `-v`. Without it `` C-x ` `` still
  goes to the errors and oso says how the run ended, but it does not count the tests or list those that failed.
- **An Xcode project's tests** run only by such a command, as oso does not choose a scheme or a device. For an app `Shop` with the test target `ShopTests`:

  ```toml
  [run.projects."~/src/shop"]
  all = ["xcodebuild", "test", "-scheme", "Shop", "-destination", "platform=macOS"]
  at-point = ["xcodebuild", "test", "-scheme", "Shop", "-destination", "platform=macOS", "-only-testing:ShopTests/{test}"]
  reads = "xcodebuild"
  ```

  It runs at the project's root; if the `.xcodeproj` is further down, add `-project` and its path. A test with arguments cannot be run alone. A device other than the Mac may start a simulator.
- **A variable in `env` goes to the tests of every project you trust,** and to what you type at `C-c c c`. Name no secret there that
  they should not see.

## Debugging a program

oso runs a program under a debugger, stops it at your breakpoints and steps through it: Rust, C, C++, Swift,
Objective-C, Go and Python, on macOS and Linux. It uses the `lldb-dap` that comes with Xcode, its Command Line Tools or LLDB, for Go
`dlv`, for Python debugpy, and installs nothing. It was tried with a real debugger on macOS only; on Linux its tests use a stand-in.

- `C-c b` opens the debugger's menu. `d` asks for the program, such as `target/debug/shop --port 80`, and then for the command
  that builds it. The last command you ran for the project is filled in. The program starts once the build passed.
- **For a Go program, type `go run` as in a shell,** such as `go run ./cmd/shop --port 80`, or `cd tools/x && go run .` for another directory. oso builds it and debugs the program. This was tried with delve 1.28.0 on a Mac, and on Linux with a stand-in only.
  - It needs `dlv`, delve: `go install github.com/go-delve/delve/cmd/dlv@latest`. oso installs none. It takes the one of `[debug] dlv` (below), of `PATH` or of `~/go/bin`.
  - `C-c b t` debugs the test at the cursor, by `go test -run '^TestAdd$' ./cart`, and oso says how it did as it ends. You can type such a line too, for the tests of one package.
  - Before the package `-race`, `-tags` and `-mod` can stand. For anything else build the program with a command and name it.
  - **The first build takes longer,** as Go builds the parts of its library that the program uses anew without optimizing them. It keeps them in its cache: about 30 MB for a small program and 55 MB with its tests, and more for a large one. `go clean -cache` empties it.
  - A panic that ends the program stops it, and the window shows the panic's words. `C-c b p` turns that off. One that the program recovers from does not stop it.
  - `C-c b e` looks at names, fields and indexes. `C-c b x` can call a function, with `call` before it: `call total(items)`. Go leaves a function out of the program that nothing in it calls, and then it cannot be called here either.
  - The threads of `t` are Go's goroutines, about 1,000 of them at most.
  - Delve makes a small settings file in your home the first time, `~/.dlv/config.yml` on a Mac, and counts its use in Go's telemetry folder there, as `go` does. Nothing of that is sent unless you turned it on with `go telemetry on`.
- **For a Python program, type `python` as in a shell,** such as `python main.py --port 80` or `python -m shop`, or `cd tools/x && python main.py` for another directory. Nothing is built.
  - It needs debugpy, the program `debugpy-adapter`: `pipx install debugpy` or `uv tool install debugpy`. oso installs none. It takes the one of `[debug] debugpy` (below), of `PATH` or of `~/.local/bin`, and never one in the project's environment. Your project needs none.
  - The project's own Python runs it: its `.venv`, else `python3` on your `PATH`.
  - **`uv run main.py`, `uv run -m shop` and `poetry run python main.py` work too.** The tool first makes the environment ready, which shows as a build does. As in a terminal, `uv run` can fetch packages or a Python, change `uv.lock` and run what packages run as they are built; `--locked` leaves the lock, `--no-sync` the environment and `--offline` the network alone.
    - A file with its own list of packages (`# /// script`) gets its own environment with `uv run main.py`, and not with `uv run python main.py`.
    - Poetry installs nothing by itself: run `poetry install` before, or the program stops at its first missing `import`.
    - Flags such as `--with` or `--python`, and commands of the project's as in `uv run serve`, are refused. Name the module instead: `uv run -m shop`.
    - oso finds `uv` and `poetry` on your `PATH`, or else in `~/.local/bin`. uv was tried at 0.11.21, without a network; Poetry was tried only with a stand-in.
  - Before the file `-X dev`, `-W`, `-B`, `-O`, `-OO`, `-u` and `-b` can stand.
  - **Showing values runs code of your program.** A value of a class of yours shows by its `__repr__`, at every stop, and opening one runs its properties. A `__repr__` that prints or changes something does so then. If one hangs, `C-c b k` ends the program after about 10 seconds.
  - `C-c b e` looks at names, fields and indexes, such as `cart.items[0].price`. For anything else, as a call, there is `C-c b x`.
  - An exception that nothing catches stops the program, and the window shows it. `C-c b p` turns that off.
  - `C-c b t` debugs the test at the cursor by pytest or unittest, whichever `C-c c t` would take, and oso says how it did as it ends. It stops where an exception leaves your code too, as the one that fails the test. It goes on at one by which a test is skipped or expected to fail: `Skipped`, `XFailed` and `SkipTest`, also a class of your own with such a name.
  - Programs that yours starts run as ever, and stop at no breakpoint.
- **For a Rust program, type `cargo run` as in a shell,** such as `cargo run --bin shop -- --port 80`. oso builds it with full debug
  information and debugs what cargo built, and asks for no command. It takes `--bin`, `--example`, `-p`, `--features`, `--all-features`,
  `--no-default-features`, `--release`, `--profile`, `--locked`, `--offline` and `--frozen`. For a package further down, type `cd tools/x &&` before it. If the package has
  several programs, name one with `--bin`.
- **The prompt lists the project's Rust programs** as such lines, those of your file's package first. `C-n` goes to one and `RET` debugs it; `TAB` takes the
  line to add arguments after `--`. A pattern of members that has more than `*` in it is not followed, and neither is a member that is one only as a dependency by path.
- **`t` debugs the test at the cursor** of a Rust file, the one that `C-c c t` would run, also if it is marked `#[ignore]`. The first time in a project the whole line shows, such as
  `cargo test --lib -- cart::tests::adds --exact --include-ignored`, and `RET` debugs it, unless you ran the project's tests with cargo before; `C-u C-c b t` always shows it. It stops only at breakpoints, and oso says so if none is set. As it ends oso says `cart::tests::adds passed`,
  `failed` or `No test ran`. You can type such a line after `C-c b d` too, if it comes to one program of tests. Tests in documentation and those of a crate of procedural macros are
  not debugged.
- The program gets `CARGO_MANIFEST_DIR` as from cargo, and nothing else that `cargo run` or `cargo test` would give it, such as the variables of `[env]` in `.cargo/config.toml`. A `runner` there is not
  used either. The program's output says so for the project's own settings, but not for those in your `~/.cargo`.
- **Rust's values show in their row as Rust has them:** a `String` or a path as its text, an enum as its variant, `Some("seen")`, and a list by its length and its first items,
  `size=3  [1, 2, 3]`: a `Vec`, a `VecDeque`, a slice or an array. A row has at most eight items, and `…` stands for the rest. A list of structs shows its length alone, and so does a map.
  A variable that the program has not set yet shows as `not known` if its length cannot be right; else it can show anything.
  **`RET` on a list opens it to its items,** `[0]`, `[1]` and so on. An enum opens to raw parts, `$variants$`. Where oso is not sure which variant an enum is, it says so and names those it can be, `not known: Minus or Zero`. A `u8` in an enum shows as a character. For this LLDB loads the formatters that come with your Rust
  toolchain, which oso finds with the `rustc` on your `PATH`. Without them the values show as raw parts, and the program's output says why.
- **The project must be trusted** (`M-x trust-project`), and the program a file in it.
- If the build did not write the program, oso asks once whether it was built from the files as they are now. With `n` it
  starts, but stops at no breakpoint.
- When the program stops, the cursor goes to the line, if you are in a file of the project then. `n` goes to the next line, `s`
  into the call, `f` out of it, `c` on to the next stop, and `z` stops a program that runs. The menu stays open for these, as one
  line at the bottom; `?` shows all of it.
- The line where the program stands has a band and an arrow. The arrow is yellow, or red if the line has a breakpoint.
- The header says how long the program has run, `debug 0:42`, and `stopped` while it stands. If you are elsewhere when it stops,
  oso tells you, and the header says where, `stopped: total.rs:31`, whatever window you go to. oso does not go there by itself.
- **A window beside the code shows the calls** that led to where the program stands. It opens at the first stop. In it `n`, `s`, `f`,
  `c` and `z` step with no prefix, `RET` goes to a call, and `u` and `j` go to the caller and back, as `C-c b u` and `C-c b j` do from
  the code. The caller's line gets a grey band.
- Calls outside your project share one row there. `RET` on it shows them, and hides them again.
- **Below the calls are the variables** of the call you look at. `RET` or `TAB` on one with `▸` opens it, and on `more…` shows the next 100.
  What you opened stays open as you step. A yellow `*` marks a value that changed since the last stop.
- **Values stand behind the lines too,** dim, as `sum = 42`: each behind the line that declares the variable, and those that the line where the program stands names, behind that line. A yellow `*` marks one that changed since the last stop.
  They are those of the call you look at, and nothing of the program runs for them. A value that has no text of its own, as a struct has, shows in the debugger's window alone, and lines further down show none, as a variable not set yet can hold anything.
  `C-c b h` turns them off, and on again.
- **`C-c b e` shows the value of the name under the cursor,** or of what you selected: with the cursor on `price` in `cart.price`, that of
  `cart.price`. It only looks and runs nothing of the program, but for a property in Python. The value gets a row below the variables and is looked at again at each stop.
  If the debugger's window is not on the screen, it shows at the bottom. In that window `e` does the same for the variable of the line.
- **`C-c b x` works out an expression that you type,** such as `total * 2`. This can run the program's code and change what it holds, so it happens
  only when you press the key. At the next stop its row is dim: `g` on it works it out again. Until the answer is there, the program takes no step;
  `C-c b k` ends one that hangs. In our trials LLDB gave up each one that took longer than about 0.7 s: the row then says `not known: Expression execution was interrupted`, and the program can go on.
- `d` takes the row of either away. There are ten at most.
- In a Rust program LLDB reads an expression as C++. In a trial sums, comparisons and plain functions worked, and methods such as `.len()` did not.
- `t` in that window lists the program's threads. `RET` on one shows its calls and variables, and the steps are then for it, until the
  program stops again.
- A value shows as the type that the code declares. In C++, Objective-C and Swift a pointer to a base type shows without the parts that the real type adds. A list, such as a `std::vector` or
  a Swift array, says how many items it has, and `RET` opens it to them. In Objective-C an item shows its value behind its address, as `@"two"`, or the name of its class. If an inner variable has the same name as a list, `RET` opens the list to raw parts. In a Swift function for any type a value shows as an address alone. `real-types` below shows all of these. oso has LLDB not look for the real type: in a test with a C program, that look left the program hanging in 3 of
  3 starts once another thread's variables were opened, and without it in 0 of 3. The likely reason, not seen directly, is that LLDB lets the program run for a moment.
- `q` closes that window, and it stays closed until the next start. `C-c b v` shows it again. If your other windows all show a
  session, a terminal or a page, it opens only with `C-c b v`, below the code. `o` in it shows what the program printed, and `o` there
  goes back.
- `C-c b o` shows what the program printed. It opens by itself only when the program failed, and for a program in a terminal (below) only when the debugger did. `k` ends the program, and so does
  killing that buffer.
- **For a program that reads keys or draws on the screen, use `C-c b D`.** It asks as `d` does and runs the program in a terminal beside the code, where its output would stand. Without it a program has no input.
  - Go there with `C-x o` or a click, and type as in any terminal. When the program stops, the cursor comes back to the code, and the window with the calls and the values opens below it.
  - **`^C` stops the program in the debugger,** and the program does not get it, so you cannot try its own answer to `^C` there. If it reads single keys, `^C` is a key as any other.
    **In Python the program gets it,** as `KeyboardInterrupt`, as in any terminal. If nothing catches it, the program ends, and the debugger does not stop there.
  - **If you stop a program by `^C` or `C-c b z` while it waits for input,** macOS can break off its read. Many programs, those in C among them, then take it that the input has ended. A breakpoint does not do that.
  - A program is told that its terminal has another size only if it listens for that, as those do that draw on the whole screen. While it stands it is told later.
  - oso remembers the line until it ends: `C-c b d` starts it in a terminal again and says so, and `C-u C-c b d` starts it without one.
  - While it runs, `C-c b o` shows its terminal. Closing that ends the program. Its last screen stays until the next start. After a Python program's terminal was closed, oso can ask for some 10 seconds whether to end that program before it starts the next: answer `y`.
  - If a program has not begun after 5 seconds, oso says so. `C-c b k` ends the start. If a Python program cannot begin there, as with too old a Python, the terminal says why, and its debugger gives up only after a minute.
  - If oso itself crashes, the program can run on for a while. In our one trial it and the debugger had ended by themselves after about 20 seconds. If they stay longer, end the program and `lldb-dap` in the Activity Monitor.
  - This is for Rust, C, C++, Objective-C and Swift on a Mac so far, for Python on Linux too, and not for tests. Python's was tried with a real debugpy on a Mac only, and not with `uv run`, `poetry run` or pyenv. A program that is signed to allow no debugger cannot be debugged, and oso says so.
- **The variables of your shell are not passed to the program,** unless you name them for its project (below).
- **A breakpoint that is not placed is a ring,** not a dot. Rest the cursor on its line to read why. If you changed the line since the
  build, the next build places it.
- One program runs for a project, and two in all. `C-x C-c` and `oso-restart` name one that is debugged, and end it.
- macOS may ask for an administrator's password the first time. That is macOS, not oso.
- Agents never start, step or read a program under the debugger. You can hand one what you see, by `@stack` and `@variables` in a
  session's message. The program has your rights, as a run does.

### Settings of the debugger

In `config.toml`, from the next start of a program:

```toml
[debug]
lldb-dap = "~/llvm/bin/lldb-dap"      # in place of the one that oso finds
dlv = "~/go/bin/dlv"                  # the same for Go programs
debugpy = "~/py/bin/debugpy-adapter"  # the same for Python programs

[debug.projects."~/src/shop"]         # one project and its worktrees
env = ["DATABASE_URL"]                # variables of your shell that its programs get, by name
real-types = true                     # LLDB looks for the real type of values
```

- **`lldb-dap`**, **`dlv`** and **`debugpy`** must lie outside the project. If oso cannot take the one it needs, nothing starts, and oso takes no other instead. Of `lldb-dap` only the one of Apple's tools was tried with oso, of `dlv` 1.28.0 and of `debugpy` 1.8.23, with programs of Python 3.14.6 and 3.15.2.
- **`env`** takes names, not values. Code in the project can read them, also what an agent wrote there. The output says which ones the program got. `PATH`, `LD_…` and `DYLD_…` are not passed. With a Python program its debugger gets them too, so a `PYTHONPATH` counts for both.
- **`real-types`** can leave the program hanging once you open another thread's variables. Without it a value shows as the type that the code declares.

## Breakpoints

- `C-c b b` sets a breakpoint on the cursor's line, or takes it away. With several cursors it sets one on each line, or
  takes all away if each line has one. A red dot beside the line shows it.
- A breakpoint stays with its line while you edit, undo, or read the file again. It stays when you kill the buffer too, and is
  there when you open the file again.
- **oso keeps them when it ends,** but not those of a file whose name may hold secrets. They stop a program also in files that are not open.
- If a file was changed while oso did not have it open, a breakpoint goes along with its line. If oso does not find the line nearby, the
  breakpoint stays at its line number as a ring, and no program stops there. `C-c b b` takes it away, and once more sets it on the line as it is now.
- **A Rust program stops at a panic,** before anything is unwound, so you can look at the calls and the values that led to it. It stops at one that the program would catch too, as in a `#[should_panic]` test. The panic's message is in the program's output.
  `C-c b p` asks for a kind and turns it on or off: Rust panics, Go panics, Python exceptions, C++ exceptions, Objective-C exceptions or Swift errors. The last three stop the program where they are thrown, and are off when oso starts, as many programs throw and catch as they work. The choice is for every project, counts at once in a program that runs, and is not kept when oso ends.
- **`C-c b i` stops there only if a condition holds,** such as `i == 5`. The line gets a breakpoint if it has none, and shows `if i == 5`, dim, at its end. The same key changes the condition; an empty one
  takes it away and leaves the breakpoint. In a program that runs, the change counts at once.
  - The debugger works it out in the program each time it passes there. That can run the program's code, and it takes time: 4 to 8 ms a pass in our trials, so about a minute for 10,000 passes. One that calls a function that hangs, hangs the program: `C-c b k` ends it.
  - If it cannot be worked out, as with a name that is not there, the program stops, and the debugger's window says `the condition could not be worked out`.
  - In a Rust program LLDB reads it as C++, as it does an expression.
  - oso keeps it with the breakpoint when it ends, as you typed it, in a file that only you can read. An older oso leaves that file alone as long as a condition is in it.
- `C-c b l` lists the project's breakpoints, with their conditions. `RET` goes to one, `C-o` shows it beside, `d` takes it away, and `g` makes the list again.
- To forget them all, quit oso and delete `breakpoints` in the state directory (see `C-x C-r`'s files above).
- Agents cannot set, take away or read breakpoints or their conditions.

## Claude Code in a plain terminal

`M-x terminal` opens a terminal with your shell.

While a program in a terminal asks for a password (`sudo`, `ssh`), the header says `secret`:
the agent channel waits while that terminal is shown, and on macOS secure input is on while it
is selected. An agent reads a terminal only after you run `M-x terminal-allow-agent-read` in it
(the header says `agent reads`), and never while it asks for a password;
`M-x terminal-deny-agent-read` takes that back.

## Session settings

In `config.toml`:

```toml
[sessions]
claude = "/usr/local/bin/claude"  # the executable, by absolute path; else found on PATH
env = ["AWS_PROFILE"]                # more variables a session takes from oso's environment
steer_worktrees = true               # point the agent to start_worktree_session (off by default)
spinner = false                      # keep working marks in *Spaces* still (they spin by default)
blink = false                        # keep waiting sessions in *Spaces* still (they blink by default)
agents_start_without_asking = true   # let your sessions start sessions, and add known repositories, with no question (off by default)
agents_start_limit = 4               # how many such sessions each may run at once, 1 to 8, or "none"
agents_restart_without_asking = true # let your sessions restart oso into a new build with no question (off by default)
orchestrators_remove_worktrees_without_asking = true # let a space's orchestrator remove its space's worktrees not landed with no question, saving what is not committed (off by default)
prompt_history = false               # keep what you send native sessions in no file (kept by default)
archive_closes_buffers = false       # keep an archived session's buffers open (closed by default)
pane_width = 52                      # the *Spaces* pane's columns, 24 to 80 (44 by default)
text_width = 0                       # the most cells a line of a conversation takes, 40 to 400 (120 by default), 0 for the window's
text_align = "left"                  # a conversation's text at the left of a wider window ("centre" by default)
mode = "tui"                         # new sessions host Claude Code's TUI in a terminal ("native" by default, in trusted projects)
wakes = false                        # a worker's turn end wakes its space's orchestrator no more (on by default)
wake = "end"                         # which ends wake it: "end", "failure", "all", "quiet" or "none" ("failure" by default)
ret_sends = true                     # RET sends in a native session's composer, and S-RET breaks the line (off by default)
host = false                         # start new native sessions with no host (on macOS each starts through a host that outlives a crash, unless false)
driver = "opencode"                  # new sessions run on opencode, an experiment ("claude" by default); see Sessions on opencode, with `opencode`, `opencode_permissions` and `agent_drivers`

[sessions.notify]                    # which states ask for your attention, and how
needs_input = true
done = true
failed = true
ready_for_review = false
words = true                         # a line says it: `fix-login needs input · C-c C-j`
system = true                        # the window's urgency on Linux and Windows; macOS has none
sound = "none"                       # "all" plays sounds for what waits for you (macOS); see below
volume = 0.2                         # of the sound, 0 to 1 of your computer's own
repeat = 30                          # seconds between two sounds, 30 or more, or 0 for one only
most = 0                             # how many sounds at most; 0 is no limit
```

`steer_worktrees` gives each new session a hook that turns down Claude Code's own worktree
tools and points the agent to `start_worktree_session`, so its worktrees show in oso.
`spinner = false` stops the working marks from turning, and `blink = false` stops waiting
sessions from blinking; with both, the list runs no timer. With `spinner = false` the mark above a
native session's composer stands still too, and its seconds go on. The marks of the calls and
thoughts that run in its conversation stand still with it, and while a request there waits for you. The letters of the header's `lsp`,
which light up in turn while a language server starts, then stay faint. `prompt_history = false` also leaves the file there as it is (`M-x native-prompt-history-clear` empties it); it is off at once, and on again from oso's next start.
An archived session's buffers close once it no longer runs: its terminal, or a native session's
transcript and composer. They stay while one is in the selected window, and close once you
leave it; they stay while its input box, composer or answer holds a draft, until you go to
it and leave it empty. The conversation stays: on its row under `Archived`, `A` brings the
session back in new buffers, stopped, and `r` resumes it there at once. A space's orchestrator
brings one back by resuming it, and the echo area says so.
`archive_closes_buffers = false` keeps them open, as before.
`pane_width` is where the pane starts; `<` and `>` in it change it for this oso only.
`text_width` holds the lines of a native session's conversation to so many cells, in the middle
of a wider window, and `text_align = "left"` puts them at its left; both apply at once. The window's
header and the composer stand over the text, and what is drawn behind it, such as a change's bands,
is as wide as it. Tables keep to 100 cells.
With `ret_sends = true`, `RET` in a native session's composer does what `C-c C-c` does there, which
still works: it sends, queues while Claude works, puts an edited queued message back, and `C-u RET`
interrupts the turn and sends first. `S-RET` breaks the line, and so does `C-j`, with no Shift. `RET`
that takes an item in a list or ends a search only does that, and so does one that commits an input
method's conversion on macOS; held down, it sends once. It applies at once when you save the file,
and the row under the composer's text names the key. Other buffers keep `RET` as it is.
The `[sessions.notify]` values shown are the defaults. The first four say which states are told, and
`words` and `system` how; one turned off keeps the other. On macOS the Dock icon no longer bounces for
a session. What waits for your answer, a session or an agent's question, is told again until you answer: a
second after you turn from it, leave oso or come back while you cannot see it. `C-c C-j` goes to it.

With `sound = "all"`, on macOS, oso plays a short, soft phrase 1 s after something begins to wait for your answer, and another
every 30 s until you have answered all of it, also while you read it. Something new that waits sounds 1 s after it began too, but never
sooner than 10 s after the last sound. Which one comes is random, and never the same twice in a row.
To hear only some, name them, `sound = ["pairs", "calm"]`, or one, `sound = "calm"`. The six are `pairs`, `answer`, `calm`,
`cradle`, `sigh` and `window`. `M-x notify-try` plays the next one once and says its name, to choose by and to set `volume` by.
`C-c a Q` (`notify-quiet`) is silent for an hour, or for as many minutes as a numeric prefix argument says, and pressed again
ends that: use it before a call, as oso does not see that you are in one. It is silent by itself while the display sleeps,
while you dictate in oso, and after 30 minutes with no input on the Mac. To know that, oso asks the Mac how many seconds ago the last input was, and
nothing else: not which key it was, nor in which app.

`mode = "tui"` starts new sessions, forks, adopted ones and new orchestrators as Claude Code's TUI in a terminal,
as oso did before [native sessions](#native-sessions), the default. A session oso hosts keeps
the mode it ran in when you resume it or move it into a space, and a TUI session carried over
`oso-restart` stays one.

When a worker a space's orchestrator started ends its turn, oso tells the orchestrator in one
note of its own, so the orchestrator can go on: which workers ended or failed, how long they took,
what that turn cost, whether they sent it a `SendMessage`, and the number of a new report they left. No word a worker wrote is in it. The
note waits until the orchestrator's turn ended, your queued messages went, no request waits on
you, the queue is not paused, and you have not typed into its composer for 20 seconds while it
holds text; and it goes at most once a minute and 20 times an hour. While a message of yours waits
in the worker's own queue, the end of its turn sends no note: one comes after its last turn, or at
once if a turn fails. It shows in the transcript as
`▸ Woken by oso`, never as your message; while it waits it stands under the queue, and `d` on it
drops it. `wake` chooses which ends wake it: `end`, each one; `failure`, the default, only a failed one or
one that left a new report, and the others are told to no one; `all`, once every worker with `all` has ended;
`quiet`, none, but each is listed in the next note; `none`, nothing. `wakes = false` turns it off, and drops a note that waits. For one worker, `M-x
session-wake` on its row of `*Spaces*` or in its buffer gives it its own rule, one of the five;
for one orchestrator, `M-x session-wakes-toggle` turns its wakes off, dropping a note that waits,
or back on, and its header says `wakes off` meanwhile. Both are kept across restarts, and so
is a note that waits. A terminal orchestrator gets the note as one line oso types into its input
box, as it types `/add-dir`: once its turn ended, its box is empty and you paused typing for a
second, then Enter only while the box holds that line alone; else the line stays there, not sent,
and the echo area says so. A terminal worker's note says only that its turn ended or its process
failed. An end you caused wakes no one: Esc or C-c in its terminal while it works, a stop, or an
`/exit`. While a space's orchestrator does not run, its row in `*Spaces*` says `(wake waits)`.

A worker's row says `report 2` when it has filed a report that neither you nor its orchestrator has read. `v`
on the row, or `M-x session-report-show` in the worker's buffer, shows it in `*report: NAME*`. First comes what oso saw itself: the
commit, the files that differ from the branch the work lands on, whether they changed since the report, and how each command
the report names ended. Then come the worker's own words, which oso did not check, and then the commands it ran. `RET` on a
file opens it, and `g` compares the files again. Agents cannot read the buffer. That you read a report changes nothing for the
orchestrator: oso still tells it.

`agents_start_without_asking` lets a session you started, with a key or a `y`, start sessions
through `start_worktree_session` and `session_start`, and a space's orchestrator resume a stopped
session of its space, an archived one too, through `session_resume`, without asking you, in a trusted project
only, up to `agents_start_limit` running sessions each; past that it asks again. It also lets a
space's orchestrator add a trusted repository oso already knows (one `space-add-repo` would
offer) to its space through `space_add_repo`, with no start limit; any other
repository asks. It lets `session_archive` stop an idle session without asking too, whatever
the project's trust, with no start limit, and the echo area says each one. With
`agents_start_limit = "none"` no limit makes it ask: a session may start as many sessions as it
asks for, within its 30 calls a minute of the tools that ask or change. A session started this way asks for its own. A session an
agent starts, whether it asked or not, stays in the background: it appears in the pane and the
header's marks, and the window you are in keeps its buffer. Each start is said in the echo area
and `*Messages*`, and `C-c a e` on its row in `*Spaces*` shows who started it and its brief,
until oso restarts. `M-x agent-starts-ask` brings the question back until oso restarts, and
`M-x agent-starts-allow` takes that back. The setting is read when oso starts, so a change applies
from the next start, and it does not apply from a file other users in a group can change. Each new
session still asks you for its own permissions, as your Claude Code settings say.

A session oso hosts can restart oso through its `restart` tool, after it installed a build: it
runs `M-x oso-restart`'s path, with the same refusals, checks and waits, and carries the same
terminals, sessions and unsaved text. It asks you first, naming the work it would end, how many
outputs of your shell commands that may hold a secret it would not keep, and any
setting of `config.toml` that would apply only from a start and has changed since this one, such
as `[agent-channel] start`. `agents_restart_without_asking` lets a session you started restart
oso without asking, once a new build is in place and no such setting has changed; otherwise it
still asks. Either way the restart waits while you type, and `C-g` cancels it while it waits.
`M-x agent-restarts-ask` makes every agent's restart ask again, across restarts, until
`M-x agent-restarts-allow`. The setting is read when oso starts, as
`agents_start_without_asking` is. Nothing outside oso restarts it: there is no command that pokes
a running oso.

A worktree whose branch has not landed is removed by an agent's `worktree_remove` only after
you say `y` to oso's question, and one with uncommitted or untracked files is not removed at
all. `orchestrators_remove_worktrees_without_asking` lets a space's orchestrator that you
started remove a worktree its own space holds with no question, landed or not, and with
uncommitted and untracked files too. Before it removes one, oso saves those files, never what
git ignores, as a patch in oso's state directory (`~/Library/Application Support/oso` on macOS,
`$XDG_STATE_HOME/oso` or `~/.local/state/oso` on Linux, or `$OSO_STATE_DIR`), under
`worktree-patches/REPOSITORY/WORKTREE-TIME.patch`, readable by you alone. The
branch is kept, so its commits are too. The reply and `*Messages*` name the branch, the patch
and its size; `git apply --binary PATCH` in a checkout of the commit named at the patch's top
brings the files back. oso never deletes a patch: delete them yourself when you no longer need
them. What git ignores, such as build output, is deleted with the worktree, as always.
Nothing is removed, and the call is refused, when the patch cannot be written whole: when it
would pass 64 MiB, when a file in it looks secret by the names that make a buffer secret (such as
`.env` or `id_rsa`, so no secret is copied), or when a repository of its own is inside the
worktree. It still asks you, as before, when a session of another space is in the worktree or a
session's input box holds text; and it still refuses a session that works or needs input, or
a buffer with unsaved changes there. Every other session asks as before. The setting is read
when oso starts, as `agents_start_without_asking` is, and never from a file other users in a
group can change.

`[keys.session]` changes the keys of a session's own buffer, as `[keys.global]` does elsewhere:

```toml
[keys.session]
"C-c g" = "sessions"                 # C-c g shows the list
"C-c C-p" = false                    # C-c C-p does nothing
"C-c R" = { menu = "review" }        # C-c R opens the review menu
```

Only keys that start with `C-c` reach it, and `C-c C-c` and `C-c M-d` stay as they are. `C-c ?`
says the keys with your changes.

## Native sessions

Unless `mode = "tui"`, a new session in a trusted project, or a space's new orchestrator,
shows its conversation in `*claude: NAME*` as oso's own rows. In a restricted project it runs in a terminal, where Claude
Code asks its own trust question. A start with no brief starts at once, with the composer
under the conversation selected for your first message; a session you end before writing one
leaves nothing behind. Your messages have a bar at their left and a faint band behind them, what an agent started the session with a violet bar under
`@ from`, Claude's replies two columns in, and
each tool call one row: `▸` folded, `▾` open, `·` with nothing to open, `…` running (`waiting for you` while it
asks), `✗` failed or denied. What Claude thought is one row too, with the first line of its
summary after its time, in italic; `TAB` opens the whole. A subagent's rows, and the calls of an opened row of several, have
a `│` at the left. Only oso's marks stand in the first two columns, so nothing Claude writes passes
for one. An edit shows open, its first 40 lines numbered, and an open result its first
12 lines. Once a turn ends, all it did between your message and its last reply folds to one line,
`▸ Worked 2 min 14 s · 18:15 · 7 tools (Bash 3, Read 2, …)`, how long it took and when it ended, with the
day before the time (`12-19 18:15`) where that is not the day of the turn before. An answer without
tools has both under it, once you send the next message:
`TAB` on that line opens the turn, and `C-u TAB` opens every turn, or folds them all again; a
search does not look into a folded turn. Questions you answered are one row, each
question's header and your answer (`Scope → The whole workspace · Lang → Rust`), cut at the
window's edge; `TAB` opens it on the whole questions, their options and your answers. In the
session's buffer, `TAB` folds
or unfolds the row at point, `RET` on an address in a reply opens it in your browser (an
`http` one is copied; in a build with oso's browser, both open there, in the browser area at
the frame's right, and the transcript stays selected; an `http` address
hidden behind a link's words, or one whose host is written as a bare number, is copied instead) and on a file's path opens the file in the next window, at the line written
after it, and elsewhere shows a tool call's whole result in `*result: NAME*`, which agents cannot
read, `w` copies a reply as the Markdown Claude wrote, `n` and `p` move between
your messages, and `]` and `[` between tool rows and the lines of folded turns. Replies show without their Markdown's marks,
and a table as a box as wide as the window lets it, at most 100 columns, once its last row came (one
with too many columns for the window stays as written);
`M-w` copies what shows.
A picture a message brings, such as a screenshot or a `Read` of an image, shows as a line
`image · NAME · SIZE` with its thumbnail below it (on macOS and Linux), no taller than the conversation above
an empty composer and never larger than the picture. Two or more that come together show as small pictures side by side under one
line, `6 images · NAME · SIZE`, which names the one at point. On that line `C-f` and `C-b`, or the
arrows, move from picture to picture, `C-n` and `C-p` between rows of them, and past the last one
on as usual; a line around a picture marks the one at point. With a region or several cursors, or
with the pictures off, the keys move in the text as elsewhere. A call shows twelve of its pictures, and
`RET` on `… N more images` shows the rest. `RET` on the line of one picture opens it in image-mode in
the next window. On the line of several, `RET` opens the one at point over the windows, as a click on
one does: there `n` and `p`, `<right>` and `<left>`, or a click on `›` and `‹` turn to the next and the
previous of them, up to the last and the first, `RET` opens the picture in the next window, where an
animation plays, and `q` closes it. The other keys are image-mode's: `i +` zooms, `f` and `b` step an
animation's frames. `C-c C-x C-v` turns the thumbnails off and back on. oso keeps each picture in the session's
private directory, with the images it keeps for `C-c C-y`.
Long lines wrap there, in the composer and in the results; `C-x x t` in one of them cuts them at
the window's edge instead.
The `C-c` keys of a session's terminal work there too, except `C-c +` and `C-c -`. Claude
Code's Remote Control is off in native sessions until you turn it on for one; in the TUI
(`C-c a t`), your own settings decide. A note in the transcript says so if a claude says that it is
available all the same.

Claude can publish a page to claude.ai from a native session (its `Artifact` tool), and the permission
mode decides whether you are asked first. To be asked every time, put
`"permissions": {"ask": ["Artifact"]}` in `~/.claude/settings.json`; `CLAUDE_CODE_ARTIFACT=0` in the
environment oso starts with turns the tool off.

`M-x native-remote-control`, in a native session's buffer or composer while it is idle, connects it
to claude.ai, once you answered the question; the report above it says what is sent. `y` counts
only while you can see the whole report: if oso says that it was not shown whole, make the window
larger and ask again. You then follow it, send it messages, answer its requests and stop it from a
browser or your phone. A mode set there can let calls run that oso would ask about: the header
shows it, and no later start takes it. `⇄` marks the session in the header and in `*Spaces*`.
The command again turns it off: claude ends and resumes, after a turn under way or 60 s at the
latest, and at once at a second press. claude.ai keeps what it has. `M-x
native-remote-control-address` copies the session's address there. `oso-restart` connects it again;
nothing else does. Sessions an agent started, and orchestrators, are not connected, nor one whose
git remote's address holds a password or a user name (but `git@`).

You write the next messages in the composer under the conversation, which agents cannot read; a thin line is above and below it.
The row under it says the permission mode, with the key that changes it, and the model. The mode changes
once `claude` says that it did. At its right the row says what the send key does: `C-c C-c sends`; and
while a turn runs, once you have written something,
`C-c C-c steers · C-u C-u C-c C-c queues · C-u C-c C-c stops and sends`, or `C-c C-c queues for the turn's end` where the message cannot go into the turn. In a window too short for the row, the header says both.
The row above the composer says what the session does: `1m 32s · Bash · C-c C-k stops` after two turning arrows while a
turn runs, with the tool that runs (with `[ui] marks = "text"`, turning dots in the arrows' place), and `done 42 s · $0.23` once it ended, how long it took and what
it alone cost, until your next message; the cost is left out where oso does not know what the
session cost before that turn, as on the first one after a resume. With the composer hidden this row is
just above the window's last one. While you are scrolled up, the header says how long the turn runs (`working 3m`), and a small pill with an
arrow down in the middle of the last row above the composer goes to the end when you click it. Its
arrow is blue once something new came.

You can read back without leaving the composer: `C-v` and `M-v` there scroll the conversation, as long as all
of your message is in view; a message too long for the composer scrolls itself, and `C-M-v` and `C-M-S-v`
scroll the conversation even then. `M->` goes to the end of your message, and pressed there again, or with nothing
written, to the end of the conversation, which then follows what comes. With a file beside the session, `C-x o` goes between the two, and comes
into the session at the composer if it shows, else at the conversation. With no other window, it goes
from the conversation to the composer and back, past a to-do line or a request's line if there is one.

`a` or `i` in the conversation shows the composer and goes there. `C-g` in the composer hides it and goes back to the
conversation, so that you have the whole window to read in. What you wrote is kept: a small pill at the lower right says how it
begins, and `a` or a click on the pill brings it back. `C-g` first ends what else is open, such as a list or a region, and it
never stops Claude; `C-c C-k` does that. Other letters are commands in the conversation, so typing one does not bring the
composer. `C-c C-o` goes back to the conversation and leaves the composer in sight.

A new session shows the composer, ready to type. One that has a conversation, such as a fork or one you come back to in
a new oso, opens with it hidden, so that you read first. A restart of oso keeps what you had.

While the composer is empty it says in grey whom you write to. `C-c C-c` sends (`RET` too with `ret_sends = true` in
[Session settings](#session-settings)), and `M-p` and `M-n` bring back what you
sent, from any native session, also before a restart; past the newest, what you were writing comes
back. `C-c C-r` lists it all (`Past prompt:`), with the whole message beside, and `RET` puts the one
you choose where point is, not sent. The list is one for all sessions, so it goes across your projects
and spaces: what you wrote in one shows in another's. oso keeps the last 200 in a private file, in
clear text, as Claude Code keeps its conversations; never one from a composer that holds a secret
oso knows of. `M-x native-prompt-history-clear` takes them all out, and `prompt_history = false` in
[Session settings](#session-settings) keeps them in no file. A message shows at once at the end of the conversation, grey after `…`, until Claude says it has
it. If Claude's turn ends without that, it stays grey after `✗`; if `claude` itself ends first, the
conversation says so and the message is back in your composer if that is empty. After a turn, Claude's guess at your next message shows there in grey instead, with
`(C-c C-s takes it)` after it. `C-c C-s`, in the composer or the conversation, also with the composer hidden, puts it at the
end of what you have written there, for you to edit or send, with a leading `/` or an `@`
escaped as below; after a command (`/`, `!` or `#` first), or an `@"` not closed, it puts nothing. `M-n` in an empty
composer puts it in too. When you come back to a session that finished
while you were elsewhere, the echo area says the first sentence of its last reply, as `NAME (last reply): …`.

To ask about what is in your editor, type `@` in the composer. A list opens with five names, and what each stands for at
its right:

- `@cursor`: the line your cursor is on and three lines either side
- `@region`: the region, or each of several
- `@diagnostics`: the file's errors and warnings
- `@stack`: the calls that led to where the program you [debug](#debugging-a-program) stands
- `@variables`: the variables of the call you look at, as far as you opened them

They mean the file you used last in this space's windows. `RET` puts the name in your message, and `C-g` leaves what you
typed. `C-c .` opens the list too. In a shell command, a message that begins with `!`, neither does.

After the five names the list has your project's files. Type part of a path, and `RET` puts the file in as `@src/walk.rs`.
The row under the text then says `Claude Code reads src/walk.rs, 14 KB`. Of a very large file Claude Code reads only the
first part. If the file is gone when you send, the message stays and oso says so.

Only the path goes in, without the `@`, and nothing in the file is sent, for a file that may hold secrets, for one you
yanked a secret into and have open, for a name with a sign such as `#`, and in a session on opencode. Links and ignored
files are not listed.

The name `@cursor` or another of the five stays in your message as you wrote it: a row under the text says what goes with
it, such as `src/walk.rs:13-19 goes with it`, and follows your cursor until you send. The conversation then shows the whole
message, code included.

oso sends nothing you have not seen. If a name did not come from the list, stands for another place than the row last said, or the
window is too narrow for the row to name the file and its lines, the first `C-c C-c` sends nothing and says what would go; press it again to send. A name with nothing behind it, such as `@region`
with no region, stops the message and says why. From a file that may hold secrets only the place goes, never the text.

**A variable's value can be a password or a token, and what you send reaches the maker of the model.** oso cannot tell which values are
secret. `@variables` sends what the debugger's window shows and nothing that is closed there, and no expression that you typed or its value: at most 100 values, then how many more there are,
and 200 characters of each. Before it goes, the row says the place and the names of the outer variables, such as
`src/shop.c:41: 3 values (cart, sum, first) go with it`. While the program runs, and while the debugger is still asked for what a name
stands for, the message stops and says so.

To run a shell command beside the conversation, type `!` first, as in `! cargo test`. The composer's edge turns pink, and the row under your
text says `shell` and where the command runs. `C-c C-c` runs it with your shell, as `M-&` does
(see [Shell commands](#shell-commands)), in the directory the session started in, at once even while Claude works. The conversation shows the
command, the last lines it wrote and how it ended. On it, `RET` shows all it wrote and `d` stops it; a second `d` kills it at once. Claude's
permissions are not asked.

The output goes to Claude with your next message, once, and the row under your text says so before you send. `C-c C-c` in an empty composer
sends the output alone. Once the command has ended, `d` on it takes the output out and `+` puts it in. An output that may hold a secret waits
for that `+`; some secrets do not look like one, so read before you send. Of a long output the first 4 KiB and the last 20 KiB go, and the
message says what was left out. In the conversation the sent output is one line under your message, which `TAB` opens. The output of a command
that still runs goes with a later message, once it has ended.

`oso-restart` keeps the outputs that wait for your next message, but not one that may hold a secret. It asks first and says how many of those
there are; after a restart that asked you nothing, such as one of a session's, the echo area says it. When you quit oso, every output you have not sent is gone, and oso does not ask about it.

oso runs at one press only what you typed. If the `!` was pasted, dictated, or brought back by `M-p`, an undo or a restart, the first
`C-c C-c` runs nothing and says what would run and where; press it again to run it. The same goes for a command that the composer does
not show whole, or that holds characters that do not show. A space before the `!` sends it to Claude as text.

With a `!` written, `M-p` and `M-n` go through your shell commands only.

A message you send while Claude is working goes into the turn: Claude reads it after the tool calls it is
making now, without stopping. Until then it shows after `↳` at the end of the conversation. If the turn
ends first, the next one starts with it. This needs Claude Code 2.1.358 or later. With an older one,
for a slash command, or while messages of yours are queued, the message is
queued instead. `C-u C-u C-c C-c` queues it on purpose.

In a session on opencode a message goes into the turn too, one at a time. If the turn ends before the
message is read, oso asks opencode once more so that it is; that is one more request to the model. After
`C-c C-k`, or where oso cannot tell, it does not ask: a line under the message says that
opencode reads it with your next one.

A queued message waits, grey at the end of the
conversation, and goes when the turn ends. On a queued message, `RET` takes it back into the
composer, `e` edits it where it is (`C-c C-c` puts it back, `C-c C-k` leaves it as it was), `d`
drops it, and `M-<up>` and `M-<down>` move it; `C-c C-q` goes to the queue. The queue's
heading names the keys that work where you are. `C-c C-k`, in the
composer or the conversation, interrupts the turn under way; what is queued then waits until
you send again (`C-c C-c` with an empty composer sends the next). A message Claude has not read yet
comes back to your composer. If you have written something there, that stays as it is, and `M-p` in the
composer brings the message back later. `C-u C-c C-c` interrupts the
turn and sends your message first, ahead of the queue but after what Claude has not read yet.

`/btw QUESTION` is a side question:
Claude answers it from the conversation so far, with no tool, and neither the question nor the
answer joins the conversation. It goes at once, even while Claude works, and the answer shows in
a float over the window (`C-c a q` opens it again): `a` asks another, `k` cancels, `w` copies
the answer, `x` forgets them all, and `q` closes it. Each new one is sent with the last ten
answered, so it can follow on from them. One is answered at a time, and one not answered in two
minutes is given up. An answer that comes while the float is closed shows `btw ✓` in the row
under the composer until you open it. oso keeps them in memory only, until the session closes
or oso restarts. What oso sends a native session, with
`session-send`, a review's `C-c C-c`, a commit's draft or an orchestrator's offer, goes into
its composer where point is, for you to read and send; `C-c C-y` there puts the clipboard's
image in as `@` and its path. A review's `Q` question goes at once, or waits behind the turn
under way. Text oso pastes or puts in, in any session, has a `/` it starts with and an `@`
that starts a word escaped (` /`, `\@`), so that Claude reads it as text, not as a command or
a file to attach. Typing `/` in an empty composer, or
`C-c /`, lists the session's slash commands with what each takes; `RET` puts one in the
composer. `/clear` is refused there: start a new session instead. If the session
stops, what is queued stays there: take a message back with `RET`, or drop it with `d`. oso does not
restart while a composer or a queue holds a message: send, clear or drop it first. While a
native session has a turn under way, asks you something or is starting, or while git or a
file copy, move or delete runs,
`M-x oso-restart` waits for it: the echo area names what it waits for, what is queued is sent
meanwhile as at any time, and the restart begins once all of it has been idle for 2 seconds. `C-g` or
`C-x C-c` cancels the wait. The new oso shows each conversation again in the windows that showed
it, at its end, with its composer selected if it was. `M-x session-resume` takes
a stopped session up again in its own buffer, and `M-x session-fork` copies it into a new one;
both start at once, with the composer ready. They need a project you trust, though no file of
it needs to be open; in a git worktree of a repository you trust, a resume needs none open
either, and a fork does. Trusting a repository so trusts its worktrees' Claude settings, hooks
and `.mcp.json`, as they are when a session resumes, also after `M-x oso-restart`. Otherwise the
resume says why, and the fork runs in a terminal. One that `M-x oso-restart` could not resume
says why in its conversation and under its row in `*Spaces*`.

A session host keeps a native session's `claude` running when oso crashes, for at most 30
minutes, and the next oso attaches it. On macOS, each new native session starts through a host,
unless `host = false` under `[sessions]`. It decides only what new sessions start
through: whatever it says, oso attaches at its start the hosts of its own state directory's
stopped sessions, so turning it off loses no session that runs. A message sent to a session
while oso is still attaching its host, just after a start or an `oso-restart`, is queued and
goes once the session runs; if its host cannot be attached, it waits for you to send again, as
for a session that stopped. If a session's host does not start, oso starts the session itself, and
the echo area says once `Session NAME will not survive an oso crash: its host did not start
(REASON)`. `*Messages*` keeps it, and the session's conversation says it as `This session`. A session whose host crashes
says `claude's host ended unexpectedly.` and stays stopped; its `claude` is ended if it still
runs 5 s later. `M-x session-hosts` lists every host in oso's private directory in
`*Session Hosts*`: its process ID, its session, whether it is this oso's state directory's or
another's, whether it is attached here, to another oso, or orphaned and for how long, and whether
its agent runs; or why it could not be looked at (unreachable, unverified, from an older or a
newer oso). Looking changes nothing. `g` looks again, and `a` attaches the host at point: an
orphaned one of this oso's state directory whose session is stopped here, as one another oso of
the same state directory left when it crashed, which no oso takes by itself while this one runs.
`k` stops the host at point after a question: one attached here stops as `session-stop` stops its session, and any other is sent
`SIGTERM`, which ends its agent, then the host. One unreachable or unverified is listed but
never stopped, as its process ID may be another program's by then. One that says `its program was
replaced or removed since it started` is most likely a session's own, from before an install that
could not keep its file. Its session runs on where oso cannot reach it: `session-stop` and
`session-resume` say so and name the host. A host ends by itself at most 30 minutes after its oso
has gone, and `session-resume` works then. If oso crashed just after a session on opencode began, only its host knows its
conversation: `session-resume` asks the host first, for some seconds if it does not answer, and the session goes on in it. `C-g`
drops that. When oso starts, also after `M-x oso-restart`, and leaves
hosts of its own state directory unattached, or hosts it could not look at, the echo area says
`2 session hosts not attached: M-x session-hosts`. A stopped session whose host another oso runs
says so under its row in `*Spaces*`, and `session-stop` on it asks to stop that host. From a
shell, `oso hosts` prints the same rows, and `oso hosts stop PID...` or `oso hosts stop --all`
stops hosts, asking `y` on the terminal for each one; with no terminal it stops none, and it never
stops the host it runs under.

When Claude asks to run something or to change a file, it asks at the end of the conversation, right above the composer however short that is, on a
pale ground with an amber bar at its left: an amber title (`⚠ Bash asks to run`) over all of it, the whole command, or the change as a diff, with its
tabs and full-width spaces marked. When a subagent asks, the title says so, and the row under it says the task it was given. The row right above the composer shows the keys that answer, and what
asks too once its title is out of view, and you stay where you are, so that what you type stays
yours: `C-c C-j` goes there (a click does too, and `C-x o` while no other window is open). A long one shows its first rows. There `y`
allows it once, but only once all of it was on screen: `SPC` goes on, and `y`
before that shows what is left. `C-u y` allows it unread, after a question that says how much that is. `n` denies it, `N` denies it with a note Claude is told, `RET`
shows its input, and `C-c C-o` leaves it waiting. Once you went to the line, it takes your
next key. When the next request takes the place of one you answered, its keys are dim for half a second, so that a key pressed
twice does not answer it; `C-c C-j` ends that wait. A key it did not take
is said at the right of that row, as `Too soon: press it again`, until your next key.

From the composer, you can answer such a request without leaving your draft: `C-c y` allows it, `C-c d`
denies it, and `C-c D` denies it with a note. `C-c y` too allows it only once all of it was on screen, and
before that shows what is left; to allow it unread, go to the line. A letter alone never answers it
there. With nothing waiting, the three keys say so and do nothing.

When Claude asks you questions, they come at the end of the conversation too, all of a call's
questions together: an amber title (`⚠ Claude asks`, or `⚠ Claude asks 2 questions`), then each
header, the whole question and its options, numbered. The row right above the composer says
`C-c C-j  answers them`. As with a call, you stay
where you are: `C-c C-j`, from the conversation, the composer or that line, opens a float over the
conversation with every question in it, a blank row between two, and nothing opens it by itself. Its first row
says what asks and its last the keys, and both stay while you scroll. A question too tall for the float
starts at its first row, and `C-v` goes on to its options. With two questions or more, the last row
also says how many have an answer, and `C-c C-c` lights up there once you can send. Each option has `○`, or
`☐` where several may be taken, its number, its label and its whole description. Anything else Claude Code
sends with an option, a question or the request, as an option's preview, is listed with it after `also`; under each
question's options is `✎ Other…`, and at the bottom `↵ Send`. `C-n` and `C-p` (or the arrows) move
the mark (an arrow, on a coloured band) across every row, `M-n` and `M-p` from question to question, and the conversation
shows the marked option. `RET` or `SPC` takes an option (`●`), or ticks it (`☑`) where several may
be taken, and sends nothing; a digit does the same for the option it numbers in the question at
the mark, but not in the float's first half second. Options after the ninth have no number: move the
mark to them. A question with no options has `✎ Write your answer…` in their place. Of several
questions, the first row says which one the mark is in. If what you would take was scrolled out of
view, the first press only brings it back, and the next one takes it. `RET` on `Other…` asks for
your own words,
which replace the pick of a question of one choice, and are sent after the ticks of one where
several may be taken (`M-p` brings back what you wrote before). `C-c C-c`, or `RET`
on `Send`, sends all your answers at once: only once every question has an answer, has been on
screen whole (`C-v` scrolls a tall float; `Send` says `scroll to read all` until then), and half
a second after you last changed a pick; otherwise the echo area says why and the mark goes to the
question that lacks. A call with a single question of one choice has no `Send`: a pick sends it at
once, but never in the first half second. `C-c C-k` declines, and `q` or `C-g` hides the float,
keeping your picks, until `C-c C-j` brings it back.

A plan comes at the end of the conversation in the same way, under `⚠ Claude asks to approve a plan`, and you stay
where you are: `C-c C-j` goes to its keys. It is drawn as Claude's replies are, with every word and the address of
every link; `RET` shows it as Claude wrote it, and `RET` again as before. On its keys' row `y` approves it, `Y`
approves it and lets Claude edit files without asking, and `A` does so in auto mode, after a question. All three take
it only once all of it was on screen, and before that show what is left; `SPC` goes on and
`DEL` back. `a` or `i` goes to the composer to write, and approves nothing. `C-u y` approves it unread, after a
question that says how much that is. `e` opens it to edit before you
approve it, `n` keeps Claude planning and `N` does so with a note. Anything else Claude Code sends with the plan, as
the path of its file, is listed under it and is read with it. When its rows change, as with the window's width, the keys
wait half a second again. From the composer, with or without a draft, `C-c y` approves it, `C-c d` keeps Claude
planning and `C-c D` does so with a note, and a letter alone is text. Elsewhere, the session shows that it needs you,
as a terminal session does.

When Claude keeps a to-do list, it shows as one line above the composer and what asks you something, `▸ Tasks (2/5)` and the
item it works on; `C-c C-t`, in the conversation or the composer, opens it to a row an item
(`[x]` done, `[/]` under way, `[ ]` not started), at most five, and folds it back. It goes once every item is done and the turn ends. Claude Code gives a
session its to-do tools only when you turn them on, in `~/.claude/settings.json`:

```json
{ "env": { "CLAUDE_CODE_ENABLE_TODO_TOOLS": "1" } }
```

## Sessions on opencode

**Experimental, on macOS only.** oso can run a session on [opencode](https://opencode.ai) in place of Claude Code. It shows as a native session, in
`*opencode: NAME*`. You need opencode 2.6 or later, below 3.0; oso was measured with 2.6.7. With 2.7 or later the session starts and says that
oso was not tested with it. oso neither installs nor updates opencode, and where your model needs a sign-in, you do it with `opencode auth login` in a terminal.

```toml
[sessions]
driver = "opencode"                  # new sessions run on opencode ("claude" by default)
opencode = "/usr/local/bin/opencode" # its executable, by absolute path; else found on PATH
opencode_permissions = "ask"         # oso's rules decide what asks (the default); "own" leaves it to your opencode configuration alone
agent_drivers = ["claude", "opencode"] # what your sessions may start sessions on (what they run on themselves, by default)

[spaces]
orchestrator-driver = "opencode"     # what new orchestrators run on ("claude" by default)
```

With `driver` or `opencode` set, `C-u` before `M-x claude` also asks which of the two to run. The last three settings are read when oso starts, and never
from a file that other users in a group can change.

**If you name a wrapper** in `[sessions] opencode`, oso does not run it to read a session's earlier turns. For that it starts the opencode that is at work itself.

**What asks.** Reading and searching in the project run unasked; edits, commands, web pages and nearly all else ask you. A read asks too where it leads out of the
project, or to a `.env` file. opencode often writes a script that makes several calls: each asks by itself, and the card names the call, with the script below
it. Now and then the same call asks twice, where oso cannot tell two of them apart. "Always allow" is not offered. This is no sandbox: a command you allow can do what you can.

**What runs with no question all the same:**

- a shell block in a command file that you send;
- the plugins and MCP servers that the project's own opencode configuration names, once you trust the project;
- in a session you started yourself, opencode's own tools that start sessions, make worktrees and set up automations;
- a search that shows a line of a `.env` file without naming the file.

With `opencode_permissions = "own"` none of these rules hold. What runs unasked is your opencode configuration's to say, and the footer says so. A space's
orchestrator keeps oso's rules all the same.

**What is different from Claude Code:**

- It runs in a trusted project, and never in a terminal.
- There is no side question, no Remote Control, no copy of a session, no plan to approve, no to-do strip, no suggested prompts and no usage limits.
- `S-TAB` goes to opencode's next agent, where Claude Code has its modes. An agent called `plan` is not read-only in oso's eyes: its commands ask as any other's.
- A denial ends the turn, unless it is of a call in a script. Deny with a reason, `C-c D`, to let the agent go on.
- Declining its questions ends the turn too.
- oso turns opencode's `machines` off in its sessions, so there are no paired computers.

**Agents and spaces.** An agent starts sessions on what it runs on itself, unless `agent_drivers` says otherwise. A worker on opencode reads the repositories of
its space unasked, and files its report unasked. An orchestrator on opencode writes to its workers with `session_message`. Only you answer what a worker on
opencode asks. For a message to a worker on Claude Code oso may say that it is not known whether the worker read it: look at the worker before you have it sent again.

## Dictation

oso dictates through [TypeWhisper](https://github.com/TypeWhisper/typewhisper-mac), which
records and recognises your speech on your Mac. Turn on its API server in TypeWhisper's settings.

- `s-d` (Option-D) starts a dictation where you are: a buffer, the minibuffer or a session's
  composer, which it shows and selects if you are in the conversation. The header says `● REC` while it records. `s-d` again stops it; the header says
  `…` until the text comes, and the text goes in where you started, at each cursor, in one
  undo step.
- Then Claude fixes what TypeWhisper misheard, such as a technical term written in kana. The
  text shows on a tinted band and the header says `fix` until the fix lands, as one more
  undo step: `C-z` once brings back what TypeWhisper heard. Fixes Claude is less sure of are
  only shown in the echo area. If you edit the dictated text meanwhile, the fix is skipped.
  `C-u s-d` types the text plain, with no fix. In a session's composer, `C-c C-c` while the
  header says `fix` waits for the fix and then sends the fixed text; `C-c C-k` drops the
  wait, and so does editing the message meanwhile.
- The fix runs your own `claude` (`[sessions] claude`), which sends the dictated text, a few
  lines around it and TypeWhisper's dictionary to Anthropic. It never runs for the minibuffer
  or a buffer that may hold secrets. `M-x dictation-cancel` stops a fix under way.
- oso learns, quietly, from each fix you keep or undo, and from your own small rewrites of the
  text within a few minutes, such as a misheard word you retype. Later fixes are told what it
  learned, so the same mishearing is fixed the same way. What you rewrite in text typed with
  `C-u s-d` is kept too, but never sent to Claude. It keeps at most 40 pairs, forgets one
  after 30 days unseen, and learns nothing from the minibuffer or a buffer that may hold
  secrets. `M-x dictation-forget-learned` forgets it all.
- A pair learned three times over two days or more goes to TypeWhisper's own dictionary, so that
  TypeWhisper gets it right itself: a term for a word it hears as kana, such as リアクト for React,
  or a correction. oso keeps at most 40 entries there and removes one that no dictation
  through oso used for 30 days. It never changes or removes an entry you added, and one of its
  own that you change, disable or delete is yours: oso does not add it again. One limit:
  TypeWhisper does not show oso entries you disabled, so a disabled entry for the same word is
  replaced. `M-x dictation-forget-learned` also removes what oso added, the next time you dictate
  if TypeWhisper is not running.
- What was learned from `C-u s-d` alone never goes to TypeWhisper's dictionary. TypeWhisper's own
  settings decide where its dictionary goes: a workflow that uses a cloud language model, a cloud
  recogniser or its sync can take it, with what oso added, off your Mac.
- `M-x dictation-learning-log` shows what was learned and added, and when, newest first.
- If you changed that buffer's text meanwhile, or the place is gone, the text goes to the kill
  ring instead, and `C-y` yanks it. While an input method composes there, the text waits.
- `M-x dictation-cancel` drops a dictation and its text.
- TypeWhisper pastes the same text itself with Command-V, which oso reads as `M-v`. oso drops
  an `M-v` while the text is due and TypeWhisper's copy is on the clipboard, a few seconds at
  most. TypeWhisper leaves the text on the clipboard unless its own settings put the clipboard
  back, also from a buffer that may hold secrets.
- Dictation never types into a terminal, a passphrase or a question, and does not run in a
  keyboard macro. It works only with TypeWhisper running: oso never starts it.

`[dictation]` in `config.toml` sets it up; each entry is optional:

```toml
[dictation]
# TypeWhisper's discovery file: this is where its release build keeps it.
discovery = "~/Library/Application Support/TypeWhisper/api-discovery.json"
# The curl oso runs to call TypeWhisper.
curl = "/usr/bin/curl"
# A TypeWhisper workflow to dictate in, by its id.
# workflow = "0F3C2B1A-1234-4ABC-9DEF-0123456789AB"
# The longest a dictation records, in seconds: 5 to 1800, 120 unless set.
max_seconds = 300
# The fix's model and effort, `sonnet` and `low` unless set.
fix_model = "sonnet"
fix_effort = "low"
# The lines on each side of the text the fix sees: 0 to 20, 3 unless set.
fix_context_lines = 3
# The least confidence a fix is made with: low, medium or high, medium unless set.
fix_min_confidence = "low"
```

## Competitive programming with je

oso drives `je`, a competitive programming CLI, as the jejeje package does in
Emacs. It is there once oso finds `je`: `[jejeje] je` by absolute path, else `je` on your `PATH`.
oso looks at start and each time `config.toml` changes; until it finds one, the commands below
are not in `M-x` and `C-c j` is unbound. oso never downloads or updates `je`.

- `C-c j` opens the jejeje menu: `p` prepare, `t` the test, `i` the contest's info, `w` the
  problem's page, `s` submit, `T` the template, `V` the version.
- `p` (`jejeje-prepare`) asks for the judge (AtCoder, Codeforces, yukicoder or AOJ), then at
  once for the contest, and completes over the contests `je contests` lists: type a word of the
  id or the name. What you type before they come stays, and `RET` waits for them. When the
  list cannot be fetched, the same prompt takes an address, an id such as `abc300` or a query
  instead. `je prepare` then runs in the current buffer's directory, where it makes the
  contest's directory with a directory and samples for each task. The echo area says when it
  is done; only a failure shows what `je` wrote, in the float below. It is not run from a
  terminal or a buffer that may hold secrets.
- `t` (`jejeje-test`) builds the current file and runs `je test` on the samples in its
  directory's `test/`, as `[jejeje.run]` below says. The output shows in a float at the centre
  as it comes, AC, WA, TLE, RE and SKIP in colour, and the echo area says how many passed. In
  the float, `t` runs the test again, `SPC` and `DEL` scroll, and `q` closes it; you can move in
  it, search and copy, as [below](#reading-a-floats-text). With `C-u`, the run
  command is asked first, in place of the file's own (`{file}` and the others work there too).
  The file is tested as saved. A test still running stops when another starts, and when oso
  quits.
- `i` (`jejeje-info`) shows `je info`, the contest's name and tasks, in the same float.
- `w` (`jejeje-browse-problem`) reads the `.je-meta.json` that `je prepare` wrote, in the
  buffer's directory or one above, and opens the page of the task named as the directory is
  (`a`, `b`, …), else the contest's. Only AtCoder, Codeforces, yukicoder and AOJ pages open;
  any other address is shown and put in the kill ring. In a build with the browser, the page
  opens there, and your file stays selected. If another window already shows a page of one of
  these judges, the new page goes there, and no other window changes; the page it covers stays
  in the buffer list. Otherwise it opens in the other window. With one window, the page
  opens at its right, as `C-x 3` splits, if the window is at least 80 columns wide, else
  below it. A site on `[browser] brave_sites` opens in Brave. Without the browser, the system's browser
  opens it.
- `s` (`jejeje-submit`), in a build with the browser, fills the AtCoder task's submit page
  with the current buffer's code, saved or not, at most 512 KiB; you press the submit button.
  It reads `.je-meta.json` as `w` does, opens the task's submit page where `w` opens a page (or
  takes the one already there), and once it has loaded asks for the language among those the
  page offers: the one you picked last for the file's extension first, then those the
  extension suggests, so `RET` usually does. The language and the code go in the page's form,
  and the page scrolls to the code. oso never clicks or sends the form, and never signs in: if
  AtCoder shows its sign-in page, sign in there and press `s` again. Only AtCoder is filled.
- `T` (`jejeje-template`) opens `je config template_dir`: the file named as the current one,
  else the directory's listing. A directory that is not there is made first.
- `V` (`jejeje-version`) shows `je -V`.

```toml
[jejeje]
# The je to run, by absolute path; else je on PATH.
je = "/usr/local/bin/je"
# A test's time limit, in seconds: 0.1 to 60, 2 unless set.
tle = 2.0

# How a solution is built and run, by its extension: argument arrays, no shell.
# oso has its own for cpp, cc, cxx, c, py, rs, go, js and rb; a table replaces one.
# {file}, {dir}, {stem} and {out} are the only placeholders, and no word of run holds a space.
[jejeje.run.cpp]
compile = ["g++", "-std=gnu++20", "-O2", "-o", "{out}", "{file}"]
run = ["{out}"]
```

## enghi, your wiki and GTD lists

oso is a client of enghi, the local wiki and GTD server, as enghi.el is in Emacs. It is there
once `[enghi] url` says where enghi runs; until then the commands below are not in `M-x`, and
oso calls nothing. oso calls enghi through curl, and only on `127.0.0.1`.

- `C-c n c` (`enghi-capture`) asks for a line and puts it in the Inbox at once. Then, in the
  background, your `claude -p` turns it into a short title and a note, and the item is
  changed to them; the line as you typed it stays at the note's end. Capturing never waits
  for Claude, and an item you changed meanwhile is left alone. A URL is kept only if you typed
  it. A line typed while a buffer that may hold secrets is shown is captured but not tidied,
  and one holding what you yanked from such a buffer is not sent.
- `enghi-status` says whether enghi runs, and its version.
- `enghi-browse-gtd` opens enghi's GTD top in the browser.

`C-c n p` (`enghi-task-list`) shows the GTD lists in a float, as enghi.el's task list does: a
line with the last action's result, a tab line with each list's count, the tasks, and the keys
under them. `j` and `k` choose a row, `TAB` and `S-TAB` go through the lists, `g` reloads them
and `q` closes it. On a task:

- `n` Next, asking its project and, if contexts are on in enghi, its context; `l` Later, asking
  its project, which it needs; `w` Waiting, asking whom it waits for; `m` Someday.
- `p` makes it a project of its own, asking the project's title and outcome, then the task's
  words as its first next action.
- `d` Done, `S` skips this time of one that repeats, `x` Drop after `y`.
- `.` starts working on it, moving it to Next first if it is not a next action; enghi pauses
  the task that was being worked on. `t` renames it. `f` files it as a wiki page, asking its
  title and tags (between commas), and opens the page.
- `o` opens its own `https` address, `RET` its page of enghi's.

On the Projects list, `a` adds a next action, `t` renames the project, `d` completes it and `x`
drops it after `y`. A project's name that is none of the active ones makes one, after `y`. The
list hides while a key asks, and comes back on the same row; `C-g` cancels, and nothing changes
until the last answer. A change carries what the row was read at, so one changed in enghi
meanwhile is left alone. Scheduling a task (`s`) comes later.

```toml
[enghi]
# Where enghi runs: only http://127.0.0.1:PORT.
url = "http://127.0.0.1:7777"
# The curl to run, by absolute path; the system's unless set
# (/usr/bin/curl, or curl.exe in Windows's own directory).
curl = "/usr/bin/curl"
# How long a call may take, in seconds: 1 to 60, 10 unless set.
timeout = 10
# Whether claude -p tidies a capture, and with which model.
tidy = true
tidy_model = "haiku"
```

## Developing beside it

In the repository, run:

```sh
just dev
```

This runs a dev build that rebuilds and restarts when the source changes, and keeps its state.
The installed oso has no dev features: `oso dev` and `oso ctl` work only in a dev build.

Both share your configuration file and your per-user state, so a change to
`config.toml` reaches both.

## A translucent window while you work elsewhere

On macOS, while oso's window is not the one you are using, its background turns translucent, so
the desktop and the windows behind it show through, and its text dims, so the window reads as not
in use. Click the window, or switch to it, and it is opaque and bright again before the next
frame. Set how much shows in `config.toml`:

```toml
[ui]
# From 0, off, to 0.9: the background's alpha is 1 minus this while unfocused.
unfocused_translucency = 0.4  # the default
```

The same setting dims the text: each letter's colour goes part of the way toward the background
behind it, 0.3 of the way at the default and 0.45 at 0.9, so text stays readable. All of oso's
text dims, in windows, terminals, the headers, the echo area, the selection and floats. The text
stays opaque: what is behind never shows through a letter.

Only the background turns translucent: text, pictures, PDF pages and web pages stay opaque, and so do the
headers, the selection and anything that floats over the frame, such as completion, menus,
popups and prompts. The dividers between windows fade with it. A terminal fades where its cells
have the default background. Cells a program colours, inverse cells and selected cells stay
opaque, and so does a terminal in a float. A change to the setting applies at once, even while
the window is unfocused. Linux and Windows builds ignore it: the window stays opaque there.

## The size of the text

The keys make the text of the whole frame larger or smaller, a point a press:

| Key | What it does |
| --- | --- |
| `M-=` or `M-+` (`Cmd-=` on macOS), `C-x C-=` or `C-x C-+` | Larger |
| `M--` (`Cmd--`), `C-x C--` | Smaller |
| `M-0` (`Cmd-0`), `C-x C-0` | Back to the size you configured |

The `M-` keys work whatever is open: a prompt, a question, a menu, a search, a float or a web page.
On a page, `C-=`, `C--` and `C-0` zoom the page alone. In a terminal, `C-q` first sends one of them
to its program.

They go from 8 to 32 points. A restart of oso's own keeps the size; a new start has the one in
`config.toml`:

```toml
[ui]
font_size = 15     # points, from 8 to 32; 13 by default
line_height = 1.3  # a row's height as a multiple of the size, from 1 to 2
```

Without `line_height`, a row is as tall as the font itself asks for, about 1.2 times the size, and
a smaller multiple gives that too. A change applies at once, and a new `font_size` replaces what you
zoomed to.

## The font

The text is drawn in the font the theme names, if it names one ([Themes](#themes)). Otherwise it is
drawn in SF Mono where it is installed, and in Menlo if not. Name another font
family in `config.toml`, or a list tried in order:

```toml
[ui]
font = "Go Mono Square UD"
# font = ["Go Mono Square UD", "Menlo"]
```

Give the family's name, in English where Font Book shows it in another language, not a style's
name or a file's. A change applies at once. Characters the font lacks, such as Japanese in most coding fonts, come from the fonts macOS
falls back to; a font with its own Japanese draws it itself. Its bold and italic are the family's
own, and a family without them draws that text regular. Box drawing and block elements are always
oso's own shapes, so they join in any font.

If no family you name is installed, oso uses SF Mono or Menlo and says so. A font that is not
monospaced is used too, each character centered in a cell as wide as its `M`, and oso says that
too. Linux and Windows builds draw no text yet, so they ignore it.

Some coding fonts draw `>=`, `=>`, `!=` or `->` as one joined form. oso turns that off, so that each
character looks as typed. To turn it on:

```toml
[ui]
ligatures = true  # false by default
```

A change applies at once, to a font picked with `set-font` too. Such forms may lose their edges for
now, as oso draws each character within its own cell. Fonts macOS falls back to are not affected.

Some fonts draw symbols such as `→` and `…` two characters wide. oso gives them the width of one,
so it uses the font's narrow forms of them if it has any (the OpenType feature `NWID`). A symbol
with no such form is cut at its edges.

To try a font without editing `config.toml`, `M-x set-font` lists the installed monospaced
families, those the theme and `[ui] font` name first, then the rest from A to Z, and draws in the
one you pick at once. It stays through a zoom, a change of theme and a restart of oso's own, until
oso starts again or `[ui] font` changes. Picking the family used before goes back to the settings.
oso does not write the choice to `config.toml`: the echo area shows the lines that keep it. A font with no Latin letters, such as
one of symbols, is not listed.

Unlike in Emacs, `M--` and `M-0` begin no numeric argument: use `C-u -` and `C-u 0`. `M-1` to `M-9`
do, and `M-1 M-0` is still 10.

## Themes

`M-x load-theme` lists the themes and draws the frame in the one selected. `RET` keeps it, also
for the next start, and `C-g` goes back to the one before. `<f5>` switches between `dark` and
`light`. To start with another theme until you pick one, or to switch between two others:

```toml
[theme]
default = "amber"
pair = ["dracula", "alucard"]
```

These are oso's own. The text you read has a contrast of at least 7:1 in them:

- `dark`, near-black, which oso starts with
- `light`
- `dusk`, dark grey
- `amber`, near-black under warm text

These have a palette that others made and gave away under a free licence. Code is in the palette's
own colours, some of them fainter than in oso's own themes:

| Theme | | Palette | Licence |
|---|---|---|---|
| `dracula` | dark | Dracula Classic, by Dracula Theme, with lighter comments | MIT |
| `alucard` | light | Alucard Classic, by Dracula Theme | MIT |
| `tokyo-night` | dark | Tokyo Night, by Folke Lemaitre, after the theme by Enkia, with lighter comments | Apache-2.0 |
| `catppuccin-mocha` | dark | Catppuccin Mocha, by Catppuccin | MIT |
| `kanagawa-dragon` | dark | Kanagawa Dragon, by Tommaso Laurenzi, with lighter comments | MIT |
| `rose-pine` | dark | Rosé Pine, by Rosé Pine | MIT |
| `gruvbox-dark-hard` | dark | Gruvbox, dark hard, by morhetz, from the port by NpX, with lighter comments | MIT |
| `moonfly` | dark | moonfly, by vim-moonfly-colors authors | MIT |
| `oxocarbon` | dark | oxocarbon, by Riccardo Mazzarini, with lighter comments | MIT |
| `vague` | dark | vague, by Alberto Hernandez, with lighter comments | MIT |
| `cyberdream` | dark | cyberdream, by Scott McKendry | MIT |
| `flexoki-light` | light | Flexoki light, by Steph Ango | MIT |
| `everforest-dark-hard` | dark | Everforest, dark hard, by sainnhe, with lighter comments | MIT |

Every theme but `dark`, `light` and `dusk` names a font, and it goes before the one `[ui] font` names.
oso comes with none of them: it uses the first one here that you have installed. If you have none, it
says so once, names what you can install, and uses your own font. The first of each has Japanese
too, two characters wide.

| Theme | Fonts |
|---|---|
| `amber`, `kanagawa-dragon`, `flexoki-light` | Go Mono Square UD, Go Mono |
| `dracula`, `alucard`, `catppuccin-mocha` | JB Mono Square, JetBrains Mono |
| `tokyo-night`, `moonfly`, `vague` | OpenMono Square, OpenMono |
| `rose-pine` | Commit Mono Square, Commit Mono |
| `gruvbox-dark-hard` | Pencil Mono Square, PT Mono |
| `oxocarbon` | Oxo Mono Square, IBM Plex Mono |
| `cyberdream` | Geist Mono Square, Geist Mono |
| `everforest-dark-hard` | BIZ UDGothic |

The fonts whose name has `Square` in it are not public. An oso whose Mac has the token for its
updates can download them: when you pick a theme whose font is missing, and once after a start in
one, it asks

```text
Download JB Mono Square, the font of dracula? 16 MB from OWNER/DISTS on github.com, 72 MB in ~/Library/Fonts
```

`y` downloads the font, checks it and installs it for all programs; the text changes to it when it is
there. No file of yours is overwritten. After `n`, oso does not ask about that font again until its next
start. `M-x theme-font-install` asks at any time, and `M-x theme-font-cancel` stops a download. If you
installed the font by hand, oso finds it by its name and asks nothing.

To keep your own font in every theme, and not be asked:

```toml
[theme]
font = false  # true by default
```

A change applies at once. While you look through `load-theme`'s list, only the colours change: the font
follows on `RET`.

## Windows as cards

Each window is drawn as a card: a thin rounded edge goes around its text, line numbers and
header, a little way out from them. With two windows or more, the window you type in has a
bright blue edge, and the others a thin, faint one. With a prompt or a float open, the window it came from
keeps the blue edge, and while oso's window is not the one you are using, every edge is faint.
Windows are parted by a gap, side by side and stacked, and the same gap goes around the frame.
A frame shows a column or two and a row fewer than without cards. Set the gap, or go back to
one grid with a divider line between windows:

```toml
[ui]
pane_gap = 6        # points, from 0 to 16; 6 by default
pane_cards = false  # true by default
```

A change applies at once.

## Motion

A float, such as a prompt, a menu or the completion list, opens with a short motion: it fades in
and rises into place in 120 ms. A toast does so too, and fades out in 90 ms. Nothing you type waits
for it: keys take effect at once while a float still opens. When you show a session's composer again,
a light runs once round its edge, and you can type from its first frame. To turn both off:

```toml
[ui]
motion = false  # true by default
```

A change applies at once. macOS's "Reduce motion", in System Settings under Accessibility, turns it
off too: oso reads that when it starts and each time you come back to its window.

## The header at the top

Each window's status row is its header, at its top, where it also parts stacked windows. To
have it at the bottom, as a modeline:

```toml
[ui]
window_line = "modeline"  # "header", at the top, by default
```

```
 ● main.rs  Rust ────────  ⚠ fix-login approval  C-c C-j   lsp · E2 W5  12:5 · 2L 7c  oso · dev
```

- **At the left,** after any warnings, a pill: `●` once the buffer is modified, a lock while it
  is read-only (`%` under `[ui] marks = "text"`), then its name and, dimmed, its mode. The name is
  larger than the rest, unless `[ui] pane_cards = false`.
- **At the right,** for the window you are in: the chip of what waits for your answer, oso's own marks (`Agent`,
  `● REC`, the sessions that are done), then the language server and its counts, what a terminal or a session says of
  itself, and what waits for you; the line and column, and the size of the region while one shows
  (`2L 7c`, the lines it touches and its characters); the project, `restricted` and the space, the
  name once when the two have the same; the encoding when it is not `UTF-8 LF`; and `Def` while a
  keyboard macro records.
- **A line** runs between the two.
- **A narrow window** drops, in this order, the encoding, what waits, the space, the project,
  a terminal's or a session's words (cut at their end first), what the chip's session waits for, the mode, the
  server's state, the region's size, the position and the chip's name. A long name is then cut in its middle, keeping its
  extension: `very-lo….rs`. The warnings, the name, the counts and oso's own marks stay.
- **A window you are not in** keeps its pill, its name dimmed, its warnings and its error and
  warning counts.

The modeline says the same in one row at the bottom, in its own order, cut at its end when the
window is narrow. Floats and the minibuffer's completion stay clear of the headers on
the top row. A change applies at once.

A window that shows a web page has a header too, which says other things:

```
 https  github.com /org/repo/pull/12  Fix the parser ──────  loading 40% · page  120%  oso
```

- **In the pill,** what oso vouches for: whose page it is when an agent has to do with it (`agent`,
  `lent` or `read`), whether it is secure (`https`, or in the warning colour `not secure`,
  `certificate refused`, `failed` or `ended`), and its site.
- **After it, dimmed,** what the page wrote: its path and its title.
- **At the right,** for the window you are in: oso's own marks, how far the page has loaded, where
  your keys go and the downloads; the zoom; and the space.
- **A narrow window** drops the space, the path, the title, the downloads' percent and the zoom,
  then the site, and the rest after that. Whether the page is secure always stays. A site is never
  cut, as a part of its name could read as another site: `…` in its place says that it had no room.
  The modeline, oso's messages, the lists of pages, bookmarks and downloads, and the addresses
  you complete do the same.
- **A page in a window you are not in** keeps its pill, its path and its title.

A page cannot draw on its header. It can draw one that looks like it at its own top, so look at
the row above. When you show one page in two windows, one has the page and the other a dimmed
picture of it, under the line "Shown in another window.".

## Messages as toasts

Messages such as "Saved" and errors show on the echo row at the bottom of the frame. They can
show as a toast instead: a small float at the top right of the window you type in, or at its
bottom right while the cursor is under that spot. Its text is a little larger than a buffer's, but
not in a window too low for that. While you write to an agent, that is the top
right of the conversation, and a search's line is right above what you write.

```toml
[ui]
messages = "toast"  # "echo", on the echo row, by default
```

A toast is at most 420 points wide, and at most half of a narrow window, or 40% for a diagnostic at
the cursor. It takes as many rows as its text needs, and is cut with `…` only where the window has
no more. A tall one leaves the cursor's row free. A path too long for a row shows as `…/` and its
last name. `C-h e` shows `*Messages*`, which keeps most of them whole, but not those that may quote
what you typed, such as an undefined key's. An error's toast has its edge and a circle with "!" in
red; on the echo row an error has the same circle. Only what went wrong is an error, such as a save
that failed: an undefined key or `End of buffer` is a message. The next key clears either.

News that none of your keys caused goes by itself after five seconds, or at your next key, as a
toast and on the echo row alike: an agent's session is done, failed, needs input or is ready for
review, a request no longer waits for you, or an agent did something without asking you, such as
closing a space. The five seconds count only while oso's window is in front and in sight, so you
find the news when you come back from another program. `C-h e` keeps it. Errors and the answers to
your own keys stay until your next key.

Words that only confirm what your key did, such as `Mark set`, `Quit`, `Copied …` or a mode
turned on, show dim in the window's header instead, left of the position, or in place of the
project where the row has no blank room. They go after a second and a half, or at your next
key. Where the header has no room for them, they are a toast for that long. `C-h e` keeps them
as before.

The frame has no echo row then, and the windows take its cells. Where this guide says that the
echo area says something, a toast says it. Keys you are typing, such as `C-x-`, and an undo's
progress show in a small toast at the bottom left of the window, or at its top left while the
cursor is on that row. The list of keys after a prefix says them itself while it shows. A jump's
prompt shows where a message does. isearch and query-replace read in a one-row card at the
bottom of the window, or at its top while the cursor is on its last row, and what an input
method composes shows there too.

While the window you type in shows a web page, a message or the keys you are typing show in the
same small toasts over the page, which keeps working; find in page, and any other question of
one row, reads in a card at the page's bottom. On a narrow page the card cuts its label and
leaves the keys out; a yes or no question that does not fit there whole opens as a float, and
the page stays still until you answer. A change applies at once.

## The keys after a prefix

As soon as you type a prefix key, oso says it and what it is for: `C-x-  Files, buffers, windows`. In
a narrow window it says the key alone.

When you type a prefix key such as `C-x` and wait a second, a list opens where `M-x` does and
says what every key that may follow does: `C-f` is "open file…" and `o` "next window". The keys
are in groups, such as Files, Buffers and Windows, and `…` means that oso asks you something
next. A name with `›` leads to more keys or opens a menu. A command oso has no short name for
shows as `M-x` calls it, under Other. Type a key as usual and the list goes; a key such as
`C-x r` shows its own list at once.

`C-h` after a prefix shows the list without waiting. When the list does not fit the window, its
last row says which page you see, and `C-h` shows the next one, and after the last the first.
`C-g` leaves the list and the prefix.

The list says what your own keys do too: one you bind in `[keys.global]` is in its command's
group. To give a key or a prefix a name of your own, write its keys in `[key-list.labels]`:

```toml
[key-list]
delay = 0.5        # seconds before it shows, 0 to 10; 1 by default
enabled = true     # false never shows it

[key-list.labels]
"C-x C-f" = "visit a file"  # what C-f says in C-x's list
"C-x r" = "my registers"    # what r says there, and what C-x r is for
```

A label is at most 64 characters. A change applies at once.

## Windows not in use

With two windows or more, every window but the one you type in dims a little: its text, line
numbers, pictures and header go part of the way toward their background, so the window in use
stands out. With a prompt or a float open, the window it came from stays bright. A composer and
the session it is docked in count as one window. Set how far in `config.toml`:

```toml
[ui]
# From 0, off, to 0.3: how far a window not in use goes toward its background.
inactive_dim = 0.12  # the default
```

Text stays readable: no colour goes further than keeps it one step under its usual contrast,
4.5:1 for text that is 7:1 in use, so some colours dim less than others at 0.3. Text faded as
unnecessary code is not dimmed further. Web pages are not dimmed, nor are floats. While the
whole window is unfocused, both dims add up. A change applies at once.

## Recent files

`C-x C-r` opens a file you visited recently, the most recent first, as Emacs's `recentf-open`
does. The file you are in comes last, so `C-x C-r RET` opens the one before. `C-x b` lists the
same files after the buffers, marked `not open`.

A row of `C-x b` is the buffer's name, then where it is: `weather/src` in the open project
`weather`, or `~/notes`. `●` marks unsaved changes, and a web page's row says whether the page is
secure. What you type matches a recent file's whole path, and after `&` a buffer's mode and whole
path: `&rust` leaves Rust's buffers. A small picture before the name says what the row is: a file's
language, a directory, a web page, a terminal, a session, or a list or log of oso's. A file of
another kind has a sheet of paper. `C-x C-f` has the same pictures, and so has each row of a directory
listing, `C-x d`. They are only drawn: copying a row gives blanks there. `[ui] marks = "text"` leaves
them out.

The rows of `C-x C-r`, `C-x p f` and `C-c p p` read the same way, name first. `C-x C-f` says when
each file was last written and its size, with a lock after the name of one no one may write to, and
where a link leads. A file's permissions are in dired, `C-x d`.

oso keeps the last 100 files you opened or looked at, by their paths. It never keeps a file
whose name may hold secrets, such as `.env`, `prod.tfvars` or anything under `~/.ssh`, and it never keeps a
file's text. A file you choose that is gone leaves the list. An agent cannot read the list.
To empty it, delete `recent-files` in the state directory below.

## What you answered before

Each prompt remembers what you answered: `M-p` brings back the answer before, `M-n` goes forward again, and in most lists what you
chose last comes first. This stays over a quit for:

- **commands and things you choose from a list:** `M-x`, `C-x b`, themes, fonts, git branches, sessions, spaces, devices and the like.
  What you type that is not in the list, such as a new branch's name, is not kept. The words you type at `C-h a` are.
- **places of files:** `C-x C-f`, `C-x p f`, `C-c p p` and the other prompts that read a path. A path is kept if something is there 2
  seconds later or when you quit, and never one whose name may hold secrets, such as `.env`.

What you search for, the commands you run with `M-!` or a build, and text you write at a prompt are remembered only until you quit. The
kept ones are in `input/input-history` in the state directory below, in clear text, and only you can read the file. Agents cannot open it
through oso.

`M-x input-history-clear` empties them all, also those that oso keeps only until you quit.

## Indenting Org files as you read them

`M-x org-indent-mode` draws an Org buffer's lines indented under their heading, 2 cells for
each level, as Emacs's `org-indent-mode` does, and lines up a list item's wrapped rows under its
text. No text changes: the indentation is only drawn, and the cursor never goes into it. A file
whose `#+STARTUP` says `indent` opens with it on, and one that says `noindent` with it off.
Otherwise it starts off, unless your configuration turns it on for every Org file:

```toml
[org]
startup-indented = true
```

## Drawing Org stars, bullets and tables as symbols

`M-x org-modern-mode` draws an Org buffer's heading stars, list bullets, tables and rules as the
org-modern package does, each in the cell of the character it stands for, so nothing moves:

- a heading's last star is its level's bullet, `◉ ○ ◈ ◇ ✳` for levels 1 to 5, in the heading's
  colour;
- the stars before it are blank, but stay as typed while `org-indent-mode` is on;
- a `-` or `+` bullet is drawn as `◦`, and an indented `*` bullet as `•`;
- a table's bars are drawn as `│`, and a separator row such as `|---+---|` as `├───┼───┤`, or
  as a plain line `─────────` when it is the table's last line;
- a rule, a line of five dashes or more, is drawn as a line `─────`.

No text changes: copying, searching and moving see the characters as typed. Src, example and
export blocks keep their text as typed. It starts off, unless your configuration turns it on for
every Org file:

```toml
[org]
modern = true
```

## Hiding Org markup

As in Org, a link in brackets shows its description, or its target if it has none:
`[[https://example.com][the site]]` shows `the site`. Emphasis's markers can hide too, so that
`*bold*` shows `bold` in bold, as Org's `org-hide-emphasis-markers` does. With `org-modern-mode`,
a keyword line's `#+` hides as well: `#+title: Notes` shows `title: Notes`.

Every line that holds a cursor shows as typed, in every window on the buffer, so you edit what is
there; it hides again when the cursor leaves. `C-n` and `C-p` land on the line they reach as typed.
Nothing changes in the text: copying, searching, saving and agents see it as typed. Src, example
and export blocks, fixed-width lines and comments show as typed, a comment's links excepted. An
Org file larger than 1 MiB hides nothing. When the cursor stays a moment on a link, the echo area
names its target, as `LINK: https://example.com`, so that a description cannot hide where a link
goes.

`M-x org-toggle-link-display` shows the selected buffer's links as typed, or hides them again, and
`M-x org-toggle-emphasis-markers` does the same for emphasis's markers. Your configuration sets
how Org files open; these are the defaults, Org's:

```toml
[org]
hide-emphasis-markers = false
link-descriptive = true
```

## Org blocks on a band

A src, example or export block in an Org file is drawn on a band of its own, from its
`#+begin_` line to its `#+end_` line, to the window's edge, as Org's `org-block` face with
`:extend t`. With `org-indent-mode` the band starts past each line's indentation. The current
line's band is drawn over it. Quote and verse blocks have none, as in Org.

The code of a fenced block in a Claude session's replies and in a language server's description
is on a band too. A block that Claude is still writing has it line by line.

## Editing Markdown

In a Markdown file, these keys move by headings, as Org's do in an Org file. Each takes a count,
and a negative one goes the other way.

| Key | Moves to |
|---|---|
| `C-c C-n`, `C-c C-p` | The next or the previous heading; past the last, the end, and before the first, the start. |
| `C-c C-f`, `C-c C-b` | The next or the previous heading of this one's level, stopping at the last or the first under its parent. |
| `C-c C-u` | The heading this one is under. |

A heading is one to six `#` and then a space at a line's start. A `#` line inside fenced code is
none, and neither is an underlined heading.

`C-c C-c` aligns the table at the cursor: it pads each column's cells to the widest so that the
pipes line up, a full-width character such as `日` counting two cells. The row under the header
keeps its colons, `:--`, `:-:` and `--:`, and they say how the column's cells are padded. Rows
with fewer cells get empty ones. The cursor stays in its cell, and one `C-z` takes it all back.
A table is the lines around the cursor that start with `|`; one inside fenced code is none.

`C-c '` opens the fenced code block at the cursor in a buffer of its own, such as
`*Code: README.md [rust]*`, in the mode the word after the opening fence names, so you edit the
code with that language's keys and highlighting. The fence's indentation is taken off and put
back. In that buffer:

| Key | Does |
|---|---|
| `C-c '` | Writes the code back into the block and goes back there, at the same place in the code. |
| `C-x C-s` | Writes the code back and stays. Nothing goes to disk: save the Markdown file for that. |
| `C-c C-k` | Drops the buffer and writes nothing back. |

Writing back is one `C-z` in the Markdown file. If the block was changed there since it was
opened, writing back refuses and says so. When the code holds a run of backticks as long as the
fence, both fences get longer so that the block still ends where it should. `C-c '` on a block
that is open already goes to its buffer. A restart waits until the buffer is written back or
dropped, as for any buffer with no file. oso never runs a block's code.

## Pictures in Org and Markdown files

`C-c C-x C-v` in an Org file shows the picture each link names below the link's line, as Org's
`org-toggle-inline-images` does, and takes them away again. `C-c C-x C-i` does the same for a
Markdown file's images, as markdown-mode's `markdown-toggle-inline-images`. They are off when a
file opens, and opening a file reads none of the pictures it names.

- In Org, a link with no description to a picture file, `[[file:diagram.png]]` or
  `file:diagram.png`, shows it 500 pixels wide, a small one enlarged, as Org does with
  `org-image-actual-width` set to 500. `#+attr_org: :width` is ignored, as it is there.
- In Markdown, `![alt](diagram.png)` shows it at its own size, at most 700 pixels wide.
- Neither is wider than the window's text: a wider one is scaled down to it.
- A relative path is read from the file's directory, and `~/` from your home directory. Web
  addresses are never fetched. A missing file, or one that cannot be read, shows nothing.
- A link in a src block, in fenced code or in a folded entry shows nothing.
- A file is read only once its line is on screen, and decoded by oso's view helper, in its
  sandbox, as in image-mode. A buffer that may hold secrets shows none.
- Pictures show on macOS and Linux.

## Indenting code in Org src blocks

`TAB` on a line of a src block's code indents it by the block's language, as Org does with its
default `org-src-tab-acts-natively`: a `#+begin_src sh` block's code as a shell script in oso, a
`#+begin_src go` block's as Go, with tabs. `RET` in a block indents the new line the same way,
and `C-M-\` indents the whole code of every block its region reaches.
The languages are those whose code oso highlights in src blocks; any other, such as Perl, takes
the indentation of the line before.

As in Org, the code sits a few columns past the block's first line, 2 unless your configuration
says otherwise, and one `TAB` may move the whole block there. A block whose `#+begin_src` line
has `-i` keeps its code where it is. To put the code at the block's own column:

```toml
[org]
src-content-indentation = 0
```

## Tangling Org files

In an Org file, `C-c C-v t` (or `C-c C-v C-t`) writes its source blocks to the files their
`:tangle` names, as Emacs's `org-babel-tangle` does: with `C-u` only the block at point, with
`C-u C-u` the blocks that go to its file. A block oso cannot tangle as Emacs would, such as
one with `:var`, stops the whole run, with its line, before anything is written; with `C-u` or
`C-u C-u`, a block elsewhere in the file does not stop the part you asked for.

The first time a file tangles, and whenever the files it writes change, oso lists them in a
window below, the new ones marked `+`, and asks; the window goes with the question. `y` writes
them and remembers the list, so the next tangle asks nothing; `n` writes nothing. A part of a
file whose rest cannot tangle asks each time. `M-x org-tangle-forget` forgets a file's yes. A file that already holds what would be written
is left as it is, and a target a buffer with unsaved changes visits is skipped. `*Tangle*`
lists what the latest run did; `RET` on a row visits its file. Agents cannot tangle, and
cannot read or change the list of files that tangle unasked, `org/tangle-files` in the state
directory below.

## Web pages

In a build with oso's browser, `C-c w` opens the web menu:

| Key | What it does |
|---|---|
| `C-c w t` | The list of this space's pages; with `C-u`, every page |
| `C-c w w` | Open a web page in a buffer, from an address or words to search for |
| `C-c w q` | Hide this space's browser area, or show it again as it was |
| `C-c w b` | Your bookmarks |
| `C-c w c` | Your calendar in a float, or hide it |
| `C-c w d` | This run's downloads |

The prompt for an address lists, each under its title, your open pages, the most recently used
first, then your bookmarks, then the pages you visited, newest first, each address once. Choosing
an open page, or typing its whole address, shows that page; it does not load again.

What you type opens as an address when it ends in a real top-level domain, as `example.com` or
`docs.rs/regex` does, or in one kept for private or special use, such as `printer.local`,
`wiki.internal` or `app.test`. Any other name, such as `opencode.el`, goes to the search engine,
as words do. To open such a name as an address, put `https://` in front or a port after it, as in
`build.box:8080`; a top-level domain not written in ASCII needs one of these too.

Outside a field you type in, a page takes these keys, as Vimium names them; in a field every
letter is the page's.

| Key | What it does |
|---|---|
| `j` / `k` | Scroll down / up a little, about three lines |
| `d` / `u` | Scroll down / up half the page's height |
| `g g` / `G` | Go to the top / bottom |
| `H` / `L` | Back / forward in the page's history |
| `r` | Load the page again |
| `f` / `F` | Link hints: type a label to follow a link, or open it in a new page |
| `o` / `O` | Open an address or a search in this page / in a new page |
| `/` | Find text in the page as you type, as `C-s` |
| `t` | The page's text in a buffer of its own |
| `w` | Copy the page's address |
| `&` | Open the page in Brave |
| `a` | Lend the page to an agent or a session, or end its loan |
| `T`, `C-c t` | The list of this space's pages, as `C-c w t` |
| `D` | Bookmark the page |
| `J` | This run's downloads, as `C-c w d` |
| `?` | The key card: these keys by what they do, under the page's security, site and path; each runs from there too |
| `C-q` | Send the next key to the page as it is |
| `M-c` `M-v` `C-w` `M-a` `M-z` `M-Z` | Copy, paste, cut, select all, undo, redo, in a field or not |
| `C-+` (or `C-=`) / `C--` / `C-0` | Zoom in / out a step / back to 100%, in a field or not |
| `C-s` / `C-r` | Find text in the page as you type / backward, in a field or not |

The keys scroll what is under the middle of the page, as your mouse wheel would there: a column
that scrolls on its own, or the whole page. On a page that loads more as you reach its end, `G`
goes to the end as it is now; press it again to go on. A site's own keys on these letters, such as
GitHub's `j` and `k`, reach it after `C-q`. `C-x`, `M-x`, `C-c`, `C-g`, `C-u`, `C-h` and the keys of
[the size of the text](#the-size-of-the-text) are always oso's.

A page's state shows in its window's header, or on its modeline with `[ui] window_line =
"modeline"` (see [The header at the top](#the-header-at-the-top)). In the window you are in, it
says where your keys go: `field` while you type in a field of the page, `page` while the keys
above work, `oso` while a prompt, link hints, a menu or a key sequence of oso's takes them, and
`C-q` after `C-q`. To leave a field, press `ESC`; if the page uses `ESC` itself there, as to
close its own menu, press `C-g`.

A find marks every match and scrolls to the current one as you type. `C-s` and `C-r` go to the
next match and the one before, `RET` stops there with the match selected, and `C-g` scrolls back
to where you were. Its prompt reads on the echo row at the bottom of the frame, or [with
toasts](#messages-as-toasts) in a card at the page's bottom, so the page stays live above it. So
does any other prompt of one row you open while a page is selected, such as `M-g g`; a prompt
with a list opens at the left of the pages, which stay live. A message takes the echo
row until your next key; as a toast, it leaves the prompt where it is.

A zoom goes along Chromium's steps, from 25% to 500%, and the echo area says it: `Zoom 125%`.
It is kept for the page's site, its exact host (`docs.example.com` apart from `example.com`):
every open page of that site follows, and the site shows at that zoom when you come back, also
after a quit. `C-0` forgets it. While a page is not at 100%, its state says how far, as
`125%`. A page with no site, such as a `data:` page, zooms alone until it loads another address.
An agent's page is always at 100%; a page you lend keeps your zoom.

A page that has dark colours of its own uses them while your theme is a dark one, such as `dark`,
and its light ones with a light one, such as `light`, whatever your Mac is set to. Open pages follow when you
switch with `<f5>` or `M-x load-theme`, without loading again. A page with only light colours
stays as it is. The page can tell which of the two it is asked for, and so can a page an agent opened.

A download goes to `~/Downloads`, under the name the site suggests, with a number if that name
is taken; oso opens nothing it downloads. While some run, the selected page's state ends with
how many and how far they have come together, `↓2 45%`, or only `↓2` while a size is unknown.
`C-c w d` or `J` lists this run's downloads, the newest first, with each one's state, size and
host: `k` cancels a running one, and Chromium deletes its partial file; `RET` on a finished one
lists its directory in Dired, on the file. `C-v` and `M-v` show another screen of the list.
`M-x browser-download-cancel` cancels the newest running download.

A page you used that would lose what you typed, such as a form half filled in, asks before you
leave it or load it again: `Leave example.com? Changes you made may not be saved.` `y` leaves,
and `n` or `C-g` stays. It asks only while its window is selected. An agent's page never asks.

A page that cannot show says why in its place. If it could not load, the echo area names the
host and the error, and the page says `Could not open ADDRESS: connection refused
(ERR_CONNECTION_REFUSED). r tries again.` with `failed` in its state. If its renderer ended,
it says `The page's renderer ended. r opens it again.` with `ended`. `r` loads it again, and the
page shows once that load commits.

A page belongs to the space you opened it in, or with spaces off to no space. `C-c w t`, or `T` or `C-c t`
on a page, lists this space's pages in a float, a row each with its title and its address, the
most recently used first. `RET` goes to the chosen page: to the window that shows it, or else
into the browser area. `n` and `p` choose, `C-v` or `SPC` shows the next screen of the list and
`M-v` or `DEL` the one before; the list's first and last lines say how many rows are hidden, as
`↓ 14 more rows`. `k` takes the chosen page off this space's list, and closes it once no other
space has it, `g` writes the list again and `q` closes it. Pages an
agent of this space opened come last, marked `agent`; a page you lent is marked `lent`, and a
page shown in your window or another one `here` or `shown`. A page that asked for something oso
refuses, such as notifications or your location, says so after its marks, as `refused:
location`, cut short when long, until it loads again; the echo area said it once, naming the
site: `example.com asked for notifications: refused`.

`/` narrows the list as you type: only the pages with every word in their title or their
address stay, and the float's edge counts them, as `8 of 36 rows`. A word after `!` leaves out
the pages that have it, and case counts only if you type a capital. `RET` goes to the chosen page,
`C-n` and `C-p` choose, `C-k` takes the chosen page off the list as `k` does, and `C-g` lists every
page again.

`C-u C-c w t` lists every page, under a line naming its space: this one first, then each open
space, then `no space`, for the pages you opened with spaces off, and `no space in front`, for
those you opened with spaces on before there was a space. A page of more than one is listed under each, and says `also`
and the others. `RET` on another space's page makes it this space's too, and `k` takes a page off
the space its row is under; the echo area says which spaces still have it. `C-x k` on a page
closes it everywhere.
Closing a space closes the pages only it had, and the echo area says how many; the pages of
no space are never closed this way.

Your pages are kept over a quit: after `C-x C-c` and a start, each space's pages and those
of no space are in their lists again, and in `C-x b`, with their titles, drawn quiet as they have not
loaded. A start loads none and the browser areas are empty; `RET` on one in the list loads it.
Each row shows its page's icon, or, for a page that has none yet, the icon of its site, or of
the site it belongs to (`github.com` for `docs.github.com`), else its site's first letter. An
icon that would hardly show on the list's background, such as a black one on a dark theme, is
drawn on a small light grey square, or a dark grey one on a light theme. Sites' icons come
along over `oso-restart`, and those of your saved pages' and bookmarks' sites over a quit.
A page keeps its address without what follows `#`, and without its query when a part of it is
named as a sign-in code or a key (`code`, `token`, `key`, `sig` and the like), so such a page
opens again at its path. An agent's page, a file's page (`W`) and a page opened from a session's
reply that agents may not read are not kept. At most 500 pages are kept, the ones used last;
`*Messages*` says how many were left out.

Pages load with the extensions `[browser] extensions` lists: `["ublock-origin-lite"]` unless
`config.toml` says, and `"1password"` may join it. `M-x browser-extension` opens an extension's
popup or settings. uBlock Origin Lite filters with its default lists only: oso leaves the
others out so that the browser starts faster, so its settings no longer offer them, and a
list you turned on there before is off.

Your own extension, packed as a `.crx` signed with your own key, loads too when `config.toml`
names it, with the ID its key gives:

```toml
[[browser.own_extensions]]
name = "my-tool"
id = "abcdefghijklmnopabcdefghijklmnop"
package = "~/dev/my-tool/my-tool.crx"
```

At most four. oso checks the package's signature against that ID at each start of the browser,
and loads it only after you say `y`: once its window has had the keyboard for 3 seconds with
nothing typed, it asks, naming the extension, its ID and its path, before the browser starts.
It asks again if the ID or the path changes, but not for a new package at the same path. It
loads into every page of yours, sign-ins and password manager included, so name only what you
built yourself. The echo area says when it loaded, and `*Messages*` adds its SHA-256 and what
it may reach. `M-x browser-extensions` lists every extension, what it may reach, and why one of
yours was left out.

Make your key once, with a passphrase, and keep it outside every project:

```sh
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -aes-256-cbc -out ~/keys/my-tool.pem
```

Then pack the extension's directory from a checkout of oso with
`just pack-extension ~/dev/my-tool ~/keys/my-tool.pem ~/dev/my-tool.crx`: openssl asks for the
passphrase twice, and the command prints the ID to put in `config.toml`. It leaves out files
whose names start with `.`, and refuses a link, or a key or a package inside the directory.
Without a checkout, a Chromium browser packs the same way: "Pack extension" on its extensions
page, or `--pack-extension=DIR --pack-extension-key=KEY`. The ID is the key's, so keep the
key: another key gives another ID, which oso refuses until `config.toml` names it.

The browser loads extensions only when it starts, so a new pack loads at the next start of oso.
`M-x browser-extensions-reload` checks every package now and, if each one verifies, restarts
oso, which keeps your pages, terminals and sessions; otherwise it says which did not, and
restarts nothing.

If you opened a page in the last 14 days, oso starts the browser ahead of time, once you have
not typed or used the mouse for 5 seconds, so that your first page opens at once. It uses about
240 MB and a few helper processes while it waits. `[browser] start = "first-page"` starts it
only when a page asks for it, and `"ahead"` starts it ahead even if you have not used it lately.

Agents read and act on a page of yours only while you lend it (`a`). When there is more than one
to lend to, a list reads which: the session on the screen first, then those of this space, those
of other spaces, and agents from outside oso. A session marked `tools not connected yet` cannot
borrow at that moment: ask it to look at oso's browser pages, then press `a` again.

To let every agent read your pages on some sites unlent, list them in `config.toml`:

```toml
[browser]
agent_read_sites = ["github.com", "docs.rs", "127.0.0.1:8765"]
```

A host takes its subdomains, and only the port it names if it names one; `https` pages only,
or `http` on your own machine when you name its host. `["*"]` is every `https` site but your
own machine. Agents may then read those pages' text and take their pictures, signed in as you,
but never click, type, open anything in them or close them. A field's value is left out of
what they read, but a picture shows what you typed. Pages opened from text agents may not read,
file pages (`W`) and the calendar are never read. The page's state and the page list show `read`
on such a page, and `*Browser log*` names the agent at each read.

The setting applies only from oso's start, and only after you say `y`: when it lists more than
you said `y` to last, oso asks, naming the sites, once its window has had the keyboard for
3 seconds with nothing typed. Until then, and after `n`,
only what you said `y` to before applies. A change while oso runs narrows what applies at once,
and a wider list waits for the next start. A page's text may be written by anyone: an agent
that reads your mail may meet words meant to steer it, so list only sites you would show it.

`M-x oso-version` says which oso and which browser you run, in the echo area and `*Messages*`,
as `oso 0.1.0 (dist-3), CEF 160.0.2+g958fac9, Chromium 160.0.8195.7`; `(dist-N)` only in a
dist. The versions are those of the CEF library loaded. Before the browser has loaded, it names
the CEF your `oso.app` holds and adds `(not loaded)`, and it never starts the browser to ask.
With `C-u` it inserts the line at point, as Emacs's `emacs-version` does.

### The browser area

Pages open in the browser area at the frame's right, two fifths of the frame wide at first, and
nothing else on the screen changes. A link's page, from `F`, a page's text or a session's reply,
and a page an agent shows you open there with your cursor staying where it was; `C-c w w` and a
page's new window select theirs. Each new page goes below the last, the pages sharing the rows;
when no more fit, the page you used least recently gives its window, and the echo area says so.

| Key | What it does |
|---|---|
| `C-c w q` | Hide the area, or show it again as it was |
| `C-S-h` / `C-S-l` | On a page in the area: make it 3 columns wider / narrower |
| `C-x }` / `C-x {` | The same, in an area window |
| `C-x 0` | Close the page's window and select another of the area's; on the last one, hide the area |

The area holds pages only: `C-x C-f` there shows the file at the left instead. `C-x b` there lists
web pages only, this space's first and then the other spaces', each with its space's name. `RET`
on another space's page shows it here and makes it this space's too. The page's title and address
show in the window as you choose; nothing loads before `RET`.

`C-x k` closes a page, in every space that has it, and its window stays: it shows the page it showed
before, or else this space's page you used last. With no other page to show, the window closes.
`C-x 1` at the left keeps the area, and `C-x 1`, `C-x 2` and `C-x 3` in it act inside the area.
Hidden pages stay in `C-x b` and `C-c w t`. Floats that show a buffer, such as the floating
terminal, open at the left of the area, so the pages stay live beside them. So do prompts,
completion, menus and the list of keys after a prefix: they open in the middle of what is left of
the area, whichever window you are in, and over a page only when there is too little room there. A
question from a page opens over that page.

Each space has its own area, and so does spaces off: going to another space shows that space's
area as you left it, hidden or not, or none if it never had a page. Each keeps its own width,
which oso remembers for the next start; a space that never set one takes the width you set
last. Closing a space takes its area with it.

A page a session shows you while you are in another space, or while spaces are off, goes to the
area of the session's space, not to the one in front: what you see does not change, and the echo
area says the site and the space, such as "Opened example.com in space docs". The page loads
meanwhile, and is shown there when you go back.

### Bookmarks

`D` on a page bookmarks it: its address and title go first in your bookmarks, and the echo area
says "Bookmarked" and the title. A page bookmarked already takes its new title and goes first
again. The part of the address after `#` is left out, and so is the part after `?` when it
holds a sign-in code or a signature, such as `code=` or `X-Amz-Signature=`. An agent's page, a
file's page from `W`, and an address that is not `http:` or `https:` or holds a user or a
password are not bookmarked.

A page opened from a session's reply can be bookmarked too. The page itself stays out of the
history, but once you open it again from its bookmark it is a page like any other you open: the
history keeps it, and agents can see its site's name.

`C-c w b` shows your bookmarks in a float, the newest first, a row each with its site's icon,
as in the list of pages, or its first letter, its title and its address. They are the same in every space. `RET` opens the chosen bookmark in
this space's browser area, or goes to this space's page that shows it already. `k` asks, then
deletes it. `n`, `p`, `C-v` and `M-v` choose, `g` writes the list again and `q` closes it, as in
the list of pages.

oso keeps them in `browser/bookmarks` in its state directory, readable by you alone, at most
2,000. Two oso instances keep each other's bookmarks: one deleted in either stays deleted. No
agent reads them, and nothing is sent anywhere.

### The calendar

`C-c w c` shows your calendar in a float over the middle of the frame, as wide as the floating
terminal: 62% of the frame's columns, at least 100, and 62% of its rows, beside the Spaces pane
while that is open. The pages beneath show
a still picture of themselves while it is up. `C-c w c` again, or `C-g`, hides it; any other of
oso's keys, such as `C-x b` or `M-x`, hides it and does what it does beneath. In the float the
page takes a page's keys, as in the table above.

The calendar is one page, Google Calendar unless `[browser] calendar` in `config.toml` gives
another `https://` address. It is no space's: it is in no list of pages and not kept over a
quit, but it stays open while hidden, so that it shows at once, and `C-x b` reaches it. After
`oso-restart` it is hidden and loads when you show it again. A host on `[browser] brave_sites`
is refused. A changed address applies once you kill the calendar's buffer and press `C-c w c`
again.

You sign in once, in the page itself; the sign-in stays in oso's own browser profile. oso reads
no other browser's cookies or passwords. Google may ask for a password, from 1Password for
instance, or a security key: a passkey that needs Bluetooth is refused. No agent sees the
calendar, and `a` does not lend it.

## Where things live

- The program: `~/.local/bin/oso`. On macOS that is a link into the app,
  `~/Applications/oso.app`.
- Configuration: `~/.config/oso/config.toml`, or `$XDG_CONFIG_HOME/oso/config.toml` when that is
  set. oso never writes this file.
- Trusted projects: `trusted-projects`, next to `config.toml`. oso writes it when you trust or
  untrust a project.
- State that oso keeps by itself (emergency copies, the theme chosen last, the sessions to bring
  back, the recent files, what you answered at prompts):
  `~/Library/Application Support/oso` on macOS, `$XDG_STATE_HOME/oso` or `~/.local/state/oso` on
  Linux.
- The web pages kept over a quit: `browser/pages` in that state directory, readable by you only.
- Your bookmarks: `browser/bookmarks` in the state directory above.
- Images you attach to a session with `C-c C-y`: `~/Library/Caches/oso/images` on macOS,
  `$XDG_CACHE_HOME/oso/images` or `~/.cache/oso/images` on Linux, one directory a session. They
  go when you archive the session, or after a week; a session an agent archived keeps them
  until the week ends.

## Update

```sh
git pull
just install
```

The running oso keeps the old binary. Quit it and start `oso` again when convenient.

Quitting ends oso's terminals and its sessions' `claude` processes. The next start brings each
session back stopped, with its buffer and its place in `*Spaces*`, and starts nothing. Press
`C-c a r` in its buffer, or `r` on its row, to resume it. A session you archived stays away.
