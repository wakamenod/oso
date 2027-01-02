# Security

This document describes oso's threat model and the measures that follow from
it. oso has no user scripting and no plugins. That removes a large class of
attacks, but it does not remove all of them.

## Threat model

The main scenario is **opening an untrusted repository** (open-source or
third-party code) and having something run because of its contents. Other
threats:

| # | Threat | Examples |
|---|---|---|
| T1 | Content-triggered execution | modelines, file-local variables, project config pointing to executables, `.git/config` `core.fsmonitor`, `.gitattributes` filters, language servers running `build.rs` or proc macros |
| T2 | Supply chain | malicious or compromised crates; `build.rs` and proc macros run on every build, and dev hot reload builds often |
| T3 | Display spoofing | bidirectional control characters (Trojan Source, CVE-2021-42574), invisible characters, homoglyphs |
| T4 | Secrets leaking to disk | auto-save and backup files, session data, crash dumps, persisted undo, clipboard |
| T5 | Unsafe file writes | following symlinks, partial writes, wrong permissions |
| T6 | Process launching | PATH hijacking (on Windows the current directory comes first), URL handlers |
| T7 | Terminal escape sequences | clipboard reads (OSC 52), title or report sequences that echo input back, spoofed hyperlinks (OSC 8), output that asks the editor to run a command |
| T8 | Denial of service | huge files, very long lines, regex backtracking |
| T9 | Agentic development | prompt injection through read content, casually added dependencies or `unsafe`, dev-only entry points leaking into release |
| T10 | Untrusted parsers | the terminal engine; image and PDF decoding (later milestones) |
| T11 | Web content | pages run by a CEF days behind Chromium's fixes; certificate errors, permission requests and downloads; extensions, the person's own among them and the key that signs it; an agent led by a page; a tampered CEF update |

Out of scope: remote file editing (there is no TRAMP equivalent) and network
features beyond the browser (T11).

## Principles

1. **Opening never executes.** Opening a file or project triggers no external
   process and no code from the project.
2. **Enforce mechanically.** Rules that a compiler or lint can check are
   checked by tooling, not by convention.
3. **No network code.** oso's own code contains no networking, and
   `cargo-deny` bans networking crates. Network access happens in child
   processes the user starts explicitly, such as `git push`, and, in builds
   with the `browser` feature, in CEF for pages and in a daily
   `/usr/bin/curl` for CEF's list and builds, and for the extensions' packages from the Chrome
   Web Store's update service
   ([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)).
   The same way fetches a theme's font, only after the person says yes to a
   question that names its size, the repository and the folder ([ADR
   0377](adr/0377-a-themes-font-is-fetched-after-a-yes.md)).
4. **Minimize and audit dependencies.**

## Measures

### Project trust (T1)

- Projects open in **restricted mode**. A modeline indicator shows the
  mode, and no popup asks about it.
- A project is the nearest directory above a file holding `.git`, `.jj` or
  `.hg`, found from metadata alone, following no link, on a thread of its own.
  The walk stops at the home directory, at a directory or marker another user
  owns (root aside) and where the device changes. Windows has no owner or
  device to go by, so there only the home directory (`USERPROFILE`) and a link
  stop it ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
- A git worktree takes its main repository's trust. Its `.git` file's claim is
  matched by its words against the trusted roots before anything it names is
  looked up, so a path a repository wrote, a UNC one on Windows among them, is
  looked up only under a root the person trusted. Then the main repository's
  `.git/worktrees/<name>/gitdir` must name the worktree's own `.git` back. Both
  files are read at most 1 KiB, and neither the worktree's place nor its `.git`
  may be a link, looked at again after the reads.
- `M-x trust-project` marks a project as trusted. It asks first, naming the
  root. Only the person's `y` to that question confirms, and it checks that the
  root, by path and identity, is still the one asked about; run any other way,
  the command asks. `M-x untrust-project` takes the line out without asking.
  Both are `Person`, so the agent channel never runs them.
- `C-c p p` looks for projects on its own thread, `oso-scan`, and runs nothing
  (ADR 0197). It reads metadata, directory listings and `.git` files of at most
  1 KiB, as detection does. Below a directory `[projects] search-path` names, which
  the person wrote and which may be a link, it enters no link, no hidden directory,
  no directory another user owns and no other file system, and no project. A
  worktree's claim is never followed: such a root is left out, and so is one
  whose real place is not the path walked. `search-path` refuses the home
  directory itself and `/`. At most 4096 directories are looked at, 65,536
  entries read and 1000 roots found.
- `C-x p f` walks a project's files in-process on its own thread, `oso-walk`,
  and runs nothing. It reads no directory above the project's root. Each
  directory below the root is opened from its parent by its name, following no
  link, and listed and read from what was opened, never by its path again
  (`oso_platform::file_meta::Directory`); at most 32 stay open, and one let go
  is opened again the same way only if it is still the directory it was, by
  device and inode. A walk enters at most 256 directories deep and 4096 bytes
  of path, and a directory it cannot open or list for a reason other than its
  being gone, refused or no directory ends it with `+`. Links are never followed: a link is resolved by its words,
  each hop looked at from the directory before it, only while every hop stays
  under the root, and one that leaves it is listed without a look. Opening any
  row goes through the loader's verdict, so a file that may hold secrets opens
  as such a buffer. On Windows directories are still reached by their paths.
- `M-s r` and `C-x p g` search the same files in-process, on `oso-grep` and up
  to eight searching threads, and run nothing. A search holds about 70
  descriptors at most: the walk's 32, and the directories of the 16 files
  waiting and the 8 being read, with those files. Like the walk, it never
  searches a root that holds the home directory, by the real place of both, and
  a directory named with `C-u` that is home, holds it, is `/` or has `..` in it
  is refused. A file is opened from its
  directory as the walk opened it, following no link and waiting for nothing,
  and only a regular file is read; a link is never searched, so a link in a
  repository cannot make a search read a file outside it. A line longer than
  16 MiB skips the rest of its file, a NUL byte stops it, and a search keeps at
  most 10,000 rows of at most 512 bytes of text. A file whose name may hold
  secrets, as the path walked or by its path from every place the root leads
  through, as the loader finds them, is searched, but its rows carry no text
  and are never previewed: nothing of it is read for a preview. A root that
  cannot be resolved counts as one that may hold secrets, and the root opened
  must be, by device and inode, the place judged, reached again from `/` a name
  at a time following no link, or nothing under it is read.
  `M-s l` (`consult-line`) searches only the text of the buffer shown, in
  memory, on `oso-lines`, and reads no file; it is `Person`. Its rows are
  that buffer's text even when it may hold secrets, which the person sees
  already, but then nothing of the prompt reaches `get-state` or the
  history, and its preview never shows
  ([ADR 0154](adr/0154-consult-line.md)).
  A preview reads a row's file on `oso-preview` as the search reached it: the
  root by its path with the same home checks, then each directory and the file
  from the one before, following no link and waiting for nothing, a regular
  file only, judged again as the search judges it, from the root opened only if
  it is the place judged. It reads at most 64 KiB before the row's line and
  16 MiB in all, keeps at most 256 lines of at most 4 KiB of the file's bytes,
  and for a diagnostic of `M-g d`, which has its line but no offset, first
  counts line breaks from the file's start within 64 MiB (ADR 0138); it
  opens no buffer, and an open buffer of a file
  that may hold secrets is never shown in it. A file that could not be opened for a
  reason other than its being gone or refused ends the search with `+`. On
  macOS a file a sync service keeps elsewhere is not read, as reading would
  fetch it.
  Nothing of the input or the rows reaches a log, and `Debug` of a request, a
  row or a batch gives a generation and a count only. The lines a search that
  ended without a limit found, at most 16 MiB of them with their paths,
  counted as they are found, stay on `oso-grep` for a search that narrows it.
  The next search that ends replaces them, and they go once no search came for
  30 s. The rows of a list of a language server's places (`M-.`'s several,
  `M-?`'s) read each file's lines the same way, on `oso-xrefs`, within 64 MiB
  of a file and 256 MiB of a list, and show nothing of a file that may hold
  secrets; a file outside the server's root is reached from its own directory,
  so one right in a directory that is or holds the home directory is not read
  (ADR 0138, step 8b). `M-.` parses the files a server's answer names, on `oso-onward`, reached the same
  way: at most 64 files, 2 MiB of each and 16 MiB in all, and none that may hold secrets (ADR 0365).
- The walk reads the project's ignore files itself, as patterns only: only a
  regular file that is not a link, opened without waiting, of at most 1 MiB.
  The person's global excludes may be a link but must be such a file too. They
  can only hide files. The markers' directories and nested projects, counted
  as detection counts them, are never entered. At most 100,000 files and
  32 MiB of paths are listed, and at most 1,000,000 entries, 32 MiB of names
  and 16 MiB of ignore files read. Nothing of the list reaches a log: the
  walker's crates write only warnings
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
- A list of search results holds the text of the project's files for as long as its buffer lives.
  So it is withheld from the agent channel, every command of it is `Person`, and neither its text nor
  what was searched for reaches a log. It searches the files a project's search does, by the same
  rules, and a file open with unsaved edits as its buffer has it. A file that may hold secrets, by
  its name or by its open buffer's verdict, gives its path and lines' numbers, and its text never
  leaves the searching thread. While its lines are edited, an agent's commands there are refused, and
  typing changes no file. A restart does not carry the list, and is refused while it has changes
  ([ADR 0368](adr/0368-search-results-that-can-be-edited.md)). A list of one open file's lines, from
  `M-s l`, reads that buffer's text and no file, and there is none of a file that may hold secrets. A list
  of a language server's places reads their files as the float's rows do, from no root that is or
  holds the home directory and following no link, and leaves out those that may hold secrets by a name or by an open buffer
  that withholds the same file. A place outside the server's root can be listed; a change to it is refused by
  the host when it is applied, as any outside a list's directory. The lists of diagnostics and of a run's errors keep these rules too.
  Their messages are a server's or a program's text and may quote the file's: a message goes where its
  line goes, so none is shown of a file left out, control characters are shown as U+FFFD, and each is cut to
  its first line and 512 bytes. They take no typing and reach no file.
- Applying a list's changes opens the files no buffer holds, at most 200 and 64 MiB each, changes their
  buffers and saves them, only through the saver there is, as the person's saves. Refused are a file
  outside the searched directory, by its path or by where its links lead, one in a `.git` directory
  there, one that may hold secrets by its name or real place, a read-only one, and one open under another
  name. The list of one open file's lines changes the buffer it was made of, wherever its file is, as the
  person had it open. If that was killed, its path is opened again and must lead to the same real place.
  Its commands are `Person`. A file opened so starts no language server until a window shows it,
  also in a trusted project; a server that runs already is told of it, as of any open file. Its save
  writes nothing if the file is gone, where any other save makes it again: this is looked at before the
  write and right before the rename. It goes over no file that changed on disk, and saves no buffer that
  had unsaved changes before (ADR 0368). Taking an apply back opens no file: it undoes the buffers that hold
  what the apply left in them, and saves through the same saver, by the same rules, those the apply saved.
- Trust is stored in `trusted-projects` in oso's configuration directory, by
  the root's path and identity, never inside the repository: on macOS its
  volume's UUID and its inode, which a restart of the machine keeps, on Linux
  its device, inode and birth time, as ext4 gives a removed directory's inode
  again ([ADR 0285](adr/0285-a-directorys-birth-time-on-linux.md)), else its
  device and inode, and the path alone on Windows
  ([ADR 0204](adr/0204-a-directorys-identity-that-a-restart-keeps.md)); a
  volume's only on APFS, which never gives an inode twice. On Linux a
  directory removed and made again within one clock tick (1 to 10 ms) can
  still share the inode and birth time. A line of a device and inode written
  before that is migrated once, on a thread of its own, when the directory at
  its path is a directory, no link, of the same inode, on an APFS volume, and
  either on the same device still or on its parent's device (no mount point)
  on the volume that holds the home directory; only while the file still has
  that very line, and never for a path of another machine's share or the
  automounter's. One that does not qualify stays as it was and trusts nothing.
  On Linux such a line takes the root's birth time once, when the directory
  there is a directory, no link, of the same device and inode, with a birth
  time; one whose birth time cannot be read now is not the root kept.
  A directory the look cannot open keeps its device and inode, never no
  identity. The spaces' and sessions' records keep their directories'
  identities so too, and are migrated the same way at recall. A dev build given `--config FILE` uses the one beside that
  file, and `--no-config` reads none, so nothing is trusted.
- The file is read on a thread of its own, `oso-trust`, with
  `config.toml`'s checks, at start, once a second when it changed, and when oso
  gains the focus or saves. One changed less than 3 s before a look is read at
  the next one too, as a second change within one step of the file system's
  clock leaves the same time. It is refused when anyone else, a group included,
  can change it or the way to it. A refused or broken file trusts nothing,
  `*Messages*` says why, and the commands refuse rather than write over it.
- oso changes the file on that thread: what a person changed is made in the
  file as it is then, read with the same checks, so a line written by hand
  since stays and a file refused since is not written over. It goes through a
  part file of mode `0600`, renamed over the file, only in a directory no one
  else can change, and never over a link, which a dotfiles setup may make.
  Each write is read back, so what the modeline says is what the file says.
  Changes not yet made when oso goes are waited for, a second at most.
- A path in the file holds no control or invisible character, so a line reads
  in another editor as it does in oso.
- The modeline says `restricted` from the record alone, never from a name.
- Trust means "I accept running this project's code on my machine".

| Capability | Restricted | Trusted |
|---|---|---|
| View, edit, save | yes | yes |
| Syntax highlighting (in-process tree-sitter) | yes | yes |
| Git status display (in-process `gix`) | yes | yes |
| Terminal (explicit user action) | yes | yes |
| Finding and searching the project's files (in-process) | yes | yes |
| Language servers | no | yes |
| Debugger | no | yes |
| Formatters, format on save | no | yes |
| Git write operations (commit, push, rebase; hooks run) | no | yes |
| Agent review (the `git` CLI; no hooks or monitor, clean filters run) | no | yes |
| Org babel execution (explicit action only) | no | yes |

- Inside repositories, oso reads only EditorConfig. It never reads settings
  that name commands or executables. EditorConfig sets a file's indentation and tab width
  and nothing else, so it is read in every project, trusted or not. The walk up from the file
  stops where project detection stops (a link, another user's directory, another file system,
  after the home directory), and a `.editorconfig` is read only if it is a regular file, no
  link, this user's or root's, not writable by every user, of at most 64 KiB, opened from its
  directory once that is the one the walk saw, and never in a directory every user may write.
  A visit looks in at most 64 directories and reads at most 32 such files and 1 MiB of them. Parsing is bounded: 1000 sections, a
  glob of 4 KiB with braces 8 deep, 128 bytes for one with a number range, the `regex` crate's
  size limit, and at most 128 sections and 2 KiB of globs compiled a visit
  ([ADR 0115](adr/0115-indentation.md)).
- The user configuration is one per-user file, never searched for elsewhere.
  It names registered commands and values only, is read off the UI thread with
  checks on its owner and modes, and a bad one never stops a start. Its agent
  channel setting starts the channel at launch, and each connection is still
  asked. The channel never saves into oso's configuration directory
  ([ADR 0108](adr/0108-the-user-configuration-file.md)).
- A person's own snippets are the files in `snippets/` beside it, read with its checks, on its thread, at most 2,000 of 16 KiB
  and 4 MiB in all. No file of a project is one, trusted or not. A snippet is text with places to fill in: nothing in it runs or
  is looked up, and it goes into a buffer only when the person takes it from the list, never by an agent's ask. A program that
  can write there, as a session's own tools can write any file of the person's, can offer them a text under a word of its choice,
  and no more. The person's save of one makes `snippets/` and one language's folder in it, 0700, if they are not there, and
  `config.toml`'s own folder, but none above it; an agent's
  save makes none, and is refused there ([ADR 0383](adr/0383-a-persons-own-snippets.md)).
- Migemo's dictionary is a file only `[search] migemo-dictionary` in the user configuration
  names, by an absolute path or `~/` and a relative one from an absolute home directory,
  never a path on another computer, as written or as the home directory makes it; nothing in a
  project names one. It is read on `oso-migemo` at the first search that
  would use it, with the configuration file's checks (through links, refused if other users can
  change it or the way to it, a regular file, at most 64 MiB of UTF-8; one a group can change
  is read with a warning). Each word enters a search's regexp through `regex::escape`, with
  bounds on readings, words and a pattern's size, and neither a word nor the path reaches a
  log or `*Messages*` ([ADR 0116](adr/0116-migemo-and-jumps.md)).
- There are no modelines and no file-local variables that execute anything.
  Org links of type `shell:` or `elisp:` are not supported.

### Git (T1)

- Status, branch and diff gutter are read in-process with `gix`. Commands
  defined in config are never run: `core.fsmonitor`, filter and smudge/clean
  drivers, textconv, external diff. Verifying that `gix` can be forced to skip
  all of these is an open item.
- Write operations call the `git` CLI through the process module, and only in
  trusted projects. So does an agent review (diffs, file lists, blobs, and the baseline's
  tree), with revisions resolved to object ids, option-like ones refused,
  `--no-ext-diff --no-textconv`, and `GIT_OPTIONAL_LOCKS=0`
  ([ADR 0122](adr/0122-agent-review.md)). Restricted projects get no review: its thread starts
  only from a root the editor trusts, and stops when that trust is taken back. Every review
  run sets `core.fsmonitor=false` and `core.hooksPath` to an empty private directory, so no
  hook or file system monitor the repository names runs. Clean filters do run, as `git add`
  and a diff of the work tree need them (Git LFS is one): a trusted project's filter programs
  run in its review. No run enters a repository embedded in the work tree, a project of its
  own: diffs ignore a submodule's work tree, and the adds leave every submodule out.
  Untracked files are listed through a copy of the index, so the person's index is never
  written, and a file whose name may hold secrets, or a work tree file with more than one
  name, is listed and never read.
- A review's comments reach an agent only as the person's paste (ADR 0122, step 12): every
  command of it is `Person`, the message is shown first in `*review message*`, where the agent
  channel's `Change` commands are refused, and it goes through `send_to_session`, cleaned and
  not submitted, refused while the session asks for an answer. A file whose name may hold
  secrets, or whose open buffer may, sends its place, never its lines, and a message turned
  secret by a yank is not sent. A hunk's line has its control characters and line separators
  escaped, so that a paste cannot break it into lines that read as another comment. oso puts
  no message in the kill ring or on the clipboard, even with no session to paste into: what
  the person copies from it is theirs.
- A commit ([ADR 0127](adr/0127-source-control-and-github.md), step 1b) runs the repository's
  own hooks, only in a trusted project and only as the person's act: every command of it is
  `Person`, and while a commit's message is in front the agent channel's `Change` commands are
  refused. A hook gets the process module's allowlist, `XDG_CONFIG_HOME`, the SSH agent's and
  GnuPG's variables, and the names `[git] pass_env` lists, which take no `GIT_*` name, with
  `GIT_TERMINAL_PROMPT=0` and `GIT_EDITOR=:`. It has no time limit; git runs in a process group
  of its own, which `C-g` ends, as revoking the project's trust does, and which oso's exit sends
  `SIGTERM`, then `SIGKILL`; once git has ended, its group gets `SIGKILL` before git is reaped,
  so that a hook that ignores `SIGTERM` does not outlive it. A git status's writes to the index have no time limit either, still with no hook,
  and `C-g` stops them. What git and its hooks write goes to
  `*git log: NAME*`, escape sequences and control characters taken out, and that buffer is
  withheld from the agent channel. File names in a message's `#` lines are escaped on one line.
- A push, a pull or a fetch from a git status (ADR 0127, step 2) is the person's act, `Person`,
  in a trusted project, with the repository's hooks and a commit's variables plus the proxies.
  It starts in a session of its own with no controlling terminal (`Spawn::own_session`), so
  that `ssh` or a credential helper cannot ask on the terminal oso was started from, unseen;
  `GIT_TERMINAL_PROMPT=0` stays. A push names its refs in full after `--` and the remote. A
  remote typed or picked in a prompt must be one `git remote` lists; one from the repository's
  configuration is taken as git takes it, and an address is shown with its user and password
  left out. A branch name is refused before git sees it if it could read as anything else, or
  holds a control or bidirectional character. A forced push is only `--force-with-lease` with
  the tip oso read, after a question naming what it drops (or that oso could not tell), and is
  refused if the branch moved since; the question and the prompts take an answer only for the
  status they were asked over, and one closed without it is forgotten. Subjects are shown
  escaped on one line, and the server's own lines stay out of the echo area.
- The graph (ADR 0127, step 4) runs only reads, with a read's git, in a trusted project, on a
  thread of its own: every page bounded, its records parsed as untrusted bytes, ids checked as
  hex, and subjects, authors and ref names escaped on one line. Its commands are `Person`: they
  run git, open a review or write the clipboard. A ref typed for `l o` must not read as an
  option; one picked goes to git as the full ref listed. Its next page is read only for a
  person's key in it, never for an agent's command that moved point, and a project no longer
  trusted has the graph's root revoked at once, so that nothing queued on its thread runs git.
  An agent may read a graph's rows over the channel, as a status's: commit metadata, no file's
  text, but subjects, authors and ref names are anyone's words, and reach it as data. Its keys
  that change the repository (step 4b) run on the run thread with the repository's hooks: a
  detached checkout, a pick and a revert ask first, bound to the graph and its prompt; ids go to
  git whole and a tag's name passes the branch's filter; a checkout, a pick and a revert are
  refused while something is stopped, judged on the run thread, and when oso cannot tell. Only
  a label the push's filter takes is offered to check out. These runs honour `refs/replace/`,
  as the person's own git does, where the graph's reads do not.
- A file's annotation ([ADR 0209](adr/0209-annotating-a-file-with-git-blame.md)) runs only
  `git blame --porcelain --no-textconv`, with a read's git, in a trusted project, on a thread of
  its own, killed after 60 s: a textconv filter would run a program the repository names. A
  buffer that may hold secrets, by its verdict or its name, is never annotated, so its text
  never reaches git; another buffer's text goes to git on standard input, as a save would write
  it. A revision typed must not read as an option and is resolved to a commit's id first; the
  path goes after `--`. git's output is parsed as untrusted bytes, bounded (100,000 lines, 64
  MiB), and authors and names are escaped on one line. Its steps between revisions (step 2) read
  the file's history with `git log --follow`, bounded (10,000 commits, 4 MiB), and give git only
  the ids git wrote, whole. `f` (step 3) reads a file at a commit with `git cat-file blob
  ID:NAME`, at most 8 MiB, after judging that name, the file's there, as one that may hold
  secrets (ADR 0044): such a file is not read, as its buffer is not withheld from agents. Its
  file log `l` (step 4) is the graph's read with `--follow`, the line's commit's whole id and the
  file's name there after `--`, with `GIT_LITERAL_PATHSPECS`, so a name is never a pattern; it
  shows commits, not the file's text. Its commands are `Person`. An agent may
  read an annotation over the channel, as a graph's: the file's text it already may read, and
  authors, which are anyone's words.
- A pull request's review (ADR 0122, step 12b) asks `gh` as the pull request buffers do, from
  the review's thread, only for the person's `p`, `r` or `g` in a trusted project, never on a
  timer. Only the whole commit ids it gives reach git; its base branch reaches git only as a
  plain ASCII branch name, so no refspec of GitHub's can name a ref to write. The side the
  clone lacks is fetched from the branch's remote, else `origin`, with the review's empty
  hooks directory and reads' variables, the proxies, the SSH agent and no controlling
  terminal (`Git::for_fetch`), as objects alone (`--refmap=`, `--no-write-fetch-head`), so no
  ref moves and `FETCH_HEAD` names nothing of a fork's for a later merge; with no tags,
  submodules or upkeep. The review's stop ends the fetch and the wait for `gh`; a fetch still
  running as oso quits goes on, with no bound, until it ends or fails. A failed fetch shows
  git's own last line, never a server's own error or `remote:` text. The work tree stands for the pull request only when
  the commit checked out is or holds its head commit, whatever its branch is called (ADR 0321), so a
  branch behind it hides no pushed commit, and comments go to a worktree only under the same rule, and to the review's own
  session after a failed refresh. Where no worktree holds the head, `RET` compares the file of the
  worktree tied to its branch, read as the root's is, from its top, following no link, with no git
  run there, and opens it only where its text is the head's; its server starts only where its
  project is trusted (ADR 0321, "A tied worktree's file"). The branch and title are escaped in the echo area, after the
  fixed words.
- Pull requests (ADR 0127, step 5a) are read through `gh`, the person's: in a trusted project
  only, on a thread of the repository's own, `gh` run in the empty private directory, never in
  the repository, with `--repo` naming the repository the branch's remote's address gives, on
  `github.com` or the host `GH_HOST` names only, its token passed by name to that host alone, and
  each run killed after 30 s, the root looked at again before each. The head line is read only
  for the person's `C-x g` or `g`, at most once every 30 s, and after oso's own push or checkout,
  never for an agent's command; a pull request of another head branch is none. What GitHub gives is anyone's words: escaped on
  its rows and cut, never acted on, and a review thread's file is visited only at a plain
  relative path under the root, and `w` copies only a plain `https` address. Every character the
  display boxes is escaped in what an agent reads too. The system's opener
  (`oso_platform::process::open_link`) takes only an `https` address of plain characters, finds
  its program and helpers with the project left out of `PATH`, and oso opens only a pull
  request's own address on the repository's host, after the echo area shows it. Every command
  is `Person`; an agent may read `*pr: #N*` through `text`, as data. Making and merging (step 5a-2) are the person's
  runs on the run thread: `gh pr create` and `gh pr merge` with every value bound to its flag
  and the body on standard input, each value quoted in the log, the branch's remote and the
  project's trust looked at again before `gh` runs. The push before one goes to the remote's
  branch of the same name, never to an upstream of another name, and the pull request follows
  that push alone. A merge comes only after a question naming the pull request, its repository,
  its base, the method and its head; just before it the run thread reads again that it is open
  and into that base, and `--match-head-commit` makes `gh` refuse it if its head moved. A
  question or a message `gh` answers late opens nothing over what the person does now. A pull request's message is
  the person's: an agent's command does not change it. Checks and review threads sent to an
  agent (step 6b) are read again when the person asks, shown in `*review message*` under the
  untrusted line before anything is pasted, every line quoted or fenced and escaped; only the
  person's and the repository's owners', members' and collaborators' comments go in by default,
  the pull request's author no more than another, and a fork's logs are left out; `C-c C-t`
  takes them in above the end of what GitHub said, never among the person's words. Every line is
  escaped as the display boxes it, bidi and invisible characters too, so the preview shows all
  that is pasted. A secret-named file's hunk is not sent. A log is read only of a GitHub Actions
  job of the repository itself, by the run and job its link names, at most 8 a message, each
  within 10 s and 4 MiB. An issue's brief (step 5b-1) is its text
  under the line that tells the agent it is data, every line escaped, cut at 64 KiB, with only
  the comments of its author, of the login `gh` is logged in as and of the repository's owners,
  members and collaborators, each line quoted so that none passes for oso's or the person's, a
  deleted account never counting as the author; the person reads it in `*Brief*` before it is
  sent. An agent may read `*issue: #N*` through `text`, every comment in it, as data, as a pull
  request's. Only an issue's own address opens. Each worktree's pull request (step 5b-2) is
  read with the person's listings and as the person enters `*Spaces*`, by its key, a click,
  `windmove-*` or another act of theirs (ADR 0140), at most once a minute a repository for the
  tree, never for an agent's `worktree_list` or `sessions-refresh` and never when the worker
  sees the worktrees change. A fork's pull request is never taken as a branch's, here or in the status's head line
  and `N m`: its head branch may be named as the person's. A template is read only as a regular
  file under the root, never through a linked directory, at most 64 KiB, never one whose name
  may hold secrets.
- Stashes and branches from a git status (ADR 0127, step 3b) are the person's acts, `Person`,
  with the repository's hooks: a checkout runs `post-checkout` and the filters, as git's own
  does in a trusted project. A stash is named by its commit's id: an apply gives git the id, and
  a pop or a drop reads git's own `stash@{N}` for it again, with a read's git, just before git
  runs, as stashes are shared by every worktree and agent session of the repository; a prompt's
  answer names a stash the prompt listed. The milliseconds between that read and git's run are
  left open. A branch name typed or picked passes the push's filter before git sees it, which
  refuses invisible characters too, a branch or a start picked goes to git as the full ref
  listed, so that no tag of the same name stands in for it, and a start typed must not read as
  an option. A list the run thread gives late opens no prompt unless the person is still in that
  status. Dropping a stash and deleting a branch that is not merged ask
  first, escaped on one line; a forced delete runs only while the branch is on the commit the
  question saw, and only for the status it was asked over. A branch checked out in a worktree
  is never deleted.
- What is stopped in a repository (ADR 0127, step 3a) is read from the files git keeps in the
  work tree's own directory, each a regular file of at most 4 KiB, opened following no link and
  waiting for no writer, as untrusted bytes: an id must be a whole one, 40 or 64 hex digits, and
  nothing read reaches a command line but those ids. The questions escape what git gave on one
  line, as the head does. The reads around a run are a read's (no hook, no lazy fetch, no
  proxy).
  Continuing, skipping and aborting are the person's acts, `Person`, with the repository's
  hooks, `GIT_EDITOR=:` and `GIT_SEQUENCE_EDITOR=:`. A skip or an abort asks first, naming what
  goes; its `y` runs only for the status it was asked over, and the run thread refuses it
  unless what is stopped is the one asked about: its kind, commit, branch, start, progress and
  where it goes back to. A continue runs what the person's own todo list
  holds, `exec` lines too, as `git rebase --continue` in a terminal would. A pull's `-r` and
  `-m` say how in whole (`--rebase`, `--no-rebase --ff --no-edit`), so that no configuration
  makes either interactive.
- Discarding in a git status (ADR 0127, step 1c) asks first, and keeps each file as an
  unreachable object first (`git hash-object -w --no-filters`), but a file that may hold
  secrets, as a loose object can be read more widely than a private file. The record of the
  copies, in oso's state directory, is private and holds ids and paths, never contents. Paths
  from git are deleted or written only as plain names under the project's root, through no
  link and through none of git's own directory, and writing a copy back makes its file there
  with no link followed, and keeps what the file held as another copy first. A file with more
  than one name, or for its owner's eyes only, is not discarded, as its copy could expose it.
- The recent files (ADR 0148), `recent-files` in oso's state directory, are private (`0600`)
  and hold paths and times, never contents. Only a file judged `Ordinary`, after the loader
  has seen where its path leads, goes in, and the list read back is judged by its names again.
  The agent channel neither reads it nor opens a file from it, and nothing on it is looked at
  to list it.
- The breakpoints (ADR 0371), `breakpoints` in oso's state directory, are private (`0600`, in a
  `0700` directory) and hold paths, line numbers, times, a 32-bit number made from each line's
  text, never the text, and the conditions that the person typed for breakpoints, as they were typed.
  Who reads the file can test a guess of a line against that number. Only a
  file judged `Ordinary` goes in, and the list read back is judged by its names again: at most 200
  files, 5,000 breakpoints and 256 KiB. The empty `breakpoints.lock` beside it is held while it is
  written. The agent channel neither reads it nor opens a file from it. Another program with the
  person's rights can write it: it can then have a program stop at a line, and have a condition worked
  out in a program that the person debugs, which runs code with the rights that this other program has
  already. The condition shows at its line and in the list. One that is damaged leaves its file's
  breakpoints out, so that none loses its condition alone.
- The PDFs' saved places (ADR 0231, step 5c-2), `pdf-places` in oso's state directory, are
  private (`0600`) and hold paths, page numbers, fits and turns, never contents. A path whose
  name may hold secrets, or that the recent files would not keep, is never written, and the
  file read back is judged by its names again. The agent channel neither reads it nor opens a
  file from it.
- The browser area's widths (ADRs 0234, 0253), `oso/browser-area` in oso's state directory,
  are private (`0600`, in a `0700` directory) and hold a width for each space's id, spaces off
  and the last set, never a page or its address. It is read on its own thread only as a
  regular file of this user's with one name, at most 16 KiB and 300 lines; a line that is not
  a known side and a width is left out.
- A picture's bytes are decoded only by the view helper, in its sandbox, from the descriptor
  oso opened. On macOS that is `pure-computation`. On Linux, on x86_64 and aarch64, it is a
  seccomp allowlist ([ADR 0251](adr/0251-the-view-helpers-sandboxes-on-linux-and-windows.md)):
  the descriptors it holds and memory, never executable. A call that names a path gets an error;
  any other call off the list ends the process. On Windows, on x86_64 and aarch64, oso starts it
  in a less privileged AppContainer with no capability, in a job, with mitigations, and the
  helper checks each of them before it reads a byte. The file is duplicated into it read-only,
  and the shared memory only to read and write, for the pixels. Where no sandbox can be had, no
  helper starts and no picture is decoded. A still picture's ICC colour profile, below 4 MiB, is read there too, by
  `moxcms`, whose own memory `image`'s limit does not count; oso's watch on the helper's memory and time holds for it.
- **The view helper on Windows, from source.** Windows has no install yet. oso looks for
  `oso-view-helper.exe` beside its own `oso.exe` (a `\\?\C:\` path loses its prefix; a share's,
  `\\?\UNC\`, is refused, and then no helper starts). Build it in a cargo invocation of its own,
  so that its decoders never reach oso's build: `cargo build --release -p oso-view-helper
  --features oso-view-helper/helper`, and put it beside `oso.exe`. Two things stay after it
  has run (ADR 0251):
  - the AppContainer profile `oso.view-helper`: its registry mapping under
    `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer`
    and its folder, `%LOCALAPPDATA%\Packages\oso.view-helper`;
  - one allow ACE, read and execute, for the container's SID on `oso-view-helper.exe` itself.
    It goes when the file does.

  To remove the profile, with no oso running, in PowerShell:

  ```powershell
  Add-Type -Namespace Oso -Name Profile -MemberDefinition @'
  [DllImport("userenv.dll", CharSet = CharSet.Unicode)]
  public static extern int DeleteAppContainerProfile(string name);
  '@
  [Oso.Profile]::DeleteAppContainerProfile("oso.view-helper")
  ```

  It prints `0` when it is gone. Not run: neither CI nor the author has run this snippet yet;
  oso makes the profile again at its next picture.
- A PDF's outline titles and page labels (ADR 0231, step 5d) are the file's text, read by the
  view helper in its sandbox and checked again as they come back, within its limits. An
  outline buffer shows each title with its control characters as blanks and its invisible
  ones, bidi controls among them, dropped, so a line shows what it holds. Nothing of either is
  written to disk.
- A PDF opens in the system's viewer only from the person's `C-c C-o`, on Linux and Windows
  ([ADR 0249](adr/0249-open-a-pdf-in-the-systems-viewer.md)), a `Person` command. The opener
  (`oso_platform::process::open_file_in_viewer`) takes the path made canonical, so a link's
  target, and only a regular file whose name ends in `.pdf`, as the opener picks the app by
  the name; UTF-8 with no control character, and on Windows no `"` or `,`. The path is checked
  and the opener started off the UI thread, and the path stays out of the spawn line and the
  log. Only `app/images/viewer.rs` calls it, once, as the openers guard checks. `xdg-open` is
  found on a `PATH` without the PDF's project root, and on Windows `explorer.exe`'s exit
  status is not taken as failure ([ADR 0319](adr/0319-e-opens-listed-files-in-the-systems-apps.md), Q8).
- A listing's `E` hands files and folders to the system's apps only from the person's key
  ([ADR 0319](adr/0319-e-opens-listed-files-in-the-systems-apps.md)); `dired-do-open` and the
  question's `dired-do-open-confirmed` are `Person`. `oso_platform::process::judge_external`
  takes the canonical path, by ADR 0249's character rules and on Linux none of
  `` $ ` \ " ' ``, and refuses a program's or a launcher's name on any system, an executable
  file (on Linux any, on macOS one whose name is not a listed type's), a folder that may be an
  app, and a pipe, socket or device. A document, picture, sound or video, or a folder, opens
  at once; any other file only after a question that names it and says its app may run code.
  `open_external` judges it again just before the spawn and opens only what is unchanged; on
  Linux `BROWSER` is not passed on and `xdg-open` is found without the listing's project. At
  most 10 rows at once; the path stays out of the spawn line and the log. Only
  `app/dired/open.rs` calls `open_external`, once, as the openers guard checks.
- The browser's history (ADR 0206, B4a), `browser/history` in oso's state directory, is private
  (`0600`) and holds the `http:` and `https:` addresses the person's pages loaded, their titles
  and times, for 90 days: never an address with a user or a password, nor its fragment. A
  site's title loses its control, bidi and invisible characters. Only a load that ended puts an
  address there, and the address prompt gives what is typed unless the person moves to a row, so
  a row a site made never stands in for it. The agent channel never reads it.
- The pages kept over a quit (ADR 0253), `browser/pages` in oso's state directory, are private
  (`0600`, in a private directory) and hold the person's `http:` and `https:` pages' addresses,
  titles, sides and when each was used last: never an address with a user or a password, nor
  its fragment, and without its query when a parameter is named as a credential (`code`,
  `state`, `token`, `key`, `sig`, `session` and the like, or a name starting `x-amz-`,
  `x-goog-` or `oauth_`), as a token in a query would otherwise sit on disk. Agents' pages,
  file pages and pages opened from text withheld from agents are never written. A start loads
  none of them, so nothing reaches a saved address, a private one included, until the person
  picks it. A file over 1 MiB or not the person's is not read, and is replaced only on a change.
  The agent channel never reads it, and the page buffers made from it are withheld from agents
  as every person's page is.
- The bookmarks (ADR 0253, "Bookmarks"), `browser/bookmarks` in oso's state directory, are
  private (`0600`) and hold the `http:` and `https:` addresses the person bookmarked with `D`,
  their titles and when, and a deleted address with when, for 90 days: at most 2,000 and 2 MiB,
  never an address with a user or a password, nor its fragment, nor its query when a parameter
  is named as a credential (the rule of `browser/pages` above), nor an agent's page or a file's
  page. A file it could not read is never replaced. The agent channel never reads it,
  `*Bookmarks*` is withheld from agents, and so are the echo of `D` and `k`'s question, which
  name a title. Nothing is sent anywhere. A page opened from text withheld from agents may be
  bookmarked (the author, 2026-12-28), and the bookmark does not say that it was. Opened again
  from its bookmark, it is a page the person opened, no longer one from withheld text: the
  history and `browser/pages` keep it, its buffer's name gives agents its host, and on a site of
  `[browser] agent_read_sites` they may read it.
- The hosts' icons (ADR 0253, "Icons"), `browser/icons` in oso's state directory, are private
  (`0600`) and hold sites' pixels by host: only the hosts that a saved page or a bookmark names,
  and their parents, at most 600 and 4 MiB, each icon at most 32 pixels a side, so the file
  names no host those two files do not. A host neither names any more leaves it at the next
  write. Its lines are read as sites' pixels: a host of the characters a host has, sides of 1 to
  32, pixels of exactly that size, each colour at most its alpha; a line that is not whole is
  left out. A file over 4 MiB or not the person's is not read. Agents' pages fetch no icon, so
  add none. The icons also go in a restart's state, which goes only over the restart's pair or
  the dev socket, and the agent channel never reads them.
- The calendar (ADR 0253, "The calendar") is a page at `[browser] calendar`'s `https://`
  address, Google Calendar by default. The person signs in to it in the page, once, in oso's
  own browser profile, whose cookies stay there; oso reads no other browser's data, cookies or
  profile, and imports none. Its page is withheld from agents as every person's page is,
  `browser_show` cannot reach it, lending it is refused as it holds the person's schedule, and
  it is never saved to `browser/pages`. A host on `[browser] brave_sites` is refused.
- The items the person put in from the completion popup
  ([ADR 0295](adr/0295-completion-history.md)) are kept by their label and the buffer's mode
  name, with when, in `completion/completion-history` in oso's state directory, private
  (`0600`), in clear text: identifiers of the code they write, and nothing else of the item,
  the file or the place. It is read and replaced as the `sessions` record is, merged under a
  lock, at most 1 MiB, and a file that cannot be read is never replaced, not even by a clear.
  Never recorded: an item put in a buffer that may hold secrets. The agent channel never opens,
  changes or saves it, as a planted history would steer which item `RET` puts in; the log and
  messages carry no label. `completion-history-clear` (`Reach::Person`) takes it out of oso's
  memory and file, also what another instance would write back.
- The answers of some prompts ([ADR 0395](adr/0395-input-histories-kept-over-a-quit.md)) are kept
  with when, in `input/input-history` in oso's state directory, private (`0600`), in clear text:
  names of commands, things chosen from a list, and the paths of files, projects and
  directories. One list says which prompts (`app/input_history/kept.rs`); every other is in memory
  only, searches, commands that run, expressions and written text among them. Text typed past a
  list is not kept. A path is kept only if no name on it may hold secrets and something is there,
  so a password typed at `C-x C-f` by mistake is not, unless a file has that name. Never recorded:
  an answer around a buffer that may hold secrets, or one a secret was yanked into. The file is
  read and replaced as the completion history's is, at most 1 MiB. The agent channel never opens,
  changes or saves it, as a planted name would stand first at `M-x`; a name that is no command
  runs nothing. A process of the same user can still read and write it, as it can the other state
  files. The log and messages carry no answer. `input-history-clear` (`Reach::Person`) empties
  every prompt's history in memory, and the file, also of what another instance would write back.
- The device and the extra arguments of each Flutter package
  ([ADR 0343](adr/0343-dart-and-flutter.md)) are kept in `flutter/projects` in oso's state
  directory, private (`0600`), in clear text, with the paths of the repository and the package. It
  is read and replaced as the `sessions` record is, merged under a lock, at most 1 MiB, and a file
  that cannot be read is never replaced, not even by a clear. Arguments that can hold a key
  (`--dart-define`, `--web-define`, `--web-header`) stay in memory, and the log carries none. The
  agent channel never opens, changes or saves the file, as a planted argument would run at the
  person's next command. `flutter-forget` (`Reach::Person`) takes a package, or with `C-u` every one,
  out of oso's memory and file, also what another instance would write back.
- The messages the person sent from native composers
  ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), "The composer's history, as amended")
  are kept in `prompt-history` in oso's state directory, private (`0600`), in clear text, so as
  sensitive as the transcripts Claude Code keeps itself; it is read and replaced as the `sessions`
  record is. Never written: a message of a composer that may hold secrets or that a secret yank
  turned secret. A secret the person types, or yanks unmarked, is the person's own text and is
  kept, as the transcript keeps it; `native-prompt-history-clear` takes it out of oso's memory and
  file, also what another instance would write back, and `[sessions] prompt_history = false` keeps
  it in memory only. It is shared across projects and spaces: a message written for one project
  can be put, on the person's key, into another's session, unsent, whose `@path` then names that
  one's file. The agent channel, the dev socket, the log, minibuffer histories and a restart's
  state carry nothing of it: its completion rows are withheld, and no screenshot is taken while
  they show. A process of the same user, an agent's shell among them, can read the file and write
  it, as it can the transcripts: what it plants is listed as the person's, and goes nowhere until
  the person puts it in the composer, reads it there and sends it.
- Saved reviews (ADR 0122, step 6), `reviews/*.review` in oso's state directory, are private
  (`0700`, files `0600`) and hold file contents: the hunk lines of the readings a review's
  comments and marks are on, with the comments' texts, the person's and the agent's. Nothing of
  a file whose name, or name before a rename, may hold secrets is written, nor of one whose
  buffer was seen to hold secrets or to be withheld from agents while a review was open, but its
  comments' places and texts. A file is written whole through a part of its own write and read
  only as a regular file of this user's with one name, at most 16 MiB, its header checked to
  name the project and scope asked, and the model checked whole before it is used. A process
  of the same user, an agent's shell among them, can write the file: what it says (comments'
  authors, decisions and viewed marks, a session review's baseline) is taken as written, as
  the person's other state files are.
- Passphrase and credential prompts never enter minibuffer history, the kill
  ring or keyboard macros.

### Process spawning (T1, T6)

- Only `oso-platform::process` may create processes. It ships in release builds from
  [ADR 0120](adr/0120-the-terminal.md)'s step 2, for the terminal; its PTY is its own. Clippy
  `disallowed_methods` bans `std::process::Command::new` (and its async
  counterparts), `CommandExt::pre_exec` and libc's `fork`, `exec*`, `posix_spawn*`,
  `system` and `popen` everywhere else, and `cargo-deny` bans process-spawning
  helper crates. Clippy `disallowed_types` bans `std::net` sockets, and
  Unix domain sockets outside `oso-platform::control`, which carries the dev control
  socket and the agent channel. That transport is in every build, and an architecture
  check lets only the dev tooling, and the agent channel once it starts, listen on it,
  clean it or write to it ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)). The one
  exception is the
  benchmark harness, which never ships
  ([ADR 0046](adr/0046-performance-regression-checks.md)).
- Executables resolve from absolute paths in user config, or from `PATH` with
  the current directory and the project directory removed. Language servers also come from
  oso's built-in table: on `PATH`, in a directory for programs under the home (`~/.cargo/bin`,
  `~/go/bin`, `~/.local/bin`), or, in a trusted project only, from fixed names under its root, such as
  `node_modules/.bin`, `.venv/bin` and `_opam/bin`, whose link must lead to a regular file of this user's inside the root
  ([ADR 0138](adr/0138-language-servers.md)). Only an `.exe` starts one on Windows.
- Dart's server comes from a Flutter SDK or a Dart SDK
  ([ADR 0343](adr/0343-dart-and-flutter.md)), looked for on the server's thread after the trust
  check, by following links and reading metadata only: the finder runs nothing, downloads
  nothing and reads no version the project asks for. `[flutter] sdk`, in the person's
  configuration, decides alone when set. Else a link inside a trusted project,
  `.fvm/flutter_sdk`, may name a program outside it, the one case where a repository does. It
  is looked for from the file's package up to the root, then at the same place in a worktree's
  main repository, which must be trusted and record the worktree back. The link must lead, once
  every link is followed, to a directory under the version manager's `versions`
  (`$FVM_CACHE_PATH`, else `~/fvm`), which itself is not in the project. That directory, and the
  `dart` in it, must be this user's, and no one else may be able to change them or anything on
  the way to them. A link that fails gives no server, and `*Messages*` says why. With no link,
  the SDK is the one `flutter` or `dart` on `PATH` is in, then the version manager's default;
  a script on `PATH` that is in no SDK is passed over, as it could install one. What starts is
  the SDK's own `dart` program by absolute path, never the `flutter` or `dart` script that
  downloads it: with none there, no server starts. On Windows, which has no owners to check
  here, the link is not followed.
- sourcekit-lsp ([ADR 0346](adr/0346-swift.md)) starts for a trusted project alone, as every server
  does, for a Swift or an Objective-C file ([ADR 0364](adr/0364-objective-c.md)), and **trusting such a project
  runs its code**: the server builds a package in the background,
  which runs its `Package.swift` and its plugins, and may fetch its dependencies. oso sends it
  `bypassWorkspaceTrust = true`, so it takes these files of the project with no question of its own:
  - `.bsp/*.json` names any program, by path, and the server runs it as this user;
  - `.sourcekit-lsp/config.json` sets where the server builds and what flags the compiler gets, and
    can turn off the sandbox SwiftPM runs a package's manifest and plugins in.

  `buildServer.json` names a program as `.bsp/` does, and the server runs it whatever that setting
  is. An agent that can write in a trusted project can write all of these, as it can a build script.
  With `bypassWorkspaceTrust = false` in `[lsp.servers.sourcekit-lsp.options]` the server asks, oso
  answers with no choice, and it passes over `.bsp/` and `.sourcekit-lsp/`. From oso's environment it gets
  the base variables, `DEVELOPER_DIR`, `SDKROOT`, `TOOLCHAINS`, `SOURCEKIT_TOOLCHAIN_PATH` and
  `XDG_CONFIG_HOME`. When the program found is the system's `/usr/bin/sourcekit-lsp` and the toolchain
  it would take is not there, by metadata alone, nothing starts, as it could open an installer. An
  Xcode project that nothing serves is told by names alone, from the file's directory up to the root.

  For Objective-C it starts the `clangd` of its toolchain, never one of the project. Read from the public
  source of both, not tried: that `clangd` takes its flags from the server, not from the project's
  `compile_commands.json` itself, but the server reads that file, or a `compile_flags.txt`, and hands the
  flags on. It also reads the project's `.clangd` and `.clang-tidy`. What a project can do by these, next to
  oso's own `clangd` for C and C++:
  - **Flags:** set them, as for oso's own. A flag can name any file of this user to be read as a header.
  - **Plugins:** none, as in oso's own: `clangd` clears each `-fplugin` and `-load` before it parses.
  - **A server on the network:** none, as in oso's own: `clangd` refuses an index server that a project's
    `.clangd` names.
  - **Another compiler to run:** by `.clangd` or the flags alone none, as in oso's own: `clangd` runs the
    compiler a command names only for a `--query-driver`, and neither oso nor the server passes one.
    **But `.sourcekit-lsp/config.json` can add any argument to `clangd`'s,** `--query-driver` among them, and
    so have it run a program the project names, or ask an index server. oso's own `clangd` has no such file.
    It is no more than `.bsp/` gives, and `bypassWorkspaceTrust = false` passes over both.

  `swift-bind-xcode` (`Reach::Person`) runs `xcode-build-server`, a program of others, which writes
  `buildServer.json` in the project. It is found on `PATH`, never in the project, and starts only for
  a trusted project, checked again just before, with no shell, its input closed, in a process group of
  its own, and with the base variables, `DEVELOPER_DIR` and `TOOLCHAINS`. Its release 1.3.0 puts the
  names it is given in a shell's command, between single quotes, so oso refuses a project's or a
  scheme's name with a `'` or a control character, or that starts with a `-`. The prompts refuse what
  may be secret. oso asks before a file that is there is written again, and refuses a link by its name
  or anything at `buildServer.json.tmp`; both are looked at just before, not held. It runs Xcode's
  `xcodebuild`, which may reach the network for the project's packages, so no visit to a file starts
  it. `C-g`, 2 minutes, untrusting the project and leaving oso end its group. The last 64 KiB it wrote
  go to `*LSP*`, withheld from agents. The file it writes names a program that the server runs: that
  is so of any `buildServer.json`, as above.

  It is also told of files changed on disk: those the person saves under its root, and those that
  change under an open buffer, whoever wrote them, but for a name or a buffer that may hold secrets.
  Only paths go, no contents. Told that `Package.swift` changed, it runs it again. So an agent's save
  through the channel is not told until the person saves there (ADR 0118), while a change that a
  program outside oso makes is told at once: that program could run the project's code itself.
- ty ([ADR 0347](adr/0347-python.md)), Python's server, starts for a trusted project alone, as every
  server does. **Trusting a Python project lets it choose a program:** its own `.venv/bin/ty` runs
  before `PATH`'s, under the checks above. ty runs no Python itself, but a trusted project's settings
  for it (`ty.toml`, or `pyproject.toml`) can make it run `uv`, from its `PATH`, which leaves the
  project out. `uv` can fetch packages and build them, which runs their code. oso leaves this to the
  trust, and does not turn it off. An agent that can write in a trusted project can write these
  settings and the program, as it can a build script.

  From oso's environment ty gets the base variables and `XDG_CONFIG_HOME`, never `VIRTUAL_ENV`,
  unless the person's `[lsp.servers.ty] env` names it. In a worktree with nothing at `.venv`, oso
  sets `VIRTUAL_ENV` to its main repository's. That repository must record the worktree
  back, read before each start, and be trusted, as the list was when the person's visit or command
  last started the server: a start after a crash uses the same list. Untrusting it stops no server
  of the worktree's, which has a trust of its own. Its `.venv` must be a directory inside it, with
  a `pyvenv.cfg`, both this user's, and no one else may be able to change them or anything on the way
  to them. oso tells this by metadata alone. The worktree's ty reads the packages there, and the `ty` in
  it does not run for the worktree. It does for the main repository: a jump from the worktree into one
  of those packages visits a file of that trusted project, which starts its server as any visit does.
  On Windows, which has no owners to check here, nothing in a `.venv` is run or given. ty is told of
  files changed on disk, as sourcekit-lsp is.
- ruff ([ADR 0347](adr/0347-python.md), step 6) starts beside ty, in the same trusted projects, so
  **trusting a Python project lets it choose this program too:** its own `.venv/bin/ruff` runs before
  `PATH`'s, under the same checks. A worktree is not given its main repository's. ruff gets the base
  variables and `XDG_CONFIG_HOME`, and is told of files changed on disk. A project's settings
  for it choose rules, and may name another settings file to read, outside the project too. Of the
  settings that 0.17.8 takes from a project, none names a command, a program or a plugin. ruff can have
  `uv` format, from its `PATH`, but only when the editor's settings say so: oso sends none, so only the
  person's `[lsp.servers.ruff.options]` can turn it on. The rest of its server's source was not read;
  when tried, it was not seen to start another program or open a socket. It edits a buffer as any
  server does: by an action the person picked, or by formatting that the person asked for or turned on
  for saves.
- ocamllsp ([ADR 0378](adr/0378-ocaml.md)), OCaml's server, starts for a trusted project alone, as every server does. **Trusting an OCaml project lets it choose programs:** its own
  `_opam/bin/ocamllsp` runs before `PATH`'s, and with `_opam/bin` first in its `PATH`. This and the `dune` of its builds and tests, below, are the only exceptions to the rule that oso leaves the project out of a child's `PATH`. So whatever lies
  there as `dune`, `ocamlformat` or `ocamlformat-rpc`, or by another name that the server or dune starts, runs with the person's rights, and oso does not check those files.
  - `_opam` and its `bin` must be directories in the root, this user's, that no one else can change, and `ocamllsp` must lead to a regular file inside the root. oso tells this by metadata alone, before each
    start. On Windows, which has no owners to check here, nothing in `_opam` is run. A worktree is not given its main repository's.
  - **Opening an OCaml file also runs the project's compile-time programs** (ppx), by command lines that stand in `_build`. A `_build` that came with a project, as in an archive, is trusted with it.
    When tried, the server built nothing and tried no network.
  - An agent that can write in a trusted project can write all of these, as it can a build script.
  - It gets the base variables, and none that names the libraries of another switch. In a worktree under a name such as `.claude` it also gets `DUNE_ROOT`, the project's own path, so that dune reads that build and not the main repository's.
  - **What oso ends:** stopping the server, untrusting the project and leaving oso end the server's group, with dune and a compile-time program that hangs. When oso crashes or is killed it can end nothing: the system
    closes the server's input, and the server ends with what it started. If a compile-time program hangs then, the server, dune and that program go on until it ends.
- jdtls ([ADR 0356](adr/0356-java.md)), Java's server, starts for a trusted project alone, as every server
  does, from `PATH`, never from the project. **Trusting a Java project runs its code:** visiting its first
  Java file starts the import, which runs its Gradle build scripts, with the Gradle its wrapper names, and
  lets Gradle and Maven download what the build names.
  - A build file saved since runs nothing: the server says that it changed, and oso names
    `java-reload-project`. That command (`Reach::Person`, so no agent runs it) asks the server to import
    the project again, which runs its build each time. oso sends one fixed command name
    (`java.project.import`), and neither shows nor runs what the server's notification offers.
  - An agent that can write in a trusted project can write its build files, and the server's next start, or
    the person's next `java-reload-project`, runs them.
  - A Gradle daemon goes on for up to 10 idle minutes after oso ends or the project is no longer trusted.
    oso does not end it: it may serve the person's own `gradle` too.
  - Once a day at most, when it starts, the server asks `services.gradle.org` for Gradle's versions,
    whatever the project is. That tells the site that someone at this address runs it.
  - oso turns off the lookup that would send the hash of each jar in `lib/` to a public site
    (`referencedLibraries = []`), and its own entry never sends `bundles`, which loads code into the server.
  - In `[lsp.servers.jdtls.options]`, `import.gradle.enabled` and `import.maven.enabled` turn the imports
    off, `import.gradle.offline.enabled` and `import.maven.offline.enabled` the downloads,
    `import.gradle.wrapper.enabled` the wrapper, and `autobuild.enabled` the build after a save.
  - `M-.` into a library shows the class's text, which the server gives by request. oso opens no file for it.
    The server names a class with a `jdt:` URI: `oso-lsp` sends one of the form `jdt://contents/…` back to
    the server that gave it, reads none as a path and drops any other. It holds paths of this computer, so
    `oso-lsp` puts it in no answer and no log. The server itself writes one in a description, as a link:
    `oso-lsp` keeps the link's words and drops the address, and no agent gets a description.
  - That text may be anyone's, as a jar's is: it is at most 1 MiB, drawn as a file's is with control and
    invisible characters shown, and never run, saved or handed to a server or a restart. Its name is the
    server's, cut and on one line.
  - A class's buffer is withheld from agents (the author, 2026-12-25): the channel gives none of its text,
    rows, picture or name, and an agent's jump that leads to a class shows nothing. The person can still
    paste a region of it to a session, as from any buffer agents do not read.

  It gets the base variables, `GRADLE_USER_HOME`, `GRADLE_HOME` and `XDG_CACHE_HOME`, and is told of files
  changed on disk, as sourcekit-lsp is. Its data is in `jdtls/` in oso's state directory, one directory for
  each root, private to the user (`0700`), with an index of the project's code. The server is given the
  directory's open lock file, which is empty, and no other child of oso is. When a Java server starts, oso
  removes the directories of projects that are gone: only one whose name has oso's form, that is private and
  no link, whose `root` file names a path with that hash where nothing is, and which no server uses. The
  removal follows no link and stays on one file system.
- kotlin-lsp ([ADR 0359](adr/0359-kotlin.md)), Kotlin's server, starts for a trusted project alone, as every
  server does, from `PATH`, never from the project. **Trusting a Kotlin project runs its build once:** at the
  server's first start there it imports the project, which runs its Gradle build scripts, with the Gradle its
  wrapper names, or its Maven build, and lets them download what they name.
  - oso marks the project before it asks for that import, and never asks for a second by itself: not after an
    import that failed, a crash, or a restart. At every start the server is told to use no build tool, so a
    build file saved since runs nothing. oso then names `kotlin-reload-project`, which imports again
    (`Reach::Person`, so no agent runs it).
  - For as long as an import runs, and until oso has turned it off again, a build file saved runs the build
    once more.
  - An agent that can write in a trusted project can write its build files, and the first import, or the
    person's next `kotlin-reload-project`, runs them.
  - A Gradle daemon can go on after oso ends or the project is no longer trusted, by Gradle's default for up to
    3 idle hours. oso does not end it: it may serve the person's own `gradle` too.
  - The server is partly closed source. oso starts it with `--data-sharing=none`. When tried, its one request
    that no build made was to jetbrains.com.
  - `M-.` into a library shows the class's text, as jdtls's does, with the same bounds. Here `oso-lsp` sends back
    to the server only a URI of the form `jar:///…!/…` or `jrt:///…!/…` that it gave, reads none as a path, and
    puts it in no answer and no log. The request is the server's own command `decompile`, a constant in oso.
  - While an ask about such a text waits, and no longer, the text is open to the server that gave it, by the
    server's own URI: never as a file of the person's, and never to another server.
  - Who may read it is as with Java's: the person. Its buffer is withheld from agents, whose jump that leads to a
    class shows nothing.
  - The server's descriptions hold `command:` links, with paths in them. oso runs none: `oso-lsp` keeps the words
    and drops the address, in every server's Markdown.

  It gets the base variables, `GRADLE_USER_HOME`, `GRADLE_HOME` and `XDG_CACHE_HOME`, and is told of files
  changed on disk. Its directory is in `kotlin-lsp/` in oso's state directory, made, locked, given and removed as
  jdtls's, but one for a root: a second server waits up to 15 s for it, unless it is
  stopped or the project's trust is taken back meanwhile. The server keeps its index, which holds
  the project's names, in the user's cache directory, wherever oso points it; oso does not remove that.
- haskell-language-server ([ADR 0375](adr/0375-haskell.md)), Haskell's server, starts for a trusted project alone,
  as every server does, from `PATH`, never from the project. **Trusting a Haskell project means that opening a file
  of it runs its code,** at every start of the server and with no question:
  - the project's build, by Cabal or Stack, with what a `Setup.hs` or a `configure` does;
  - any program or shell line that its `hie.yaml` names;
  - the Template Haskell in its files and in its packages, each time a file is checked. It may do what the person may.

  No setting of the server that stops this was found.
  - The build may download packages. With Stack, the server runs `stack setup`, which may download and install the
    compiler the project names.
  - An agent that can write in a trusted project can write such code, and the server runs it as it checks the file
    or at its next start.
  - oso turns off the server's `eval`, which offers to run the code in a comment, and has it check only what is open.
  - A server's question is shown and gets none of its choices, so oso takes no offer of its own accord.

  It gets the base variables and those that say where the person's compilers, packages, settings and caches are
  (`GHCUP_*`, `CABAL_*`, `STACK_*`, `HIE_BIOS_CACHE_DIR` and `XDG_*`), and is told of files changed on disk. It keeps
  its builds and an index of the project's code in the user's cache directory. oso does not remove them.
- sql-language-server ([ADR 0348](adr/0348-sql.md)), SQL's server, starts for a trusted project alone,
  as every server does, from `PATH` or `~/.local/bin`, never from the project, with the base variables
  alone. It reads the project's `.sql` files. By its documentation it reads no settings from the
  project, and 0.3.1, tried in a sandbox, used no network, started no process and wrote no file. It is
  told of files changed on disk, as sourcekit-lsp is.

  **No built-in server connects to a database.** One that did would let a trusted project choose where
  credentials go, let a hostile database answer it, change live data through a code action, and bring
  a private schema into diagnostics that agents can read. An entry the person writes in
  `[lsp.servers.*]` may connect: a server that reads its connection from the project's files then
  connects where a trusted project says.

  SQL adds no C: its colours, its outline and its indentation are read in safe Rust, in `oso-core`.
- just-lsp ([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)), Justfiles' server, starts for a
  trusted project alone, as every server does, from `PATH` or Cargo's `bin`, never from the project, with
  the base variables alone. It reads the files a justfile imports, wherever they are, and runs `just`
  from its `PATH`, which leaves the project out, only when the person asks to format. When 0.13.1 was tried,
  no recipe, backtick or `shell()` ran by itself. It is told of files changed on disk, as sourcekit-lsp is.
- **oso runs a justfile's recipe, which is the project's own code,** only after the person picked it among
  just-lsp's code actions and answered `y` to a question that names the recipe and the file. Both commands
  are `Person`, so an agent can do neither. The recipe and the file are read from the command's arguments,
  not its title: the file must be the one of the buffer asked about, and the name one that `just` allows,
  so none reads as an option. The project must be trusted, at the question, at `y`, and just before
  the start, on the thread that starts it. oso runs `just --justfile FILE RECIPE` itself, with no shell, the
  `just` on `PATH` and never the project's, in the justfile's directory, with no input and an `M-&`'s
  environment, which has `SSH_AUTH_SOCK`. The session refuses to send a server the command that runs a
  recipe, whichever server declared it.

  The question tells nothing of what the recipe does. `just` reads the file as it starts, so another program
  may change it between the question and `y`; a recipe can run any other file of the project as well.
  A recipe marked `[confirm]` does not run: that is `just`'s own refusal when its input is closed, seen with
  1.52.0. Untrusting the project ends a recipe that runs, as `C-x k` in its buffer does; what the recipe did
  before stays. The log has the number of arguments alone, and what the recipe wrote is withheld from agents.
- **A debugging session** ([ADR 0371](adr/0371-a-debugger.md)) starts a debug adapter that the person installed, and the adapter
  starts the person's program. **The program runs with the person's rights,** what an agent wrote in it too, as in a run.
  - **It starts only at the person's command, and only in a trusted project,** which is looked at again just before the start.
    Nothing starts by itself, and nothing in a repository says what to debug: no `launch.json` is read. The build before it is a
    run (below). For a program that the person named it is the command that they take in the prompt. For a line of `cargo run` or `cargo test` it is oso's own
    `cargo build` or `cargo test --no-run` of the same targets, which the first line of the run's output shows. Where oso did not see the program built, it sends
    breakpoints only once the person says that it was built from the files as they are.
  - **Files with breakpoints that are not open** are read just before the build, on a thread: only in a trusted project, only regular
    files under its root, links followed, 8 MiB a file and 64 MiB in all, and none whose name may hold secrets. They are not shown to an
    agent, and the adapter gets their paths and line numbers alone.
  - **For a line that begins with `cargo run` or `cargo test`** oso runs the `cargo` on `PATH`, never the project's, with no shell, and trust is looked at just before.
    It gets a few known words of cargo's; any other is refused, as `--config` can name a program to run. One variable is added, `CARGO_PROFILE_DEV_DEBUG` or that of the
    profile asked for. Cargo runs the project's build scripts, as any build of it does. The program that cargo names passes the same look as one that the person names. A
    `runner` in the project's settings is not started. oso looks into those files under the root alone, passes over one larger than 256 KiB, and says only that one holds a runner or variables.
  - **The test at the cursor** is debugged by such a line, which oso makes from the file's path and the names in it, each checked to be a name. It shows before it runs the first time in a
    project, as a test's command does (below). Cargo names the program of tests; one that it built outside the root is refused.
  - **The list of programs in the prompt** is read only in a trusted project, on a thread: the `Cargo.toml` files of the root, of at most 500 members and of the
    directories above the person's file, all under the root, links followed, none larger than 256 KiB, and the names of files. Nothing is run. Names of programs and packages
    have only letters, digits, `-` and `_`; directories also `.` and `/`, and features those and `+`. Any other is left out, and so is one that begins with `-`, so that none can
    add a word to the line. No row is chosen until the person moves to it, and what runs is the line that they see.
  - **The adapter is `lldb-dap`:** the one that `[debug] lldb-dap` of the person's `config.toml` names, or else that of the chosen developer
    directory or the Command Line Tools, or else from `PATH` without the project. The one that the setting names must be a file that can be run, and neither it, links followed,
    nor the directory that names it may lie in the project; that is looked at at each start and again just before it. If it fails, or the setting has a mistake, nothing starts and no other
    is taken. **Who can write `config.toml` can name a program here,** as with the language servers. The adapter is found by metadata, and nothing is run to find it. It runs in an empty directory of oso's, made private and
    refused if it is a link, another's or holds anything; the program runs in the root, or in the directory under it that `cd` names before `cargo run`, and a program of tests in the directory of its package, which must be under the root too. The program is a regular file under the
    root, links followed, looked at just before the start. Its words are split with no shell.
  - **For a line that begins with `go run` or `go test`** oso runs the `go` on `PATH`, never the project's, with no shell, and trust is looked at just before.
    `-race`, `-tags` and `-mod` go on, each checked and in one word. What `-run` says goes to the program of tests alone. Any other flag is refused, as some name a program to run. The package is one below the root, never one to fetch. Go may fetch modules, or a newer Go that `go.mod` asks for, as any
    build of it does. The shell's `GOFLAGS`, which can name a program too, does not reach it unless the person names it in `[terminal] env`; what they set with `go env -w` does, as it is their own file outside the project.
    - The program is written to a private directory of oso's, `debug/go/<pid>-<n>`, and debugged only from there. It is removed as the session ends. At a start oso also removes such a directory whose process is gone: only one with exactly that form
      of name, never through a link, and only the files in it.
  - **The adapter for Go is delve,** `dlv`: the one that `[debug] dlv` names, looked at as the one of `[debug] lldb-dap` is (below), else from `PATH` without the project, else from Go's directory for programs, if that lies outside the project.
    It writes a settings file of its own into the person's home if there is none, and counts its use in Go's telemetry directory there, as `go` does.
    - **On a Mac delve opens a port on 127.0.0.1** as a program starts, for Apple's `debugserver` to connect back to it, and closes it at the first connection. oso opens none. That connection is delve's to guard: oso neither sees nor checks it.
    - **Delve would call a function of the program for a look that says so,** and take a text that begins with `dlv` as a command to itself. oso sends no such command in any way, and as a look nothing that begins with `call`, holds a comment, or has
      a `(` after a name, a `]`, a `)` or a `}`. By its source delve also refuses a call without `call` before it.
  - **For a line that begins with `python`** oso runs no command of its own: the adapter starts the program, with the project's `.venv/bin/python` if it passes the checks that a run of its tests makes, else with `python3` on `PATH`, never the project's. Both are looked at again just before, and so is
    trust. The file is a `.py` below the root, links followed. A few of Python's flags go on, each checked. Any other is refused, as `-c` holds a program. A test at the cursor is such a line, with the module `pytest` or `unittest`.
  - **For a line that begins with `uv run` or `poetry run`** oso runs that tool first, from `PATH` without the project, else from `~/.local/bin` if that lies outside the project, with no shell, and only while the project is trusted: `uv run … python -I -c …`, `uv sync --script …` and `uv python find --script …`, or `poetry run python -I -c …`. **This can use the network, write and run code,** as the same line in a
    terminal does: uv fetches packages and a Python, changes `uv.lock` and the environment, and builds packages. It runs only for a line that the person sent off. The tool gets the few variables that say where it keeps its files, beyond those of any run. The path that it says last is the Python that starts, looked at as a program that can be run; it may lie in
    the project or in the tool's own places. The file's first 64 KiB are read for its list of packages, and nothing in it is run for that.
    - The program gets `VIRTUAL_ENV`, that Python's environment, and a `PATH` with its programs first. These two go in the message that starts it, not in the adapter's environment.
  - **The adapter for Python is debugpy,** `debugpy-adapter`: the one that `[debug] debugpy` names, looked at as the one of `[debug] lldb-dap` is (below), else from `PATH` without the project, else from `~/.local/bin`, if that lies outside the project. One in the project's environment is not taken.
    - **For a program in a terminal the adapter starts a small file of oso's before its launcher.** oso writes it for each start to a private directory of its own, `0700` and only where nothing is yet, and looks before the adapter starts whether it is as written, the person's, no link and with no second name. It holds
      fixed text, and no name or word of the project's. It reads and writes no file, opens the one terminal that oso names, and becomes the Python that would have run there without it. Its two variables, that Python and the terminal's name, do not reach the program. The adapter still asks oso for nothing.
      Any process of the person's could open that terminal by its name, as any other terminal of theirs.
    - **It opens ports of its own on 127.0.0.1.** oso opens none for it and has no part in them.
    - **Showing a value runs code of the program:** a class's `__repr__` at each stop, and its properties as it is opened. It runs in the program, with the rights that the program has anyway. It is Python's exception from what is said of LLDB below.
    - **debugpy works any text out,** also one that is only looked at. As a look oso sends nothing but names, their fields and indexes that are names, numbers or plain texts. An expression goes only by the person's key, as ever.
  - **An adapter that speaks over a socket alone connects to oso,** and oso opens no port. Delve, for Go, does. The socket, `<pid>-debug-<n>.sock`, is there in the private directory only until the adapter is in, 60 s at most.
    Its path is no secret: it is an argument of the adapter, which every program of the person can read in the process list. **What counts is the check:** as soon as a connection is taken, the system says which user and process
    is at the other end, and only the adapter that oso started, or a process below it, is spoken to. One that is gone by then, or that the system does not name, is refused. A refused one is closed unread and learns nothing, but a
    program of the person's can hold up such a start by knocking, or by removing the file, as with oso's other sockets. On Windows such an adapter does not start.
  - **Neither gets a variable of the person's shell, of oso or of an agent's session,** but those that `[debug.projects."ROOT"] env` names for the
    programs of that project and its trusted worktrees: **a secret too,** and what an agent wrote in the program can read it. `PATH` and the loader's variables cannot be named. The values are read just before the
    start and go to the adapter in the message that starts the program, not in the adapter's environment, a command line or the log. For a Python program they go with the adapter's environment instead, which the program gets, and in no message. oso says the names alone. A program can print the values, and
    then they stand in its output, which is withheld from agents. Else the process module's list and
    `DEVELOPER_DIR` are all there is, and, where LLDB runs formatters (below), `PYTHONDONTWRITEBYTECODE=1`, so that Python writes no file beside them, and `CARGO_MANIFEST_DIR`,
    the directory of its package as cargo names it.
  - **For a Rust program LLDB runs Python that oso names:** the formatters of the toolchain, and then oso's own for enums, lists and strings. It runs with the person's rights, as LLDB does.
    - oso finds the toolchain by `rustc --print sysroot`, once the build is done and trust was looked at again. It is the `rustc` on `PATH`, never the project's, with no shell, five seconds at
      most and 4 KiB of answer. It runs where cargo did, so a `rust-toolchain.toml` there can choose the toolchain, as it did for the build. `rustup` is told to download none.
    - A formatter that lies in the project, links followed, is not loaded, and neither is one whose path holds a quote, a backslash, a backquote or a control character,
      which LLDB would read as more than a path.
    - oso's own is built into oso and written to a private directory of oso's, `debug/rust`. It is compared again just before each start and put right if it differs. A link there is replaced, not followed.
  - **On a Mac LLDB also runs a formatter of oso's own for a program that loads Objective-C's runtime** and is none of Rust's, for what its lists hold. oso reads that from the program's file, at most 64 KiB for each kind of processor, and runs nothing for it. It lies in `debug/objc`, written and compared as the one for Rust's enums, and Python writes no file there either.
  - **LLDB looks for no value's real type,** as that let a program hang, unless `real-types` says so for a project. Each start then says it. The one exception is an object of Objective-C whose declared type is `id`: for the row that shows it LLDB is asked for its class, as it asks itself for the text of an `NSArray`.
    By its source LLDB can run a small function of its own in the program for that, to learn the program's classes, and none of the program's.
  - **LLDB** takes no script from a program's debug information, and downloads none. The person's own `~/.lldbinit` is read.
    **An expression runs code in the program,** with the person's rights, so it goes only by the person's own key, one at a time, and never by itself.
    **A breakpoint's condition counts as typed:** the person typed it, and LLDB works it out each time the program passes there, in later starts too, as it is kept. It goes with the breakpoint to the program of that project alone, and never to an adapter
    that does not say that it can stop by one. LLDB's words on one that failed are known only in what LLDB says itself. They change a row of the window and nothing else.
    A look at a named value goes again at each stop. It is sent in the one way of the protocol for which LLDB ran nothing of a program in a trial of 2026-12-31, and is refused where the adapter does not offer that way.
    `RET` on a list goes the same way, with the name that the adapter gave for the value, and again at each stop while the list is open.
    No text goes in the way in which LLDB would take it as a command. One from a file that may hold secrets is not sent. An expression is in memory alone, and a condition in the breakpoints' private file too: no log and no agent gets either.
  - **What the program prints, where it stops and what called it is told to no agent:** the output's buffer and the one of the
    calls are withheld, and so is what the echo area says of a stop. A stop moves the cursor, which an agent can see. A path that the
    adapter names opens by itself only if it is a regular file under the root. One outside it opens only when the person goes to
    its call.
  - **A variable's value can be a secret,** and is as withheld as the calls it stands under: no message of oso's or log has one, and it goes
    to a session only by the person's `@variables` (below). The values are in memory alone, at most 2,000 of a call and 4 KiB each.
    Those of a stop stay to be compared with the next one's, and all go when the program ends. What has parts is asked for only once the person opens it, and what they opened again at the next stop.
    Some of them stand behind the lines of the code while the program stands, never in a file that may hold secrets. A picture for an agent leaves them out.
    For them LLDB is asked at each stop which lines declare the variables, which reads debug information and runs nothing of the program. The place it names is compared and never opened.
  - **macOS may ask for an administrator's password** the first time in a login session. oso neither sees nor answers that.
  - **A gate of the caller's is asked on the session's thread just before the start.** One that says no, or an end asked for
    by then, starts nothing. The adapter is never started again by itself. It gets the process module's environment and a
    group of its own. The log has the number of its arguments alone.
  - **An adapter can ask oso for nothing:** each of its requests is refused, those to start a program too. What it sends is
    bounded and never logged.
  - **A program in a terminal** (`C-c b D`, macOS only) is started by oso itself, as its own child, and not at an adapter's word. The system leaves it halted before its first instruction, and the adapter is told its number and attaches. Trust is looked at again just before. The adapter is not told
    the program's arguments or variables. The number is no other process's: oso does not ask for its child's end before the adapter has answered, or for 60 s after that end. A program that the adapter may not have, or that loses its terminal before, is ended and has run nothing.
    It reads what is typed in the terminal and has the person's rights. No agent reads that terminal, whatever the person allows others.
  - **What oso ends is proven.** oso notes the adapter's processes at the program's start, at each stop and before the end,
    from the adapter down as macOS lists them, each by its number and when it started, and checks both before each signal. It
    never signals a number that an adapter names. Elsewhere than on macOS the system gives no such list, so there oso ends
    the adapter's group alone. A program in a terminal is oso's own child, so oso knows its number itself and ends it with the rest.
  - **When the person ends the session,** the program ends, or trust is taken back: the adapter is asked to end the program,
    and gets 5 s. Its input is closed, and it gets 5 s to end; then `SIGTERM` to its group, 5 s, and `SIGKILL`. What an
    adapter that ended left in its group gets the same 5 s if oso noted it, else a quarter of a second. Then each
    process noted that is still there gets `SIGTERM`, 5 s, and `SIGKILL`: the program, whose group is another, and what it
    started. An adapter that floods or breaks the protocol is ended the same way; after one that died, what it left is.
    A process whose parent ended before oso looked is not found, and stays.
  - **When oso quits or restarts,** each adapter is asked to end its program, as when the person ends the session, and oso
    waits for them at most 1 s, all together. What is left then gets `SIGTERM`, the adapter's group and each process of its
    that is found, and oso does not wait for that. So past that second **a program that ignores `SIGTERM` can stay.** No
    session is carried over a restart.
  - **When oso crashes or is killed,** oso can end nothing. The system closes the adapter's input, and it is left to the
    adapter to end the program. In a trial of 2026-12-28, Apple's `lldb-dap` did so with a program that stood at a
    breakpoint. Of a running program in a terminal there was one trial, on
    2027-01-02: oso was killed a moment after the start, the adapter and the program were there after 10 s, and about 20 s after the kill they had ended by themselves. A program that runs without a terminal was not tried. An adapter that ignores its closed input stays, and so does the program. The next
    oso does not look for them.
- **A run of a project's build or tests** ([ADR 0361](adr/0361-running-builds-and-tests.md)) is a command the person typed,
  so it runs in any project, trusted or not, as `M-!`, `M-&` and a terminal do: by the person's shell, with an `M-&`'s
  environment and the variables that `[run] env` names, no input and no terminal. `compile`, `recompile` and every other command of it are `Person`, and nothing
  runs by itself when a file or project opens. On a save nothing runs either, unless the person turned on `run-on-save-mode` for that project,
  below. The log has the number of arguments alone.
  **What a project's own files offer to run** (a justfile's recipes, a makefile's targets, `package.json`'s scripts, and the
  build and tests of cargo, go, swift, cabal, stack and dune) is listed in `compile`'s prompt only in a trusted project. In another, no file is
  read for it. Only regular files whose real path is under the root are read, off the UI thread, to 1 MiB each. A name is at
  most 100 letters, digits and `_ - . : / @` and never starts with `-`, so it is no option and no variable; others are left
  out. A row shows just what runs: one of twelve programs, found on `PATH` and never in the project, and its words, with no shell.
  **`dune` alone may be the project's own:** if anything is at `_opam` in the root, it is `_opam/bin/dune`, which runs with `_opam/bin` first in its `PATH`, so the compiler and all else
  there runs with the person's rights. The row shows that path. It passes the checks of ocamllsp's switch right before each start, or nothing runs. dune is told its root, so that it builds no project around this one.
  It may fetch packages where the project has a `dune.lock` or turns that on; that was read, not tried. As oso quits, dune is asked to end by `SIGTERM` alone, as it then ends its tests, which are in process groups of their own.
  So a dune that takes no notice of that would stay, and a test may go on when dune is killed, as by a second stop.
  With tests it also gets two variables of oso's own, which tell alcotest how much to show.
  One test of alcotest's is started by `dune exec`, with the group's name in a pattern that holds each sign of it as it is, behind `--`, and not at all where it has a `%{` that dune would fill in. That run gets both signals.
  No row that came from a file is chosen in that list until the person moves to it. The project's trust is looked at again just before the
  program starts, and taking it back stops the run. The same row picked again later, or run by `recompile`, is under the same
  rules; what the person types or edits is theirs, and goes to their shell in any project. `npm`, `pnpm`, `yarn` and `bun` put
  the project's own `node_modules/.bin` on the `PATH` of a script. `pnpm`, `yarn` and `bun` may fetch the version of themselves that the
  project names. What a recipe or a script does is the project's: the row shows its name, not its text.

  **The recipe or the target at the cursor** of a justfile or a makefile (`run-test-at-point` there) is such a row, under the same rules, but the
  cursor chooses it, in the text of the buffer, saved or not. It runs only if it is one that the list would have, from the file that `just` or `make` takes in that directory, and nothing runs
  between two of them. The first time for each one the command is shown in `compile`'s prompt, selected, and `RET` runs it. After that, or once it was run from the list, the key
  runs it at once, whatever the recipe does by then, until oso ends or restarts. No question comes before each run, as one does for a recipe that a server offers.

  **Tests** (`run-test-at-point`, `run-test-file`, `run-test-all`) are under the same rules: only in a trusted project, looked at
  before anything is read and again just before the start, with no shell, and `cargo` or `go` from `PATH`, never the project's. oso
  makes the command from the path of the file, the names of the tests in it, and which of `Cargo.toml`, `go.mod`, `lib.rs` and
  `main.rs` are there, links out of the root left out. A name is an argument of its own, holds only what the language allows in one, and
  is never an option or a pattern of its own. The first time for each project and tool the command is shown in `compile`'s prompt,
  selected, and `RET` runs it; that is forgotten as oso ends, but for `oso-restart`. A test is the project's code. `cargo` and `go` may also fetch crates,
  modules, and the version of themselves that `rust-toolchain.toml` or `go.mod` names: that was not tried. What a test wrote is
  read for the counts, the names and the places that the echo area and `*tests: NAME*` say. A test can fake them, so a run whose
  program failed is never said to have passed. `*tests: NAME*` is withheld from agents, as the output is.

  **Tests again on save** (`run-on-save-mode`) is off in every project. Only the person turns it on, for one trusted project where a test command
  ran since oso started; no setting, no file of the project and no agent does. Each save that the person starts there then runs that project's
  last test command again: the same program and words, with no shell, never a command that was typed. It ends when the person turns it off, takes
  the trust back, or ends oso; `oso-restart` does not hand it over. The trust is looked at again before each start. An agent's save starts no
  run, also one that the person's `y` let go: it waits in that buffer, and the modeline says so
  ([ADR 0118](adr/0118-what-an-agents-open-or-save-starts.md)). A file that changed on disk starts none. **What this changes:** the run takes the
  project as it is on disk. So what an agent wrote there, or edited in a buffer that the person then saves, runs at the person's next save, without
  a key for the run and perhaps before they looked at it. While an agent works in the project, the mode is best left off.

  **Python's tests** run by the project's own environment, `.venv/bin/python` in the root, with `-m pytest` or `-m unittest`:
  a second program that **trusting a Python project lets it choose.** The prompt of the first time shows that path, and not
  where the link leads. With nothing at `.venv` it is `python3` from `PATH`; for a worktree, see below. A `.venv` that is
  there and fails a check is not passed over: oso says why, and nothing runs. The run's thread checks, by owners and modes
  alone, right before each start and not only at the first prompt:

  - `.venv` and its `bin` are directories in the root and no links, and `pyvenv.cfg` is a regular file under the root. They
    and the link `python` are this user's, and only this user or root can change them or the way to them.
  - The link may lead out of the root, as it mostly does, to the Python that the environment was made with. There it must be
    a regular file that can run, this user's or root's, and not every user may change it or the way to it. A directory like
    `/tmp`, where each entry stays its owner's, passes.
  - **That a group may write there is accepted,** as Homebrew's own directory is its group's, `admin`, to write: a stricter
    rule would refuse its Python. Inside the root it is refused. A program from `PATH` has no such check at all.

  **What this does not stop:** a trusted project, or an agent that can write in it, can lead the link to any program of this
  user or root, which then gets those words. It could put the same in a test, which runs anyway. A change made between the
  check and the start, moments later, is not caught either. Access lists are not read, so one that lets another user write is
  not seen.

  **On Windows** oso reads no owners, so every `.venv` fails the check: where one is there, oso says so and nothing runs, not
  `python3` from `PATH` either. That runs only where none is there.

  **A worktree with nothing at `.venv`** runs its tests by its main repository's, under the same checks in that directory.
  Both must be trusted, and the main repository must record the worktree back; that is looked at again before each start. If
  it is not trusted, does not record the worktree back, or has a `.venv` that fails a check, oso says why and nothing runs.
  In the first two cases oso does not look for a `.venv` there, so nothing runs also where there is none. Only where a
  trusted one that records the worktree back has none either is it `python3` from `PATH`. The prompt shows the whole path of
  the main repository's `python`. The packages there may be another branch's. Taking back the worktree's trust stops the run;
  taking back the main repository's stops the next start.

  **Ruby's tests** run by `rspec`, `ruby` or `rake` from `PATH`, never one in the project, under the rules for `cargo` and
  `go` above. With a `Gemfile.lock` beside, it is `bundle` from `PATH` that starts, as `bundle exec rspec`. It runs the
  project's `Gemfile`, which is Ruby, and then **the `rspec` or `rake` of the gems, which may stand in the project itself**,
  where its `.bundle/config` says. That is the project's code, as its tests are, and oso checks none of it. **`bundle` may
  also fetch** the version of itself that `Gemfile.lock` names, and missing gems where its settings, also the project's own,
  say so: neither was tried. Options in the project's `.rspec` apply too.

  **Node's tests** run by `node --test` from `PATH`, never one in the project, under the rules for `cargo` and `go` above,
  and only where the `test` script of the nearest `package.json`, no higher than the project's root, is `node --test` with
  nothing after it but files. oso reads that script to choose, and never runs it; with more in it, or a `pretest` beside it,
  oso runs nothing. One that is over 1 MiB, that cannot be read or that leads out of the root is not passed over for one
  further up: nothing runs. The test files and what they load, `node_modules` too, are the project's code.

  **`node` takes a file's path as a pattern,** and `[id]/a.test.js` runs `i/a.test.js`. oso escapes `[ ] ( )`. A path runs
  nothing if it has another sign than letters, digits, blanks and `_ - . ~ + @ $`, or if it begins with `-`, which the `node`
  that runs the file reads as an option even after `--`. A test's name stands in a pattern with its signs escaped, between
  `^` and `$`; one with a control character runs nothing. This was tried with Node 26.5 on macOS, not on Windows.

  **vitest's and jest's tests** run by the project's own `node_modules/.bin/vitest` and `node_modules/.bin/jest`: a third
  program that **trusting a project lets it choose.** One runs only where the `test` script of the nearest `package.json` is
  `vitest`, `vitest run`, `vitest --run` or `jest` alone, with no `pretest` beside it, by the same reading as for Node's. It is
  the one in the nearest `node_modules/.bin` from there up to the project's root, never above it nor from `PATH`, and the
  prompt of the first time shows its path. It is checked as the command is made, and right before each start by the run's thread, as a language server there: its
  links must lead to a regular file under the root, this user's, and no one else, a group neither, may change it, a directory
  or a link on the way. One that fails is not passed over: oso says why, and nothing runs. So it is with a store of packages
  outside the root, and with every one on Windows, where oso reads no owners. A worktree takes none from its main repository.

  **What this does not stop:** the file is a script that starts `node` from `PATH`, and it loads the rest of `node_modules`
  and the project's settings, such as `vitest.config.ts`, which are code. oso checks none of that: it is the project's code,
  as its tests are. A change between the check and the start is not caught.

  **vitest takes a file by a part of its path,** so another file of the project whose path holds this one runs too, and the end
  says how many did. A path runs nothing if it has another sign than letters, digits, blanks and `_ - . ~ + @ $ , = ! % & ; ' ( ) [ ] { }`;
  one that begins with `-` gets `./` before it. A test's name stands in a pattern as for Node. This was tried with vitest
  5.1.2 and jest 30.5.2 on macOS.

  **A Dart package's tests** run by the `dart` program of the SDK that Dart's server uses, and a Flutter package's by its
  `flutter`, found and checked in the same way (above, "Dart's server comes from"), so a link in the project can choose among the
  SDKs that the version manager has installed, and no other. It is looked for as the command is made, and again right before each
  start: if it is then at another path than the one the prompt showed, nothing runs. `[flutter] sdk` and `env` count there as they
  were when the command was made. `pubspec.yaml` tells whether the package is Flutter's; it is only read. `flutter` is a script of
  the SDK, which first downloads and builds what the SDK lacks, as after an upgrade.
  Nothing runs for a file in `integration_test/`, nor on Windows.

  **A run may reach the network:** both get the package's dependencies first if they are not up to date, and may then change
  `pubspec.lock`. The prompt of the first time says `may get packages`. They get the variables that `M-&` does, and `PUB_CACHE`
  and `PUB_HOSTED_URL`; `flutter` also `FLUTTER_STORAGE_BASE_URL` and those that the person names in `[flutter] env`. **What this
  does not stop:** the tests, the packages and `dart_test.yaml` are the project's code or choose what runs, with the person's
  rights.

  A path runs nothing if it has another sign than letters, digits, blanks and `_ - . ~ + @ , = ( )`; one that begins with `-` gets
  `./` before it. A test's name stands in a pattern as for Node. **What `dart` and `flutter` get over the network was read in
  their source, not tried:** the trials had none.

  **A Swift package's tests** run by `swift test` of the `swift` on `PATH`, never one in the project, under the rules for `cargo` and
  `go` above, where the nearest `Package.swift` is, no higher than the root. `swift` runs that file and the package's plugins, which
  are code. **It may also fetch the package's dependencies** and change `Package.resolved`; the prompt of the first time says
  `may get packages`. That was not tried. The names of a test, of the types around it and of its target stand in a pattern, and
  hold only letters, digits and `_`; one with another sign runs nothing at the cursor, and of a file its whole target.

  **Haskell's tests** run by `stack` or `cabal` from `PATH`, never one in the project, under the rules for `cargo` and `go` above, where
  the nearest `stack.yaml`, `cabal.project` or `.cabal` file is, no higher than the root. Both run the project's build, with what a
  `Setup.hs`, a `configure` or Template Haskell does. **Both may also download packages, and `stack` a compiler, which it installs;** the prompt of the
  first time says so. That was not tried. The three files are only read, to 1 MiB each and never outside the root. The names of a
  package and of a suite hold only letters, digits, `-` and `_`, and never start with `-`. A test's name is what the file says,
  within one argument that starts with an option of oso's: quoted for tasty's pattern and for the words that `stack` takes apart. One with
  a control character runs nothing, nor one with a `$` before a letter, which `cabal` would fill in. They get the variables that
  `M-&` does, and those that say where the person's compilers, packages and settings are (`GHCUP_*`, `CABAL_*`, `STACK_*` and
  `XDG_*`), as Haskell's server does.

  **`swift` alone is asked to stop by `SIGINT`** and has 30 s before `SIGKILL`, where every other run gets `SIGTERM` and 5 s; so is a program
  of `[run]` that is named `swift`. The signal goes to the same group, the one that oso made for the run. `swift test` runs the tests in
  another group, which oso does not signal: `swift` ends it, and on `SIGINT` alone. **What this does not stop:** a second stop
  sends `SIGKILL` at once, and so does the end of oso while tests run. `swift` cannot end them then, and a test that hangs goes on
  until the person ends it. The same holds for a `swift test` that the person typed, or that a recipe, a makefile or a script of the project
  runs, as that run gets `SIGTERM`. oso looks for no process that it did not start.

  **A Gradle project's tests** run by the project's own `gradlew`, the nearest no higher than the root, and by the `gradle` of `PATH`, never
  one in the project, only where there is none. `gradlew` is a file of the project that runs with the person's rights: only in a trusted
  project, looked at again right before each start, under the root with its links followed, the person's own, and with no one else able to change
  it or the way to it. One that fails this runs nothing, and `gradle` does not run in its place. The prompt of the first time shows its path. **`gradlew` may
  download the Gradle that `gradle/wrapper/gradle-wrapper.properties` names, from the address written there, and run it;** the build may download
  packages. The prompt says both. They get the variables that `M-&` does, and `JAVA_HOME` and `GRADLE_USER_HOME`.

  A test's name follows its class in one word after `--tests`. The names of the package and the classes hold only letters, digits, `_` and `$`; a name
  with a `*`, which Gradle reads as any, or a control character runs nothing.

  **oso hands Gradle a script of its own,** which Gradle runs as code: `runs/oso.gradle` in oso's state directory, `0600` in a directory that is
  `0700`. It is oso's fixed text, with nothing of the project or the person in it. Before each run it is read, and replaced, whole or not at all,
  if it has another text, is a link, has a second name, or others can change it. If that fails, nothing runs. It stays when oso ends.
  **Gradle's background process goes on for up to 10 idle minutes** after the tests, also when oso has ended or the project is no longer
  trusted; one that ran before keeps its own time. oso does not end it: it may serve the person's own `gradle` too. **What this does not stop:**
  the build and the tests are the project's code, and another program of the person's own could change the script between the look and the
  start, as it could change oso's other files.

  **A Maven project's tests** run by the project's own `mvnw`, else by the `mvn` of `PATH`, never one in the project, under the rules for Gradle above.
  **`mvnw` may download the Maven that `.mvn/wrapper/maven-wrapper.properties` names, from the address written there, and run it;** the build may
  download packages and plugins, and runs them. The prompt says that it may download. They get the variables that `M-&` does, and `JAVA_HOME` and
  `MAVEN_USER_HOME`. A test's name and those of its class and package stand in one word, `-Dtest=…`, and hold only letters, digits, `_` and `$`; the test's
  own name may have plain blanks between them, as Kotlin's do. oso hands that word over as one argument and starts no shell of its own, but `mvnw` and
  `mvn` are shell scripts. Those of Maven 3.6.3 and 3.9.9, and `mvnw`, pass each argument on whole and do not read it again as a command (by
  their source). One that did would run no command of the name's, as these signs make none, but a `$` could take in a variable's value, and of a
  name like `adds deploy` Maven would run `deploy` as a step of the build. Maven 4 was not tried. The
  names of the directories after `-pl` only letters, digits, `_`, `-` and `.`, with a letter, a digit or `_` first. Another sign runs nothing. oso
  reads each `pom.xml` from the file up to the root as text, to 1 MiB each, for the parts it names.

  **A CMake project's tests** run by two programs, `cmake --build DIRECTORY` and, only if it ended with 0 and was not stopped, `ctest`, both
  from `PATH` and never the project's, under the rules for `cargo` and `go` above. The prompt of the first time shows both. The project's
  trust is looked at again before each, and a stop reaches the one that runs. They run in the nearest directory with a build, no
  higher than the root and not by a link that leads out of it. A build is a directory with a `CMakeCache.txt`, directly in that directory, in its
  `build/` or in its `out/build/`. oso reads those files, to 1 MiB each, and never makes or sets up a build. One whose cache names a source
  outside that directory, as a build copied into a worktree does, runs nothing, nor does one whose cache names another place than its own,
  or none. **The build's directory goes into the words of both programs,** as one argument each: only a name of ASCII letters, digits
  and `_ - . : / @` that does not begin with `-`. Nothing that a file says goes into them. With several builds the person picks one in the prompt, which
  shows the exact command of the selected one. The pick holds until oso ends; a command for a build that they did not take shows first. The
  kind that it shows, as `Debug`, is the file's word, and shows only as letters and digits. **What this does not stop:** the build and CMake's
  files say which compiler, which tool and which test programs
  run, with the person's rights. The build sets the project up again when those files changed, and that may fetch what the
  project names; the prompt says `may get packages`. That was not tried.

  **The person's own commands** of `[run]` in `config.toml` take the place of those that oso makes for tests. Nothing in a repository sets
  one. They are under the rules for `cargo` and `go` above: only in a trusted project, looked at again just before the start, with no
  shell, and shown the first time; one that is written differently since shows again. The program is a name that `PATH` finds
  outside the project, or an absolute path; one that is in the project, or whose links lead there, does not run. oso checks no owner
  of it, as of no program from `PATH`. A command that stands for a project counts in its worktrees too, if the person trusts
  the main repository and it records the worktree back. A project's own `compile` there is only a row in `compile`'s prompt, in
  a trusted project, and goes to the person's shell once they take it.

  A file's path and a test's name are put into the words once, and never read again for what they hold. A path that begins with `-`,
  `@` or `+` gets `./` before it, and a name that begins so at the start of a word runs nothing, nor does one with a control
  character. **What this does not stop:** what else a program reads in such a word, such as a pattern, is between the person's
  command and that program.

  **A variable that `[run] env` names goes to every run,** so to the tests of every trusted project, **a secret too,** and to the commands
  that the person types in any project. `PATH` and the loader's variables cannot be named. The log never has a value.

  Before it starts, `y` to a question saves the project's unsaved files, as `C-x s` does; that question too is the person's alone.

  **The build runs the project's code with the person's rights,** outside any limit an agent works under. An agent that may
  edit but not run commands can write a test that the person's key then runs, as it can write what a language server of a
  trusted project runs. The person decides by looking at the change first.

  **`oso-restart` hands over** the commands that ran, the last one and the last test of each project, and which test commands
  the person has seen and which of a CMake project's builds they picked, so that those do not show again. They go in the restart's state, between the two instances alone and never
  through a file. A command that a secret was yanked into never goes, nor does what a run wrote. A command that ran with no shell
  goes as its program and its words. If the new oso cannot read those whole, or finds a program that oso itself would not make, it
  drops the command: as text the person's shell would run it. Nothing runs by the restart, and the project's trust is looked at
  before each start as ever. **What this changes:** a test command that the person agreed to once runs at their key in the
  new version too, until oso ends. For cargo's tests that also holds for debugging the one at the cursor, as both are agreed to together.

  What a run wrote is outside text. It is cleaned as an `M-&`'s, kept in memory alone, to 8 MiB and 2,000 places, and
  withheld from agents, as a command may print a token; so are the echo area's words of it. A path it names is looked at
  only when the person asks to go there, off the UI thread, and never one on another computer or a device. Going to another
  test in `*tests: NAME*` asks so too: its file shows in the code window beside, only a regular one under the root, links followed,
  and none if several have its name. `next-error` opens
  only a regular file under the root, links followed. `RET` in the run's buffer opens one elsewhere too, as `C-x C-f`
  would, and says so; a file whose name may hold secrets opens as such.

  A name with no directory is looked for among the project's files, by their names alone, with `project-find-file`'s walk
  and limits, never in a root that is or holds the home directory, and following no link. Several files of that name are
  offered to the person in a prompt, whose contents agents do not see. Nor do they see the list of a run's errors, though
  they may read the open list of a language server's places. With a run, the text of the project's open files as it began is
  kept in memory, to find its lines again after edits, never that of a buffer that may hold secrets. The directory that `make` says it enters is outside
  text too: a file found by it opens under the same rules.

  A run goes on until it ends, its buffer is killed, the person stops it, or oso ends or restarts, which name it first. A
  program that made a session of its own is not reached, as with `M-&`.
- terraform-ls ([ADR 0387](adr/0387-terraform.md)), Terraform's server, starts for a trusted project alone, as every
  server does, from `PATH`, never from the project, with the base variables and `CHECKPOINT_DISABLE=1`, which keeps Terraform
  from looking for a newer version of itself. **It gets no `terraform`:** it is started by
  `process::spawn_finding_no_programs`, with a fixed `PATH` that holds no program and that no caller chooses. On Windows, where a program is found in
  other places too, that promise cannot be made, so it does not start there without the setting below. Nor does it start through a program
  that stands in for it, a script or a link to one of another name: mise's shim, by its source, adds folders of the configured tools to the server's `PATH`. Each of these was seen when 0.39.1 was tried with `terraform` 1.17.3, as soon as a
  file was open, and none without it:
  - `terraform providers schema` asks the project's remote backend for the state, which with a real one takes the person's credentials.
  - It starts the providers in the project's `.terraform/`.
  - It prints lines of a broken `.tfvars`, values included, which the server writes into its log, and oso into `*LSP*`.

  `runs_terraform = true` under `[lsp.servers.terraform-ls]` gives it one. It is read from the person's configuration, so a project
  cannot set it. The server reads the project's `.tfvars` files by itself either way, and gives places in them: oso shows such a place
  without its line, tells agents the place alone, and drops what the server reports of such a file.
- roslyn-language-server ([ADR 0390](adr/0390-csharp.md)), C#'s server, **is off until the person turns it on** by `enabled = true` under
  `[lsp.servers.roslyn-language-server]`, which is read from their configuration alone. Then it starts for a trusted project, as every server does,
  from `PATH`, then `~/.dotnet/tools`, never from the project, with the base variables, `DOTNET_ROOT`, `DOTNET_CLI_TELEMETRY_OPTOUT=1` and
  `DOTNET_GENERATE_ASPNET_CERTIFICATE=false`. Trust does not say enough here, as it speaks of the project's code and not of what the server's maker
  collects. Seen when 5.13.0 was tried:
  - Loading a project runs the steps of its MSBuild files, and such a step started a program. By its design, analyzers and source generators of
    the project's packages run inside the server.
  - With `--telemetryLevel off` it wrote the Mac's and the disk's serial number, in plain text, into a file below
    `~/Library/Application Support/Microsoft/DeveloperTools` at its first start, and looked up an address on the network at every start. No
    option against either was found in its source.
  - It ran `dotnet restore` by itself, which goes to the addresses that the project's `nuget.config` names. oso turns that off by the server's
    own setting.

  By its source, a project's `.vscode/settings.json` may name a solution outside the project, which it then loads. This was not tried. oso never
  starts it with `--daemon-mode`, in which it outlives oso.
- docker-langserver ([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)), Dockerfiles' server, starts
  for a trusted project alone, as every server does, from `PATH`, never from the project, with the base
  variables alone. When 0.15.0 was tried, it started no process.

  **It asks Docker Hub for an image's tags** when it is asked for completion in the tag of a `FROM`, which
  sends the image's name out, a private registry's too, and no setting turns that off. So oso asks no server
  for completion where a Dockerfile's `FROM` may be, a person's own entry's neither. In the trial no other
  request of oso's tried the network. oso does not hold the server's network back, so a later release that
  looks an image up for another request would send its name out unseen.
- `flutter daemon` ([ADR 0343](adr/0343-dart-and-flutter.md)) starts only at the person's command,
  for a trusted project, checked again just before, from the SDK found as Dart's server's is, by
  absolute path, and runs in the SDK's directory. One serves every trusted project with that SDK,
  and it ends once one of them is no longer trusted, after 10 minutes with no question, and with
  oso. Signals go to it alone, so an emulator it started stays open. What it writes is bounded: 4 MiB
  a line, 256 devices and 256 emulators; device names reach the prompt and the echo area, never the
  log or `*Messages*`. It gets the base variables, the Flutter, Android, Java, Ruby and Xcode ones ADR
  0343 names, `SSH_AUTH_SOCK`, and those the person names in `[flutter] env`. An answer that may be
  secret is not given to it.
- `xcrun simctl` ([ADR 0357](adr/0357-a-device-pane.md)), on macOS only, starts only for the list of an agent's `device_ask` and, after the person's yes to it, a boot (ADR 0382), for the person's
  device commands (`Reach::Person`), for their `flutter-select-device` and `flutter-run`, and for the stills of a device they opened, while a window shows it
  and oso has the focus, also after a restart. It runs as `/usr/bin/xcrun`, with no shell, at the root
  directory, with the base variables and `DEVELOPER_DIR`. No project or file starts it, and an agent only by that ask.
  For the two Flutter commands (step 6) it starts only in a trusted project, after `flutter daemon` has told of iOS
  simulators: for the list, and to turn on the one the person chose, or the one kept for the package or named in
  their configuration. The trust is checked again before the app runs. It is asked for
  six things: the list, a boot, the wait for one, a still, a shutdown and, from step 4, a paste. All but the
  list name the device by a
  UDID that reads as a UUID, never as `booted`. Each call has a limit: 10 s, and 180 s for a boot's
  wait; 4 MiB is read of a list and 64 KiB of what another call says. Past it, and at oso's exit, oso
  ends its own child's group. A boot goes on in the system's simulator service. oso shuts a device down
  only after a question, and at an exit it does not wait for that. It never erases, creates or deletes
  one of the person's. A dev build may name a stand-in for each program, `OSO_DEV_SIMCTL` and `OSO_DEV_DEVICE_HELPER`; a
  release has neither.
- `xcrun devicectl` (ADR 0357, step 3), which also comes with Xcode, starts the same way and only for the
  person's `device-rotate`, with `device orientation set --device`, the device's UDID and `portrait` or
  `landscapeLeft`. Its limit is 10 s. It speaks to a service of the system's, which may run on after it.
- What a device shows is outside text, and may be private. A device's name and what `simctl` says are
  cleaned and cut, and reach the prompt, the echo area and the device's buffer, never the log or
  `*Messages*`. The buffer is withheld from agents, and its window is painted over in the picture of oso
  they may get. `simctl` writes a still only to a file, so oso makes that file first: new, `0600`, in a
  `0700` directory of this process, `device-stills/PID-START` in the state directory. After the call
  it is opened with no link followed, and refused unless it is a plain file with one name, this user's,
  still `0600`, not empty and at most 32 MiB. Its name is removed at once; oso keeps the open file while
  its picture shows. The view helper decodes it in its sandbox, as any picture. The directory goes at
  exit; after a crash, a later start's first still removes those of processes that are gone. `s` writes
  a picture to a new file the person names, never over one or through a link.
- A device's live picture ([ADR 0357](adr/0357-a-device-pane.md), step 2) comes from a helper of oso's, a
  process of its own, which `oso-device` starts and speaks to. oso looks for it only beside its own
  executable, where links lead, and starts it only for a device whose buffer the person opened, or let an agent open, while a
  window shows it and oso's window is not covered or minimised, also after a restart. No project or file
  starts it, and an agent only by a look at a device lent to it, for that look and at most 10 s. It gets the
  device's UDID, the path of the Xcode that `DEVELOPER_DIR` or `xcode-select`
  names, the base variables, its channel and no shell. oso trusts nothing it says. It refuses a side over 4,096 pixels, a row shorter than its
  pixels and a frame over 64 MiB before it makes any memory. It makes the memory itself, with no name and a
  size that cannot change, and maps it only to read. Each frame is copied out within its bounds, so a
  helper that breaks its word only makes wrong pixels. Messages are at most 256 bytes, and any that is
  not whole and known ends the helper. It has 5 s to its first frame, and three early ends in a row are
  the last until the person asks again. It is killed when no such window shows the device any more: it leads a
  process group of its own, and the whole group is killed before it is reaped. If oso is killed, nobody signals
  it, and it ends within some 3 s as its channel closes.
  The last frame stays in oso's memory until the device's buffer is gone or a newer picture comes. It is
  never written to disk, and the device's window is painted over in the picture agents may get, as with a
  still. What the helper gives as a reason is cleaned and cut before the echo area shows it.
- **An Android emulator's interface** ([ADR 0380](adr/0380-an-android-emulator-in-the-device-pane.md), step 3): the device
  helper, and never oso itself, speaks to an emulator that runs, by runs of `/usr/bin/curl`. It finds an emulator by the file that the emulator writes into
  `~/Library/Caches/TemporaryItems/avd/running`, opened with no link followed. The folder and the file must
  belong to the owner of the home directory and be writable by nobody else. The process named must run, must
  have begun before the file was written, and its program must be called `qemu-system-…`: a program that
  the person runs could take that name, and would then get only the token it wrote itself. The address is
  `127.0.0.1` with the file's port, with no proxy, no redirect and no other protocol. The token goes to curl in
  its configuration, through a pipe, so it is in no argument, variable, file, log or message. **Before each curl,
  `/usr/sbin/lsof` must say that the emulator's own process listens on `127.0.0.1` at that port** (`found/reached.rs`):
  an emulator whose port is taken there opens it on `[::1]` alone. It is asked of that one process and port, with
  the base variables, 5 s and 4 KiB. No line for that address, an error or a late answer means no call, and only that look
  gives the token to the configuration. What is left is the moment between the look and curl's connection: if the emulator
  ends in it and another program takes the port, that program gets the token of an emulator that has ended. curl reads no
  `.curlrc` and gets the base variables. What it sends back is taken as anybody's: a picture has at most 4,096
  pixels a side and as many bytes as its size says, any other answer 64 KiB, and lengths are checked before
  there is room for them. Of curl's words only the interface's status is read. At most three curls run at a time, and
  the helper ends them and `lsof` at each end of its own. If the helper is killed, both go with it, as they share a process group.
  The helper asks for the state, the size of the screen and the pictures, for `off` a shutdown, and for `turn` the angle of the
  device's own sensor, which it sets. One curl stays open for what the person does (`emulator/hands.rs`): a finger's place,
  Home, Back, Recents and Power by their names, the keys while the person has handed them over, and Control-V behind a
  paste. A key is a whole press in one write, and is logged nowhere. The look at who listens is before that curl starts, and its
  connection stays the same one. A finger that went down is lifted when the helper goes and first of all in each new curl. If
  helper and curl are killed with it down, it stays down until the next helper comes, or for 120 s. The person's
  mouse and `Reach::Person` commands send it, and an agent the device is lent to act on sends a scroll of the whole screen, Home, Back and
  Recents alone (step 7): no tap, no key, no paste, no turn and no Power. The helper never signals an emulator.
  `M-v` starts the run `emulator paste ID`, which gets the text on its standard input, at most 100,000 bytes, and puts it on the device's
  clipboard by a call of its own. The text is in no argument, variable, file or log, also when the call fails: then the run ends with a
  code, and oso says a sentence of its own. A secret goes there too, without a question (the author, 2026-12-31): it stays there, and Android lets
  the app in front read it. The device's clipboard is never read. oso refuses a longer text: Android dropped one
  silently in a trial, and Control-V then pasted what the device had on its clipboard before.
- **Starting an Android emulator** (ADR 0380, step 3): `device-open` (`Reach::Person`) runs the emulator of the person's SDK,
  to list the devices and to start one. From step 6 `flutter-select-device` and `flutter-run`, both the person's too, do the same, in a trusted
  project alone, as Flutter's own tool did for them before. The SDK is the one that `[device] android-sdk`, `ANDROID_HOME`, `ANDROID_SDK_ROOT` or
  the usual place in the home directory names, never one of a project's; a setting that leads to none is said, and no
  other place is tried. No file, project or restart starts, lists or connects to one. An
  agent's `device_ask` has them listed, and one starts for it only after the person's yes, as under "An agent asks for a device". An ID counts only with
  letters, digits, `_`, `.` and `-`, and not with `-` first. A list has 10 s and 64 KiB, and a device's own settings are
  read with no link followed and up to 64 KiB. The emulator is started with `-grpc` and a port at random from 20000 to
  29999, and never without `-grpc-use-token`: one function makes the arguments, and a test holds it. It gets the base
  variables, the SDK's place and the three that say where its devices are. It has a session of its own, its output
  goes nowhere, and **it outlives oso**. oso never signals it. A shutdown goes through the helper, after a question. After
  a restart it counts as oso's own only if a process with its number began when it did.
  **What is left:** a program that has the port already keeps it. The emulator then listens elsewhere or not at all; the
  helper calls nobody, and the pane says that oso cannot reach it.
  **Folding** (step 10, `device-fold`, `Reach::Person`) is a run of the helper, `emulator fold ID`, with the angles that the device's own
  settings name, each a plain number up to 360. It sets the hinge of the device's body, as a turn sets its angle. Neither oso nor,
  by Google's source, the emulator runs `adb` for it. To know whether Android would follow, oso reads two small files at each fold: the
  device's settings, and the list of features of its image, whose path in those settings is followed only inside the SDK. No agent can fold.
- **Touching a device** (ADR 0357, step 3): the person's mouse, wheel and two commands (`Reach::Person`) reach
  a live device through the helper's channel, as a point of its screen or one of two buttons. Only a device
  whose window shows it live is touched, and nothing is touched while oso has not the focus or a prompt is
  open. An agent has no way to turn a device, and touches only one lent to it to act, as under "Acting on a lent
  device".
- **Typing on a device** (ADR 0357, step 4): while the person has handed the keys over with `i` or `RET`, what
  they type goes through oso and the helper to the device, passwords included. oso cannot tell a password from
  other text, so the device's buffer counts as one that may hold secrets for all that time, whether or not a
  password is typed: secure input is on, the log is held, the recent keys show `<hidden>`, no keyboard macro
  records a key, and the dev socket gives no picture and no timing. No key is held on the device: each is sent
  as a whole press. oso keeps the keys that wait, at most 64, in memory only, and drops them when the device
  is hidden, the keys go back to oso or oso ends. A restart carries none and gives the keys back to oso. The
  header and a ring around the device show who has the keys. **One exception** (the author, 2026-12-29): an
  agent the device is lent to may look at its screen also during that time, as under "Lending a device".
  **What is left:** the person may type a password
  while oso has the keys, where letters run the buffer's commands; they reach no log and show as `<hidden>`
  too. macOS's own report of a crash could hold the code of one key.
- **Hint letters on a device** (ADR 0357, step 5): at the person's `f` in a live device's buffer
  (`Reach::Person`), the helper asks the simulator's own accessibility service where the front app has something
  to press. It asks for places and kinds only, never for a label, a value or a name, so this step asks for no
  text of the screen, and none reaches oso. The helper can answer a second question, with names (step 7), which
  oso asks only for a look at a lent device: of a password field it asks the kind and place alone, and the value of another field stays in
  the helper, to leave out each name on, in or around the field that holds it or a part of it. The Mac's Accessibility
  permission is not asked for. The questions and answers are objects of a private framework of macOS's, which the
  helper loads from the system's own folder, that only the system can write. An answer comes from the simulator and is
  not trusted: one over 1 MiB is refused unread, the rest is unarchived in Apple's secure way for its one class, in the
  helper and never in oso, and oso takes at most 500 places, each a part of the picture. Before each tap the helper
  looks whether the thing is still there. The buffer counts as one that has handed the keys over, as under "Typing on a
  device", from `f` until the search ends, and from the last letter of a text field on: what is typed during the
  search may be text for a field, and shows nowhere, not in the echo area either. Letters typed after it show in
  the echo area to the person alone, not to an agent or the dev socket, as they can tell which numbers of a
  number pad are pressed; they are in no log, and are `<hidden>` in the recent keys. **What is left:** letters typed during
  the search tap at once if they name one thing (the author, 2026-12-29), so an early letter can press what the
  person has not seen. The screen can also change between that last look and the tap. oso writes no setting in
  the device, and asking turned none of its accessibility settings on, tried once on one kind of phone.
- **Lending a device** (ADR 0357, step 7) is the person's alone, by their answer to an agent's ask or by `device-lend`, `Reach::Person`, after a `y` to a
  question that names the agent and the device, cleaned, and says that it sees all the device shows, accounts signed
  in there and what is typed there included, also while its window is not shown, and what `A` gives beside it. The
  question drops keys in its first 500 ms, is not asked if the window would cut it, and at the `y` oso looks again
  whether the agent is connected and the device live. The loan is of one device to one connection, which has one at a
  time. It ends when the person ends it, the buffer is killed, the device goes off, the agent leaves, the channel
  stops, and at a restart. Each loan and its end is a row in `*Device log*`, withheld from agents, with the agent's
  name, the device's, and nothing of what it shows. An agent can ask for a loan, as under "An agent asks for a device",
  and only the person's answer makes one.
- **An agent asks for a device** ([ADR 0382](adr/0382-an-agent-asks-for-a-device.md)). Built.
  - `device_ask` is for a session that oso hosts, its connection proven, and for no agent from outside oso. The person gets one
    question. It names the session and the device, cleaned, with no word of the agent's, and says what a loan lets the agent
    see and do, accounts signed in there and what is typed there included. `y` lends the device to look, `A` to act as well,
    `d` chooses another device and asks again, `n` refuses, and `C-g` puts the question off. Only then does oso turn the device
    on if it is off, show it and lend it. Before the yes it only reads the lists of devices
    and, if none was named, which device it keeps for the Flutter package of the session's trusted project.
  - The question waits until the person goes to it, takes its answer from their keys in the window alone, and is not asked if the
    window would cut it. At the yes oso looks again whether the agent is connected and the device is there and not lent. No
    setting skips the question, no yes is remembered, and an orchestrator can neither answer it nor ask for a worker.
  - `simctl` then starts for an agent too: for the list as it asks, and for a boot only after the yes. **So does the emulator of the
    person's Android SDK** (the author, 2027-01-01): with `-list-avds`, which names the devices and starts none, at each ask, and a device's
    emulator only after the yes. The question says what memory that takes. The live picture's helper
    starts also for a device whose buffer an agent's ask opened, once the person agreed. No project or file starts either.
  - For a session whose space is not in front the device shows in that space, and the echo area names it at the loan and at its
    end. The agent can look there, and act once the person goes there.
  - The loan begins at the yes, before the device is on, and ends as any other. It also ends if the boot fails, takes longer than
    180 s, or the person stops waiting for it, which `C-g` does only for a device they see. A yes to a device that the question called on turns none on. The device stays on after the loan. oso shuts down one that it turned on only
    after a question, and an agent shuts none down.
  - **After `n` that session gets no question again,** for no device, until the person lends it one by hand. A session has at
    most 5 such questions an hour, and one waits at a time. Both are kept by session and not by connection, in memory only.
  - **The question's label is withheld from agents,** as after `d` it names a device that the person chose. `state` and `screen` say
    that an agent's question waits, and not what it asks. `*Device log*`, which has the names, is withheld whole.
  - **What an agent learns:** no list of devices. A name or a UDID that does not exist and one lent to another agent get the same
    words, `No free simulator has that name`. After a yes it gets the device's name, system and UDID.
  - **`device_ask` and `device_look` run without a question of the agent's own program,** by a rule that oso passes to each session it
    hosts. What checks `device_ask` is oso's own question, each time. What checks `device_look` is the loan, as the look begins and
    again before the answer goes out. `device_act` gets no such rule. A rule of the
    person's own that asks or refuses wins over oso's.
  - **What is left:** a question that waits or was refused tells the agent that a free device has the name it gave. A person who
    says yes without reading lends what is signed in there. A restart of oso forgets an `n`, and an agent can restart oso
    only with the person's yes or where their configuration lets it. An agent that may start sessions can have a new one ask. One with a shell can run `simctl` itself, for the list and for a boot.
- **Looking at a lent device** (ADR 0357, step 7) is the tool `device_look`. It gives the picture, without hint
  letters, and the elements with their kinds, places and names, to the connection that has the loan and to no other: one
  without a loan is told only that none is lent to it. A loan that ends during a look gives nothing. **The agent
  may look also while the device has the person's keys, or its hint letters are on** (the author, 2026-12-29): it can
  then see text as it is typed, the last character of a password, which iOS shows for a moment, and a code from a
  message. That is the one way out of a device's buffer while it counts as one that may hold secrets. No answer says who
  has the keys or that a key came, and the log, the echo area, the recent keys, the dev socket and oso's own pictures
  stay as under "Typing on a device", for the borrower too. As elements it gets no value of a field, no word of a
  password field and no key of the device's keyboard; the picture may show them. The elements are outside text: the
  helper cuts each name to 160 bytes, oso cleans them, takes at most 500, and fences them as a page's text. While no
  window shows the device, and always of an Android emulator, a look starts a helper for itself, takes one picture and ends it; nothing
  is written to disk. An emulator's helper for a look only watches: it opens no way to touch the device.
  An agent has one look at a time and at most two a second. Each look is a row in `*Device log*`: the agent, the device,
  what it asked for and whether a window showed it, and nothing of what was seen. A look cannot touch or type, boot,
  shut down, erase or install, open an address, or read the pasteboard. Of an Android emulator (ADR 0380) it gives the
  picture alone, as oso knows no elements there. **What is left:** oso cannot tell what a device
  is signed in to; an agent keeps what it saw; and one with a shell can run `simctl` itself. **On Android that is more:** with the SDK's
  `adb` an agent with a shell can look, tap, type and install on every emulator that runs, with no loan, and oso
  neither marks nor logs it. oso cannot prevent that. The guide says so.
- **Acting on a lent device** (ADR 0357, step 8) is the tool `device_act`, for the connection the person lent the
  device to with `A`, which the loan's question offers beside `y`, to look alone. The question says that the agent
  taps and types there as the person, in password fields too, and that oso does not ask before each act. It taps an
  element, types into a field, scrolls and presses Home, only while a window shows the device, one act at a time and
  at most two a second. An act names an element of the agent's last look, at most 60 s old, and the helper looks again
  before the tap: another kind, name or place touches nothing. Before it types, the helper asks whether that very
  field has the focus, for a password before every key, and types nothing if not or if the device does not say. It
  types only on the device's English keyboard, switches to it if needed, and back afterwards. **A tap on `Allow` in
  the device's own question is a tap as any other** (the author, 2026-12-30). While the person uses the device an act
  waits, at most 10 s, and is then refused. Their touch ends a scroll or a text under way. Each act is a row in
  `*Device log*` with the element's kind, never its name or the text. **Password fields are not kept from it** (the
  author, 2026-12-30, who was told the price): the agent holds the password it types, and it stays in the agent's
  conversation, its files and with its model's provider. oso gives an agent no password. It keeps the text only until
  it is typed, repeats it in no answer, and hides it in its own transcript and in the question whether the tool may
  run. The elements still have no value and no word of a password field. **What is left:** oso cannot tell a harmless
  button from one that buys, deletes or grants a permission; a screen can change between the look and the tap, and the
  focus between a look at it and a key; and the agent's own transcript has the text.
  **On an Android emulator** (ADR 0380, step 7) it presses Home, Back and Recents and scrolls the whole screen, and the question of the
  loan promises no more (the author, 2027-01-01). What names an element is refused before anything goes to the device. Recents
  shows pictures of other apps, and Back can lose what a form holds. No act there brings what is on the device's clipboard onto the
  screen.
- **Pasting to a device** (ADR 0357, step 4) runs only by the person's `device-paste`. It reads the newest
  kill, or the Mac's clipboard if another app wrote it later. oso reads the clipboard only then, and only its text.
  macOS gives a text only whole; oso keeps one of at most 1 MiB, and lets a longer one go at once and refuses the
  paste, saying why. It gives the text to
  `xcrun simctl pbcopy UDID` on its standard input, never as an argument, for at most 10 s. The helper then
  presses Command-V. **The text stays on the device's pasteboard,** where any app on the device can ask for
  it, and oso does not clear it. oso never reads the device's pasteboard. **A kill that counts as secret is
  pasted too** (the author, 2026-12-28), with no question of oso's: one from a buffer that may hold secrets, or one a
  password manager marked concealed on the Mac's clipboard. The echo area says afterwards that it stays there,
  and never shows the text, which is in no log either, also when `pbcopy` fails: what `simctl` wrote is then
  dropped unread. **What is left:** the secret stays on the device's pasteboard, unmarked, until something
  else is copied there, and an app on the device can try to read it. oso's rules for secret kills hold on the
  Mac and end at that pasteboard.
- **Dictation and a device** (ADR 0175, ADR 0357, step 4): oso starts no dictation in a device's buffer, and
  the words of one begun elsewhere never go to the device by themselves. The Command-V that TypeWhisper sends
  for one begun with its own shortcut is a paste like the person's: any app the person let control the Mac can
  send oso such a key.
- **An agent can neither hand over the keys nor paste into a device, and types only by `device_act`.** The four
  commands are `Reach::Person`, and the agent channel has no request for them and does not say who has the keys. While
  the device has them, no question of an agent's opens and nothing it asks for selects another window, so that
  a password's next letters do not land elsewhere.
- The device helper itself, `oso-device-helper`, on macOS only, loads one private framework of Apple's,
  CoreSimulator, from `/Library/Developer/PrivateFrameworks`, which only root can write, and nothing from an
  Xcode. No other program of oso's loads or calls that. The helper also calls the system's `libxpc`, and two
  of the functions it uses there are in no public header. It is signed with the hardened runtime and no
  entitlement, so the system lets it load only libraries signed by Apple or by oso's own team. It has no
  sandbox, as it must reach CoreSimulator's service. **This is the main risk of a live picture:** a fault in
  that framework runs with the person's rights, though never in oso's process, which holds every buffer. It
  gets a device's UDID, an Xcode's path, its channel and the memory for its frames. It opens no window, uses no
  network, writes no file and starts no process. It sends a device only what the person does on it, and an
  agent the device is lent to act on: one finger, its home and lock buttons and, from step 4, the keys handed over
  and a paste's Command-V, to the simulator's
  own input service, and no event to macOS. It writes no key anywhere: its error output goes nowhere. It first
  asks that
  service whether it answers, with a message that presses nothing. Each private call of an object is made only
  after the object was asked for it and its type, so one that a new Xcode changed is a reason in words. A function
  of `libxpc` can be asked only whether it is there: were its type another one day, the helper might fall.
  Started with no channel it ends at once, before it loads anything. It ends when its channel closes, at once unless it
  still lifts a finger, and within 3 s also while a call of the framework's hangs.
- `flutter run` ([ADR 0343](adr/0343-dart-and-flutter.md)) builds and runs the project's code, so it
  starts only by `flutter-run` (`Reach::Person`), for a trusted project, checked again just before,
  from the same SDK by absolute path, in the package's directory, with no shell and the same
  variables. One runs a project root, and 4 in all. It ends with oso, when its log is killed, and
  when the project is no longer trusted: `app.stop`, then `SIGTERM` to its group after 5 s, then
  `SIGKILL` 5 s later; `SIGTERM` at once during a build. At oso's exit it is waited for at most 300 ms,
  then gets `SIGTERM`. The group is signalled only before the tool is reaped. What it writes is
  bounded: 4 MiB a line, 32 pieces waiting, 8 MiB kept in `*flutter: PACKAGE*`, in memory only.
  Agents read that buffer, as outside text: of the internal buffers, only these logs are in the
  channel's `state` and given by its `text`, while they are not shown too. But not when the run was given what may be a secret: a
  value (`--dart-define`, `--web-define`, `--web-header`), a `--dart-define-from-file` whose name may
  hold secrets, or words a secret was yanked into. Then it is withheld for as long as it lives, before
  the tool starts, and so is what the echo area says of a failure there. oso does not look for secrets
  in what the app prints, nor in a file of values with an ordinary name. The person's extra arguments
  go to the tool as separate words, after oso's own, never through a shell and never to oso's log; as
  any program's, other programs of the computer can see them while it runs. The debugger's address, whose token lets a local program run code
  in the app, is never written there: its events are passed over, and any loopback address in the
  text loses what follows its port. A place the log names opens only by the person's
  `flutter-visit-place`, and only a regular file under the project's root or the run's SDK, its links
  followed: `.dart_tool/package_config.json`, which says where a package is, is outside text, read off
  the UI thread to at most 4 MiB, and a place on another computer is not looked at. The app itself runs with the person's rights, outside oso.
  **A save reloads the app that runs** (`[flutter] reload-on-save`, on by default; `flutter-toggle-reload-on-save`,
  `Reach::Person`): the person's save of a `.dart` file of its package asks the tool that runs for a hot reload, in debug mode
  only. It starts no process. An agent's save asks for none, also one that the person's `y` let go: it leaves `waits: reload`
  ([ADR 0118](adr/0118-what-an-agents-open-or-save-starts.md)). A file changed on disk asks for none either. **But a reload takes
  every changed file of the app as it is on disk.** So what an agent wrote there, or edited in a buffer that the person then saves,
  runs in the app at the person's next save of any Dart file of the package, perhaps before they looked at it (accepted by the
  author, 2026-12-31). The app was started by the person, in a project they trust, and runs with their rights.
- `flutter pub get` ([ADR 0343](adr/0343-dart-and-flutter.md)) reaches the network, so it starts only
  by `flutter-pub-get` (`Reach::Person`), as `flutter run` does: for a trusted project, checked again
  just before, from the same SDK by absolute path, in the package's directory, with no shell, no input
  and the same variables. One runs a project root, and 4 in all. `C-u flutter-pub-get`, untrusting the
  project and oso's exit send `SIGTERM` to its group, and the first two `SIGKILL` 5 s later. What it
  writes is bounded as a run's is, and kept in memory in `*flutter pub get: PACKAGE*`, withheld from
  agents; the echo area says none of it. Visiting a file of a trusted project only looks, by metadata,
  whether a `pubspec.yaml` is beside it or above, to show the commands; it starts nothing.
- **The list of a Kotlin file's previews** ([ADR 0360](adr/0360-previews-beside-the-code.md)) can have oso read the
  project's other `.kt` files, for the definitions of its own annotations, in a restricted project too: up to 20,000 files
  of at most 1 MiB, 200 of them parsed, in at most 5 seconds, on a thread. They are those of `project-find-file`'s walk,
  but no link and none whose name says that it may hold secrets. It writes nothing and runs nothing, and starts only for a
  file whose previews the person listed. What an annotation stands for is worked out on the UI thread, so what is kept
  of the files and the steps through annotations on annotations are bounded too: a crafted project cannot stall oso.
  The list, a Swift file's too, is withheld from agents.
- **A Compose preview's drawing** ([ADR 0360](adr/0360-previews-beside-the-code.md), step 5) builds the
  project and runs its code, with the network. So it is started only by the person's own act: `preview-open`,
  a preview they choose, their save and `preview-refresh` (all `Reach::Person`), while a window shows the
  list. What an agent does, a change on disk and opening a file start none. A build takes what is on disk,
  so the person's next drawing also runs what an agent wrote before. It needs a trusted project, checked
  again just before the start, and a `y` to a question, once a project and run of oso, which says that oso
  runs the project's code and that the tools may fetch some hundred MB.

  `android`, Google's program, is taken from `PATH`, never from the project, and started with no shell, no
  input and always `--no-metrics`, in a process group of its own, with the base variables, `JAVA_HOME`,
  `ANDROID_HOME`, `ANDROID_SDK_ROOT`, `ANDROID_USER_HOME` and `GRADLE_USER_HOME`. The function and the module
  it is given come from the project, so each must read as a plain name, which none that begins with `-` does.
  oso itself fetches nothing. `android` and Gradle do, from Google and the project's repositories, but no part
  of the Android SDK (`-Pandroid.builder.sdkDownload=false`). They write in `~/.android`, Gradle's home and the
  project's build folders. oso writes in `previews/compose/PID-START` in its state directory, `0700`, which goes at
  its exit. Gradle, as it ends, writes an empty register there again. The next oso's first drawing removes
  the folders of processes that are gone.

  What `android` writes is outside text. At most 4 MiB is read. A picture is taken only from below the folder
  oso named, and the view helper decodes it in its sandbox. An error reaches the list's buffer, cleaned, which
  is withheld from agents, never the log or `*Messages*`. So do the names of pictures that no
  `@Preview` in the project accounts for, at most 50 of a function and 200 characters each: they are shown, and
  never used as a path. `C-g`, a hidden list, lost trust, oso's exit and 10 minutes end the group, `SIGTERM` and
  then `SIGKILL` 5 s later, only before its first process is reaped.
- **What a preview's drawing leaves waiting** is no child of oso's: Gradle with Kotlin's compiler, and the
  renderer. oso ends them 5 minutes after the list was last seen, when the project is no longer trusted and at
  its exit. It signals only what it can prove it started, and looks at the process's start again just before
  each signal. Gradle's process ID comes from the name of a log in a private folder that only this oso's drawings
  are given, and that process must have started before the log was made. The renderer's comes from
  `preview/daemon.info` in `android`'s home. That process must be in the process group of one of oso's drawings, and have
  started while it ran. Of that file, which holds a password too, only the process ID is kept.
- **A SwiftUI preview's drawing** ([ADR 0360](adr/0360-previews-beside-the-code.md), step 6)
  builds the project with the person's Xcode and runs its code on this Mac, with the person's rights. It needs a trusted
  project, checked again just before each start. It is started by the same acts of the person as Compose's, and by nothing
  else.

  **oso asks first,** once each run of oso for each folder with an Xcode project. The question, or the prompt where the
  person picks the scheme, says that oso builds the project and runs its code, and that Xcode may fetch packages. The
  answer is held in memory only. To ask, oso reads names of files up to the project's root, and the scheme in a
  `buildServer.json`, which only says what is offered first.

  oso starts `/usr/bin/xcrun` with `xcodebuild`, `swiftc`, `plutil` and `codesign`, and then the copy of the app, each with
  no shell, no input, the base variables and `DEVELOPER_DIR`. The names of the project and the scheme come from the
  project, and one that begins with `-` is refused. Each has 10 minutes, and a drawing 10 s, or 15 s in the simulator. oso
  itself fetches nothing. **Xcode may fetch the packages the project names,** in the versions of its `Package.resolved`
  alone (`-disableAutomaticPackageResolution`), and it uses the person's SSH configuration for private ones.

  **None of this has a sandbox of oso's round it:** not `xcodebuild`, not the drawing, and not the quick build after an
  edit (step 6c). They run with the person's rights, as the project's own build steps do.

  **The quick build runs commands from the log of the project's last build.** oso takes three programs alone, `swiftc`,
  `swift-frontend` and `clang`, by their names through `xcrun` and never by the log's path, and no shell reads a line. The
  options are as the project's build gave them, so a project may have them load its own code, as it may in the build.
  The outputs go to `quick` in the build folder only because oso changes the options, and a command with an output oso
  does not know is not run. The compiler may also add to its module caches, which are the build's. The question to the
  compiler, the compile and the links have 20 s together, and what they started ends as a build does. What is kept of
  the log is in memory only: at most 8 MiB and 4,000 commands for a build folder, for the last two folders. The library
  goes into the app's copy, never into the built app. A package's framework is loaded from `quick`
  by the drawing program, before the app's library. Only the person's own save starts a quick build.

  **What is drawn is a copy of the built app,** with oso's drawing program in the place of its own, so its start code does not
  run. The copy has an ID of its own and an empty home folder. It is signed for this Mac alone, with no identity and no
  keychain. An app with a link that leads out of it is refused before anything in the copy is changed.

  - **It has no entitlements.** So the preview of an app that is sandboxed itself runs outside its sandbox, with the
    person's rights, as a build step's code does (accepted by the author, 2026-12-27).
  - **Its settings are kept outside oso's folders:** macOS saves them through a service of its own, in the person's real
    `~/Library/Preferences`, as `<the app's ID>.oso-preview.plist`. So there is one such file for each previewed app that
    saves settings, and oso does not delete it (accepted by the author, 2026-12-27). The real app's settings are in
    another file.
  - **Metal leaves a cache folder** named after the copy's ID in the person's own cache folder. oso does not delete it.
  - **What else macOS may save for it is not known,** such as window state, web data and recent documents.

  oso writes only below `previews/` in its state directory, `0700`. The pictures are in `previews/pictures/PID-START`,
  which goes at its exit. **It deletes there,** without asking: a build folder
  in `previews/swift` that was not used for 14 days, and the ones unused for longest when there are more than 10; the
  drawing programs in `previews/program`, and the iPhone's in `previews/program-iphone`, but the last two; and before each drawing the copy of the app and its home,
  and before each quick build the last one's `quick`. A folder goes only while oso holds its lock, so never one in use, and only one with a name of oso's kind, never through
  a link.

  **How it ends:** `C-g`, a closed window, lost trust, oso's exit and the time limits end the build. Its helpers lead process
  groups of their own, so oso follows the children of what it started, by number and start, and signals each alone after
  it proved both again. Never by a name, as the person's own Xcode runs the same programs. What a build that ended by
  itself left running is ended too, also a server that a build step started on purpose. One that lost its parent
  between two looks is not known, and stays. What the tools write is outside text: an error is cleaned and cut. At
  most 64 KiB is kept of what a tool other than the build wrote, and 16 MiB of the compiler's answer in a quick build.
- **oso's own simulator for previews** ([ADR 0360](adr/0360-previews-beside-the-code.md), step 7) is in a device set of its own, `previews/simulator/devices` in the state directory, in a
  folder that is `0700`. `xcrun simctl` starts for it as for the device pane, and **each call names that set** (`--set`), but for a list
  of the installed systems while there is no set, which names no device. The calls that make and delete a device exist for this set
  alone, so oso cannot run them on the person's devices. It names the kind and the iOS from `simctl`'s own list, and takes only plain words from it.

  One is made only after the person's `y`, one for each iPhone or iPad they picked, and one alone is on at a time. All that is in
  the set counts as oso's. `preview-delete-simulator`
  (`Reach::Person`) shuts down and deletes all of them, after a question. 30 s after its start, oso shuts down what an oso that is
  gone left on in the set, with no question; if oso never made the set, it starts nothing. One oso at a time uses the
  set, by a lock on a file beside it, and another does nothing to it but read its list, for the choice of an iPhone or iPad.
  Before a drawing oso may set the text size of its simulator (`simctl ui`), to one of two fixed words. Each call has 10 s, a start 180 s, and the making
  and the deletion 60 s each. The system's simulator service does the work and may go on after a call was ended; what it
  made then is in the set's list. It is shut down 10 minutes after the last drawing, as soon as no window shows the list, and
  at oso's exit, which starts the shutdown and does not wait for it.

  **What is drawn in it is a copy of the built app,** as on the Mac: with oso's drawing program, an ID of its own, signed for
  this Mac alone, and without its extensions and its watch app. `simctl install` puts it there, and `simctl launch` starts it,
  after a last look at the project's trust. **The simulator is no sandbox round the project's code:** its programs are the
  Mac's, and run with the person's rights. The drawing program writes its pictures and its errors to paths in oso's own
  folders. The errors are outside text: oso reads the last 64 KiB, of a plain file alone, and cleans and cuts them.

  The program is no child of oso's. After 10 s, `C-g`, a closed window or lost trust, `simctl terminate` ends it, by the
  simulator and the copy's ID, so never one in the person's simulators. If that fails, the simulator is shut down before the
  next drawing. At oso's exit it goes with the simulator. **It leaves outside oso's folders** a folder of logs named by its
  UDID in `~/Library/Logs/CoreSimulator`, which oso does not delete.
- A language server starts only for a trusted project, on its own thread: before each start
  and restart, that thread checks again that the trust was not taken back and that the root
  is still the directory trusted, then finds the program. It runs in a process group of its
  own, so that stopping it, after a crash, a broken bound, `lsp-shutdown`, untrusting or a
  quit, ends the `cargo` and build scripts it started too. The group is signalled only
  before the server is reaped, as its number may be a stranger's after. On Windows only the
  server ends. What it sends is bounded as ADR 0138's table says, and `*LSP*` keeps its last
  1 MiB in memory only: method names, ids, sizes and timings, and the server's standard
  error, which may quote code it read, so it never reaches a log line or the disk.
- TypeScript's server is told that it may run the programs a project's `tsconfig.json` names as content
  mappers ([ADR 0367](adr/0367-vue.md)), as it reads a `.vue` file by no other way. The package
  must be inside the project, but its program may be any command, and it runs with the person's
  rights. Opening a `.ts` file is enough, if the project holds a file with an extension that
  package names, `.vue` or another. So trusting a project covers this as it does a `build.rs`.
  `options = { runExternalCode = false }` under `[lsp.servers.typescript]` turns it off.
- `phpantom_lsp`, PHP's and Blade's server ([ADR 0366](adr/0366-php.md), [ADR 0372](adr/0372-blade.md)), runs the project's own tools by itself: PHPStan
  seconds after a file is opened, a formatter such as Pint when a format is asked for. They are the project's
  code, with the person's rights. **The project's `.phpantom.toml` may name any program as a tool's command.** 1.1.0
  asks nobody, so trusting a PHP project covers all this. An empty command turns a tool off, there or in the
  person's own `phpantom_lsp/.phpantom.toml`, but the project's file wins over the person's. Only
  `enabled = false` under `[lsp.servers.phpantom_lsp]` is sure. oso says `workspaceTrusted: true` at the start,
  for the releases that ask. In a project that is not trusted no server starts, so nothing runs.

  It does so for a Blade template too: PHPStan ran each time one was opened and saved. For text not saved yet the server
  writes a `.phpantom-….php` beside the file for a short while, and gives PHPStan that. oso leaves the server's
  `unknown_variable` out in templates. Which codes are left out is oso's own table and the `leave-out` of the person's
  `config.toml`; nothing in a project changes that. The project's `.phpantom.toml` can hide the server's
  diagnostics by itself, as before. `*LSP*` names what oso leaves out.

  From oso's environment it gets the base variables and `XDG_CONFIG_HOME`, by which it finds the person's file.
  That variable is a path and holds no setting itself. The tools the server starts get the same variables, and
  like the server they can read what the person can.
- lemminx, XML's server ([ADR 0362](adr/0362-xml.md)), starts for a trusted project alone, from `PATH`, never from the
  project, with the base variables alone. **oso starts it so that it fetches nothing:** with its downloads
  (`downloadExternalResources.enabled`) and external entities off, and with a proxy for `http` and `https` that leads
  nowhere, for this computer's own addresses too. When 0.31.0 was tried so on macOS, it fetched nothing. A person who
  names their own `command` gives up those arguments. It reads any file of this user that an XML file names as its schema,
  DTD or catalog, and keeps its own files in `~/.lemminx`.
- A server edits a buffer only by an action the person picked from `C-c C-r`'s list (ADR 0138,
  step 13): its edit is read whole within its bounds, applies only to open buffers still at the
  text the server had as its request went out, never to one that may hold secrets, and names no
  file under an automount or with a `..`; one that creates, renames or deletes a file is
  refused, and one of more than 1,000 edits too. Its title is the server's text, shown with its
  controls as spaces and its bidi and invisible characters written out, after what the edit
  changed, and never logged. The agent channel never
  runs the commands, which are `Person`. A file the server has no text of is the buffer that
  holds it, unmodified and at the revision it had, or opens through the loader, unshown, at most
  8 MiB, only after the person's yes to a question naming the files; never outside the server's
  root, lexically or where links lead, in a `.git` directory, or under a name that may hold
  secrets, and a loaded one judged secret, not there, or open under another name refuses the
  edit, and what it opened goes (13b). A command runs only if the server declared it, and its
  `workspace/applyEdit` applies as the action's edit only while it waits; any other gets
  `applied: false`.
- A rename (`M-x lsp-rename`, step 14) is the person's alone, as its commands are `Person`. Its
  edit goes the same way, judged as 13b judges one before and once its files load, so that no
  file that may hold secrets or lies outside the root reaches `*lsp-rename*`, which is withheld
  from agents. Its files open first, unshown and unedited, and the preview is built from those
  texts with the ranges `y` applies, which applies only while every buffer is still at the text
  shown. Every line that changes is shown before and after, what differs in a long line whole,
  its controls and bidi and invisible characters written out; one too large to show, or with
  edits that overlap, is refused, not shown in part. The new name is at most 256 bytes with no
  control, and neither it nor an edit's text is logged.
- Formatting (`M-x lsp-format-buffer`, [ADR 0192](adr/0192-c-c-plus-plus-ruby-and-bash.md),
  step 5) is the person's alone, as its command is `Person`: a formatter may run a program.
  The person's save asks for it too, in the modes of `[save] format`, Dart alone by default
  ([ADR 0343](adr/0343-dart-and-flutter.md)): only of a server already running for the buffer,
  so in a trusted project, waiting at most 1 s and writing the text whatever comes. An agent's
  save never asks, and leaves `waits: format` for the person's next save. It is the one server
  edit applied with no preview. Its answer
  edits only the buffer asked about, at the revision asked about, whole or not at all, never one
  that may hold secrets or is read-only: at most 65,536 edits and 16 MiB of new text, with no
  control but a tab or a line feed; bidi and invisible characters pass, shown as T3 shows them.
  It is one change to undo. The command leaves the buffer unsaved, so nothing it wrote reaches
  the disk without the person's save. No edit's text is logged, and the server's error is shown
  unlogged.
- Inlay hints ([ADR 0369](adr/0369-inlay-hints.md)) are asked only of a server that already runs and
  has the buffer's text: which lines are asked about is all that is sent besides. A label is the
  server's text and may quote any file: at most 2,000 of an answer, each at most 30 cells, with its
  controls as spaces and its bidi and invisible characters gone; it is in no log line.
- A call to a service on this machine is a run of curl, never a socket of oso's own, through
  one module, `loopback` ([ADR 0191](adr/0191-local-tools-and-services.md), from
  [ADR 0175](adr/0175-dictation-through-typewhisper.md)): curl by absolute path, with only
  `-q --config -` as arguments. The address, the headers, any token and the body go in the
  configuration on its standard input; the host is `127.0.0.1`, fixed in the module, with no
  proxy, no protocol but `http`, no redirect, no globbing, a time limit and a 1 MiB size limit
  for each call. A path must start with `/` and hold only a path's own characters, with no
  empty, `.` or `..` segment (also as `%2e`), so no `?`, `#`, space, quote, backslash or
  control; a segment from outside and a query's names and values are percent-encoded. A body
  is JSON oso wrote, re-escaped for curl's quoting. A configuration over 4 KiB is written from a
  thread of its own while the answer is read (at exit, whole before oso goes on), one over 4 MiB
  is refused, and its limits come before its address, so a cut one keeps them. `max-time` is
  whole seconds rounded up, never 0. A call's `Debug` withholds its query and body. curl gets only `oso-platform::process`'s base variables,
  no terminal, and a session of its own. A token is a redacted type.
- Dictation calls TypeWhisper's local API through `loopback`
  ([ADR 0175](adr/0175-dictation-through-typewhisper.md)): `/usr/bin/curl` or `[dictation]
  curl`. The token comes from TypeWhisper's discovery file, read fresh for each use and refused when
  it is a link, not this user's, writable by its group or others, or over 4 KiB; it is a
  redacted type that no argument, log line, message, restart state or agent reaches. The
  commands are `Person`, refused in keyboard macros. A stale file with another local process on
  its port would get the token and type what it answers. TypeWhisper itself puts dictated text
  on the clipboard, unmarked, also from a buffer that may hold secrets.
- jejeje runs `je`, the person's competitive programming CLI
  ([ADR 0191](adr/0191-local-tools-and-services.md), step 3): `[jejeje] je` by absolute path,
  else `je` on `PATH` without the current directory and the buffer's project, looked for on
  jejeje's thread at start, at each new look at `config.toml` and again by each command; on
  Windows only an `.exe`. oso never downloads, installs or updates it, and nothing in a project
  names a program. A run gets oso's own arguments, the base variables and `NO_COLOR=1`, its
  input closed, the home directory as its working directory, a session of its own, and is
  killed at 10 s; more than 1 MiB of output is
  refused. What it writes is shown in the echo area, its controls, invisible and bidi
  characters written out, and reaches no log. Until `je` is found, jejeje's commands and menu
  are hidden. Its commands are `Person`.
- `jejeje-browse-problem` reads `.je-meta.json` from the buffer's directory up: a regular file
  of this user's only, never through a link at its name, a FIFO or a device, at most 256 KiB,
  and only its addresses. One opens only if it is `https` on `atcoder.jp`, `codeforces.com`,
  `yukicoder.me` or `onlinejudge.u-aizu.ac.jp`, as written, with no user part or port and only
  `open_link`'s plain characters. In a build with the browser it opens there, in the person's
  context with their cookies, as a link `F` follows: `[browser] brave_sites` and the first
  page's CEF start apply as for `browser-open`, and the command stays `Person`, so no agent
  opens a page this way; else through `open_link`. Another `http(s)` address of those characters
  is shown and put in the kill ring; anything else is only shown, written out.
  `jejeje-submit` ([ADR 0227](adr/0227-filling-a-judges-submit-page.md)) fills an AtCoder
  task's submit page with the buffer's text, at most 512 KiB, never a buffer that may hold
  secrets, and never clicks or sends: the person does. It acts only on a page of the person's
  own (not an agent's, not lent, not withheld), loaded, at `https://atcoder.jp` and the task's
  submit path exactly, as oso knows the address and as the script checks the document's
  location. The languages are read in an isolated world (at most 500, printable, never
  logged); the fill is one fixed script, `judge.js`'s `fill`, run in the page's main world,
  the only one of oso's there, with the code and the language as JSON arguments, never in its
  text, and no user activation. The page sees the filled form and can see the fill itself; the
  answer is one word oso only says. A page sent to `/login` is left alone: oso never signs in.
  A dev build may name a `127.0.0.1` stand-in origin (`OSO_DEV_JUDGE_ORIGIN`); a release has
  none.
  `jejeje-template` makes `je config template_dir` if it is not there (mode 0700 on Unix), an
  absolute path of printable characters only, and opens a file there by the current file's
  name, else its listing.
- enghi, the person's local wiki and GTD server, is called through `loopback`
  ([ADR 0191](adr/0191-local-tools-and-services.md), step 4): `[enghi] url` takes only
  `http://127.0.0.1:PORT` with an optional `/`, and any other host (`localhost` and `[::1]`
  too), scheme, user part, path or query is refused with its line. Without it, enghi's commands
  are hidden and nothing is called. enghi takes no token. Every write carries a JSON body, so
  it has the `Content-Type` enghi asks of one, and a change carries the version it was read at.
  What enghi answers is cut at 1 MiB, each list at 1000 items, each text written out (controls,
  invisible and bidi characters as escapes) and cut; an id is a positive whole number, and a
  slug is used only percent-encoded in a route. The log records a call's route and status,
  nothing it carried or got back. Its commands are `Person`. Another local process on the
  port while enghi is down would answer in its place: its answers are only shown, written out,
  `enghi-browse-gtd`, the task list's `RET` and a filing's `f` would open its pages, the task
  list's `o` would open an `https` address it gave, which the list shows only once opened, and
  what the person answers the task list's prompts goes to it, as a capture does.
- The one `http` address oso opens is a page of the configured enghi origin:
  `oso_platform::process::open_loopback_link` takes the port and a path, and writes
  `http://127.0.0.1:PORT` and the path itself; the path must be `/`-led segments of
  letters, digits, `- . _ ~` and `%XX`, none empty, `.` or `..` (nor `%2e`), and the whole at
  most 2048 bytes. oso builds the path from one of enghi's routes (`/gtd`, `/gtd/clarify/ID`,
  `/gtd/project/ID`, `/wiki/SLUG`), an id as its number and a slug encoded as one segment.
  The opener's spawn line logs no such address, only that one argument went, as the path
  holds enghi's ids and names.
  Every other address still opens only as `https`, through `open_link`; a task's or a
  project's own address from enghi, and one a native session's reply writes (ADR 0198) or a
  terminal's OSC 8 link holds (ADR 0120, as amended), go through `open_link_unlogged`, which takes the same addresses and keeps them out of the spawn
  line; an architecture guard (`openers`) allows only the callers it lists, once each. In a
  build with the browser, a reply's plain `https` or `http` address (a loopback one too) opens
  in oso's browser instead, in the person's context, through the checks `browser-open` applies
  (`[browser] brave_sites`, the page address rule, 2 KiB), in a window split off the
  transcript's, by `RET`, which is `Person`; what the echo area says of it is withheld from the
  channel, Brave's too. The page, and a window it opens, is named `*web*`, never after its
  host, as the channel lists buffers' names, and stays out of the history. In both builds a
  link's hidden `http` target, which could reach this machine or its network unseen, and an
  address whose host a browser reads as another than it shows (a `%` escape, a number such
  as `2130706433` or `0x7f.1`), are copied, not opened. The task list (E3) opens a row's page only through `Route` (`/gtd/clarify/ID`, `/gtd/project/ID`). What it says outside its float, which
  the agent channel does not read (ADR 0193), an action's result, an opened address or why the
  lists did not come, goes to the echo area withheld from the channel, the dev socket, the log
  and `*Messages*`. `enghi-status` says its text unlogged. A change waits while any job that
  brings lists is under way, and a reload keeps the chosen row on its task, so a key acts on
  the row it was pressed on; a row read with no version is not changed.
- The task list's keys that ask (ADR 0191, E4) read the row as the key is pressed, and every
  change of it carries the version read then; the task `a` captures is moved at the version
  its capture returned, and not at all with none; a filing and a start carry none, as enghi's
  API takes none. A candidate stands for one project or context, as a name shared, empty or
  reading `(none)` is shown with its id, and the first prompt after enghi was asked opens only
  while the list takes the keys: no search, menu, keys in progress or macro over it. Nothing is
  sent until the last answer, so a prompt cancelled makes nothing, not even a project named on
  the way. An answer is taken only from the prompt the list opened,
  once it closed: `enghi-list-answer` run by hand, or while that prompt is still open, changes
  nothing, and `enghi-list-confirmed` needs a question's `y`. An answer holding what was yanked
  from a buffer that may hold secrets is not sent, nor one over 1000 characters. A filed page
  opens only through `Route` (`/wiki/SLUG`). The agent channel sees only each prompt's kind;
  the dev socket, in dev builds, shows a prompt's label, answer and candidates, which hold
  enghi's titles, as for any prompt.
- The task list's dates (ADR 0191, E5): `s` and a project's `m` change nothing until the last
  answer, at the version read as the key was pressed. A date is taken only as `YYYY-MM-DD` in
  the years 0001 to 9999; a day enghi gave that is none opens the calendar on today, and a rule
  enghi gave that was cut or written out is not offered back. A question's `n` runs a command
  only where it was asked with `Editor::ask_with_no`, which only the callers named by a
  guard do (`tests/architecture/questions.rs`):
  `enghi-list-declined` needs a question's `n`, as `enghi-list-confirmed` needs a `y`, and is
  taken only from the list's own question once it closed. Every other question, the agent
  channel's among them, still runs nothing on `n`.
- `jejeje-test` (step 3, J2) builds the buffer's file and runs `je test` on it, in trusted and
  untrusted projects alike (the author's exception, ADR 0191's "Trust"). Its command comes only
  from `[jejeje.run.EXTENSION]`, oso's own table or what the person types after `C-u`, checked
  as a table's `run`; nothing in a project names a program. `compile` runs as an argument
  array, its program by absolute path or found on `PATH` without the current directory and the
  project (with none, the file's directory); `run`'s program is found the same way and given to
  `je` by absolute path, so `je`'s own lookup chooses nothing (`je` splits the command on
  whitespace and starts it itself, with no shell), and a word of it with a space is refused.
  Placeholders are filled in one pass over each word as written, and a solution whose path holds
  a brace is refused, so a file's name cannot name another file. On Windows only an `.exe`
  runs. `{out}` is in `oso/jejeje` under the cache directory, made for this user alone
  (`PrivateDir`). The compile, `je test` and `je info` run in the buffer's directory with the
  base variables, `NO_COLOR=1` and `GOTOOLCHAIN=local`, input closed, each in a session of its
  own, and the spawn's log line leaves out the compile's and the test's arguments, which may be
  what the person typed. On Unix, past its limit (60 s for a compile, 10 s for `je info`, 10 s
  and the samples' time limits for a test), at the next test or `je info`, and at oso's exit
  (which waits 300 ms), the whole process group gets `SIGKILL`, and once the run exits what it
  left in its group does too, before it is reaped; what is still read after a stop or a limit
  is read for at most 2 s. A buffer that may hold secrets is not tested, and a run command a
  secret was yanked into is refused. What a run writes goes to `*jejeje*` in a buffer float,
  which the agent channel and the dev socket do not read (a search in such a float may take its words,
  by `C-w`, so the channel's state leaves out the echo line while one goes on; what the person copies
  is an ordinary kill, ADR 0193): `je` colours its verdicts whatever
  `NO_COLOR` says, so SGR sequences are taken out and every other control, invisible and bidi
  character is written out; 1 MiB a run is shown, counted as shown, a line at most 2000
  characters, and the rest is read away for the summary, never kept. None of it reaches a log
  or `*Messages*`: the summary, or the first line of standard error with a failure, is shown in
  the echo area alone.
- `jejeje-prepare` (step 3, J3) runs `je contests` from the home directory and `je prepare` in
  the buffer's directory, in trusted and untrusted projects alike (ADR 0191's "Trust"), with
  J2's base variables and process groups, on a thread of their own: 30 s and 120 s, the group
  ended past them and at oso's exit, and nothing started for a job stopped before its turn.
  Nothing is prepared from a buffer that may hold secrets, nor from a terminal, whose OSC 7
  must not choose where a process writes (ADR 0141); with no project, the directory is left
  out of `PATH`. The contest list is cleaned and capped as `*jejeje*`'s output is, at most 5000
  rows, an id only of ASCII letters, digits, `_`, `-` and `.` with no `..`. `je prepare` is
  given a listed contest's address only if it is a judge's `https` page, else its id, or typed
  text of one printable line, at most 2048 characters, always after `--` so it is never an
  option; a typed answer a secret was yanked into is refused, and the query reaches neither the
  spawn's log line nor `*Messages*`. What it wrote shows only on a failure, at most 64 KiB, in
  `*jejeje*`'s float, and only while the person is still where they asked, so that no key
  meant for another buffer reaches the float's `t`; the reason is in the echo area alone.
- `claude-usage` (ADR 0208) asks a running native session's CLI for `get_usage`, else starts the
  person's `claude` for the question alone through `sessions::oneshot`: no tool, no MCP server, no
  project setting, no session kept, Remote Control off, in a new private directory under the
  state directory's `usage-probe`, which the sessions list leaves out, killed at 15 s and at an
  exit or a restart's handoff. Its input is oso's `initialize` and `get_usage` lines alone, and no
  prompt: no model is called. Its commands are `Person`. Every text of the answer, from
  claude.ai and this machine's transcripts, is held to ASCII words, labels and ids as the
  status line's are, and the breakdown's recommendations, which name the person's paths and are
  instructions for a session, are not read. `*usage*` is a buffer float's, withheld from agents.
- A native session's side question (ADR 0239) goes on its running CLI's control layer as
  `side_question`, with the last ten answered exchanges as `history`: no new process, and the
  CLI gives the model no tool. Its commands and the float's keys are `Person`, the question read
  in the minibuffer is refused if a secret was yanked into it, and `/btw` in the composer passes
  the composer's secret and size checks first. The exchanges live in memory only: nothing is
  written to disk, to the session's state or to the prompt history beyond the `/btw` line a send
  keeps. `*btw: NAME*` is withheld from agents and the dev socket, and the model's answer is
  drawn through the transcript's reply rules.
- enghi's capture (ADR 0191, step 4, E2) sends the typed line, at most 1000 characters, to
  enghi at once, and then to Anthropic through the person's `claude -p` for its tidy, unless
  `[enghi] tidy = false`: the line alone, as one JSON object on its standard input that the
  system prompt calls data, never in an argument. The run is `sessions::oneshot`'s, as a
  space's naming is: no tool, no MCP server, no project setting and no session kept, `haiku`
  unless `[enghi] tidy_model` says, in a new private directory under the state directory's
  `enghi-tidy`, which the sessions list leaves out, killed at 120 s and at an exit or a
  restart's handoff, at most four at once. Its answer is untrusted text: the title (at most 200
  characters) and the note (at most 2000) lose their controls, invisible and bidi characters
  and noncharacters; the address is kept only if it is `http(s)` and was typed whole, as
  written; and an answer whose title or note names an `http(s)` address that was not typed is
  refused, as is one whose address is glued to a character past ASCII, such as `。` or a
  full-width letter, which a browser's host reading folds to ASCII, unless the line holds that
  whole run. Only `http(s)://` addresses are looked for: a bare `www.` host or a `//` link in
  the title or the note is kept as text, which matters only if enghi turns it into a link. The
  change carries the version the capture returned, and goes to the port the capture went to,
  so an item changed meanwhile is left alone, and a capture with no version is not tidied; it
  sets only the title, the note (the line as typed at its end) and the address. A line holding what was yanked from a buffer that may hold secrets is refused
  before anything is sent; one typed while such a buffer was shown, at the prompt's opening or
  at any time before its answer, goes to enghi but not to Claude. The tidy's words are shown
  in the echo area alone, withheld from the dev socket and agents, and never in `*Messages*`
  or the log, which records only each call's route and status; enghi's refusal of the capture
  or of the change is said by its status alone, as its message could repeat them. A line that
  steers Claude can only change its own item's title and note, which the person typed and can
  read.
- A dictation's fix (ADR 0175, step 2) sends the dictated text, `[dictation]
  fix_context_lines` lines on each side (3 unless set, at most 20, and at most 4 KiB a side),
  the mode's name and TypeWhisper's dictionary, capped, to Anthropic through the person's
  `claude -p`, as one JSON object on its standard input that the system prompt calls data. It
  runs in untrusted projects too: `claude` reads nothing of the project, though the text sent
  is the project's. `claude` runs with no tool, no MCP server, no project setting and no
  session kept, in a new private directory, killed at 30 s; a stop before it starts holds.
  Its answer can only replace text inside the span, while the span still holds exactly what
  was sent, in one undo step, at most 1024 replacements; a `right` with a control, an
  invisible or bidi character or a noncharacter, or much longer than its `wrong`, is dropped.
  Nothing of a buffer that may hold secrets is sent, checked at the start and again at the
  answer, and the minibuffer's text is never fixed. The report of a fix is shown in the echo
  area alone, withheld from the dev socket and agents, and never in `*Messages*` or the log.
- Dictation's learning record (ADR 0175, step 3), `dictation/learning.json` and its log in
  oso's state directory, mode `0600` in a private directory, read only as a regular file of
  this user's with one name, at most 256 KiB, hold words of the person's dictations: at most
  40 pairs, gone after 30 days unseen, and the log's last 500 lines. Nothing comes from the
  minibuffer or a buffer that may hold secrets: no span is watched there, and a watch ends,
  learning nothing, when its buffer may hold secrets or anything but the person's own
  commands changes it, an agent's among them. Each fix sends at most 4 KiB of the record
  to Anthropic with the text, only of pairs whose `wrong` is in the text, and never a pair
  learned only from text typed plain (`C-u s-d`), which the person kept from Claude. No agent tool reads the record; `dictation-forget-learned`
  removes it and the log.
- Dictation adds what it learned often enough to TypeWhisper's dictionary (ADR 0175, step 4),
  through the same calls, at most 40 entries, and never a pair learned only from text typed
  plain. TypeWhisper's own settings decide where its dictionary goes: a language model's prompt, a
  cloud recogniser or a sync. oso removes only what TypeWhisper gives exactly as oso added it, read
  again before each change, by the list of that, `dictation/typewhisper.json`, which is kept as the
  record is and written before each change, under a lock. TypeWhisper does not list a disabled
  entry, so one of the same word is written over and then taken for oso's. The learning log's
  buffer is withheld from agents, and its command and the forget are `Person`.
- The environment is sanitized and every spawn is logged in a visible buffer.
- An app launch on macOS takes the person's login-shell environment, once, before any thread
  ([ADR 0187](adr/0187-oso-starts-as-a-macos-app.md)): only with `OSO_LAUNCHED_AS_APP`, which
  the bundle's `LSEnvironment` sets and oso removes from its own environment, so no child
  sees it (`oso-restart` sets it for the instance it starts). The shell is the user database's,
  else `/bin/bash`, and its command a constant: nothing from the configuration, a project or an
  agent reaches it. It runs through the process module, with its allowlist, in a group of its
  own, killed at 2 s, its output capped at 1 MiB. Its `PATH` replaces launchd's; other names
  only fill what oso lacks, and the loader's (`DYLD_*`, `LD_*`), names that are not portable
  (exported shell functions) and the shell's own are dropped. Children still get only the
  allowlist and a filtered `PATH`.

### Dependencies (T2, T8)

- `cargo-deny` (`deny.toml`, `just deny`) enforces:
  - advisories, including yanked crates
  - a minimal permissive license allowlist
    ([ADR 0020](adr/0020-license.md))
  - sources (crates.io only)
  - bans on networking crates (reqwest, hyper and similar)
  - bans on backtracking regex engines (fancy-regex, onig, pcre2, regress)
  - bans on process-spawning helper crates (duct, open and similar)
  - all of the above with every feature enabled
- `cargo-audit` (`just audit`) runs in CI, and `Justfile` builds use
  `--locked`.
- The toolchain is pinned in `rust-toolchain.toml`.
- New dependencies require human approval. Agents must justify them: who
  maintains the crate, how much `unsafe` it has, and how many transitive
  dependencies it adds.
- Only the `regex` crate is used for regular expressions, since it runs in
  linear time.
- `oso-core` uses `#![forbid(unsafe_code)]`. Other crates require
  `// SAFETY:` comments (clippy `undocumented_unsafe_blocks`).
- cargo-vet is not used for now.

### Display (T3)

Bidirectional control characters and invisible characters are always shown
as boxed code points, and a buffer containing bidirectional controls shows a
modeline warning ([ADR 0026](adr/0026-m2-ui-layout.md),
[ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)). Control characters
and invalid bytes are shown as escapes (`^M`, `\xFF`) in an escape color. Labels are
shaped apart from the text around them, so that text cannot change what a label reads.
None of these characters reach the text shaper: their labels are shaped as
ASCII instead ([ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)).
The text system may add characters of its own to what it shapes, such as a ZWNJ
between runs of one direction; they map to no character of the file and draw nothing.
A cluster the renderer shapes only in part, past its budget of characters, shows
in a box and is shaped on its own ([ADR 0068](adr/0068-cut-clusters-short-pieces-the-cursor-box-and-lines-by-direction.md)).
Cells stay in the logical order of the text and no character is shown as its mirrored
form, in every script
([ADR 0066](adr/0066-text-stays-in-logical-order.md)).
A glyph paints only the cells of its cluster, in its row and in narrow bands above
and below the row, and a label's glyphs keep their own cells
([ADR 0052](adr/0052-glyphs-stay-in-their-cells.md)).
Syntax colours only colour glyphs that would be drawn as text: an escape, a box or a
whitespace mark keeps its own colour, and every syntax colour stays apart from the escape
colour and the marks', so highlighted text never passes for a label
([ADR 0111](adr/0111-tree-sitter-highlighting.md)). Syntax colour is advisory: it comes from
a parser's guess, which may differ from the compiler's, and never decides how a character is
shown, boxed or escaped.

A name, branch or path an agent's session tool puts in a question to the person is quoted,
and every character in it that is neither printable ASCII nor CJK is written as `\u{…}`:
controls, bidi and invisible characters, every space but U+0020, look-alikes of ASCII such
as Cyrillic or Greek letters, curly quotes and the fullwidth ASCII forms, combining marks,
compatibility ideographs and emoji. Han, kana (halfwidth katakana too), Hangul syllables and
CJK punctuation show as they are, as no ASCII character looks like them
([ADR 0121](adr/0121-agent-sessions-and-spaces.md), "Questions show CJK as it is"). The
residual: characters within those scripts that look alike, such as カ and 力, ロ and 口, ニ
and 二, or ー and 一, so that a name can pass for another name written in them, never for
an ASCII one.

### Persistence (T4, T5)

- Dictation's learning record and log (ADR 0175, step 3) keep words of the person's
  dictations and their rewrites on disk, in `dictation/` in oso's state directory, mode
  `0600`: at most 40 pairs, and the log's lines of the last 30 days. A pair whose `right`
  looks like a credential is never kept, and nothing comes from a buffer that may hold
  secrets. `dictation-forget-learned` removes both. What oso added to TypeWhisper's dictionary
  is listed there too (step 4), and that list holds its words until TypeWhisper has answered a
  forget.
- There is no periodic auto-save, no backup files and no persisted undo
  history.
- On a panic outside a command, or when the OS ends the app on macOS, unsaved buffers are written to a
  private directory (`0700`, files `0600`, refused if it is a symlink, another user's or looser, or if another user can change
  anything on the way to it, through every link and directory it passes, in which case nothing is written, and oso says so at startup). On macOS, access lists count: only `deny` entries pass on the directory, what leads to it may not hold an `allow` that changes what is in it, and each copy holds no list before its text goes in, and at startup oso also says of a `deny` that would stop a copy ([ADR 0065](adr/0065-access-lists-on-private-directories.md)). Files matching secret patterns are excluded
  ([ADR 0028](adr/0028-secrets-handling.md) and [ADR 0385](adr/0385-names-of-files-that-may-hold-secrets.md) list them), and their text
  is not even held where the panic hook can reach it. A path that could not be resolved is saved only if no
  name on it, or on the way to where the walk stopped, matches ([ADR 0051](adr/0051-m2-plan-decisions.md)).
  A confirmed exit writes nothing. A kill, a power cut, a force quit or running out of memory
  writes nothing either. A copy is only ever offered back: nothing in that directory may choose a path to
  write to without the person ([ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md)).
- Recovery treats that directory as untrusted input ([ADR 0064](adr/0064-recovering-an-emergency-copy.md)). A path in a `.meta` is
  shown and compared, and no file operation ever uses it, so a copy reaches only the buffer of a file the person opened, on their answer,
  and the disk only on `C-x C-s`. A directory refused by the checks above is not read. Each file must be regular, this user's, with one name,
  and the file that was looked at once open. Reads are bounded: 64 KiB of a `.meta`, 1000 rows of copies and temporary files together, 100,000 names, and a look at what is under 2 GiB.
  A view of a copy is withheld from the socket if any path it names would count as secret, if its buffer's verdict says so, if the copy says it was withheld or does not say, or if nothing says
  whose it is, and text recovered from such a view is withheld in the buffer it goes in. Nothing is deleted unasked but a copy found byte for byte equal to the file the person opened, and a recovered copy once a save of it has reached the disk. A temporary file left by a save or a
  copy is listed once over an hour old, and always withheld, as it may hold a secret buffer's text.
- The OS input method is off in a buffer that may hold secrets, as in macOS password
  fields, and gets no cursor area there. A preedit is in no buffer, copy, handoff or log
  ([ADR 0069](adr/0069-macos-input-method.md)). In a prompt it is on only in a review
  comment's draft, at once, and in a prompt that reads text or completes one once the person
  chooses a Japanese input mode there; never in a passphrase, a number or a question, nor while
  the draft or any buffer shown may hold secrets, and it goes off at once when one comes into
  view ([ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)).
- On macOS, a buffer that may hold secrets gets secure input while it is selected and oso is
  in front with the keyboard, as a password field does: keystrokes stay with oso. The window
  layer holds one enable at a time and releases it when any of that stops, when the loop
  ends and after a panic in the handler
  ([ADR 0073](adr/0073-secure-input-in-secret-buffers.md)).
- On macOS, the input method's process, and the system's other text services that read a
  view the same way, can read up to 2000 bytes of the cursor's line on each side of the
  cursor while the IME is on, from a buffer whose verdict is `Ordinary` only, and never from
  an internal buffer or a prompt: nothing is read from any other. The window layer drops the
  excerpt when the IME goes off and after a panic in the handler. Writing Tools are off for
  the view, and while the IME is off it gives no input context. The excerpt is never logged,
  and the dev socket says only how long it is and where the cursor is in it, and nothing
  while a buffer that may hold secrets is shown. The guard is the buffer's verdict alone:
  text yanked from a secret buffer into an ordinary one goes to the input method from there,
  as it would through the clipboard
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md),
  [ADR 0077](adr/0077-choices-for-the-native-layers-stage-2.md)).
- On macOS, oso listens for the system's notice that the person chose another keyboard input
  source. Any local process can post that notice, unauthenticated, so oso ignores what it
  carries and reads the selected source from the Text Input Sources itself, only while it is
  in front. It acts on it only in a prompt that reads text or completes one, never while a
  buffer that may hold secrets is shown, and never in a passphrase, a number or a question
  ([ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)). The worst a forged
  notice can do is make that prompt catch up with the source the person really has chosen.
  While such a prompt is open and oso is in front, oso also chooses an ASCII-capable input
  source for the person, and gives theirs back when the prompt closes, oso goes behind or the
  app ends, unless they chose another meanwhile. It changes only which installed source is
  selected, and reads only a source's ID and its ASCII flag
  ([ADR 0106](adr/0106-the-input-source-turns-japanese-on-in-a-file-name-prompt.md)).
- The kill ring syncs with the OS clipboard but is never persisted. oso reads the
  clipboard only on a yank, on its own thread, and while a dictation's text is due looks only
  at its list of types, to drop TypeWhisper's own Command-V
  ([ADR 0175](adr/0175-dictation-through-typewhisper.md)). A kill from a buffer that may hold secrets
  goes there marked concealed for clipboard managers, is cleared from it after 45 s if the
  clipboard's change count says it still holds that copy, and at once on an exit
  ([ADR 0283](adr/0283-clearing-a-secret-copy-from-the-clipboard.md)), never shows over the socket, and
  makes the buffer it is yanked into secret, also after a round trip through another app;
  query-replace and `insert` refuse a text it was yanked into unless the buffer counts as secret,
  a brief or a commit's or pull request's message that it was put in is not sent, committed
  or kept for `M-p`, and a name, branch, base, revision, tag or stash message read in a prompt
  that it was put in is not given to git, `gh`, a language server or a session's record: a text
  that a secret was put in stays marked
  ([ADR 0074](adr/0074-the-kill-ring-and-the-clipboard.md)). An image is read only on
  `session-yank-image` and never decoded in oso's process: it is copied into a new `0600` file
  in a `0700` directory under the cache, a TIFF is converted by `/usr/bin/sips` in a child
  process with a time limit, its metadata (EXIF and GPS, XMP, IPTC, comments, text and time
  chunks, thumbnails) is taken out by walking its container, keeping only the pixels, the
  colour profile and EXIF's Orientation, and an image the walk cannot follow is refused
  ([ADR 0264](adr/0264-stripping-metadata-from-the-clipboard-s-image.md)), a concealed pasteboard is not read, and the files go when the
  session is archived or after 7 days
  ([ADR 0142](adr/0142-attaching-the-clipboard-s-image-to-a-session.md)). Core
  dumps are disabled with `RLIMIT_CORE` on Unix, soft and hard. Windows has no such limit for a process to set.
  The panic hook prints the location and the stack and never the message, also for a panic caught at the
  command boundary ([ADR 0028](adr/0028-secrets-handling.md), [ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md)).
- `view-lossage` keeps the last 300 keys oso received, in memory only: never saved, logged or
  carried over a restart. A key typed where secrets may be (a buffer that may hold them, a
  passphrase prompt, or a prompt, isearch or jump over such a buffer) is kept as `<hidden>`,
  with nothing of what it ran, and so is a character sent to a terminal's program, which may be
  a password the terminal has not yet seen asked for. A run of hidden keys is one line. A key
  held to run later is kept as `<held>` until it runs, where it is judged. `*Lossage*` is
  withheld from the agent channel, and the channel can run neither `view-lossage` nor
  `describe-key`, which reads no key where secrets may be
  ([ADR 0150](adr/0150-view-lossage-and-describe-key.md)).
- Saving (T5) writes a temporary file beside the real file, follows symbolic links to
  find it, and renames it over that file, so a crash leaves the old file or the whole
  new one, unless the file system cannot sync, which the message then says. The text goes only to where the buffer's file was: if a link or a directory
  on the path has changed since it was read, nothing is written at the new place. The
  temporary file is created with `create_new` and, on Unix, mode `0600`, so it is never a
  link someone planted and nobody else can read it while it fills. It takes the
  old file's mode, less set-user-ID and set-group-ID, and its group, before the rename.
  If the group cannot be kept, that group gets no more than others do. If the owner
  cannot be kept, the save is refused. A file deleted since it was read gets its mode
  back, narrowed if its group could differ. A file changed on disk since it was read and a file the user may not write are
  left as they are.
  Its access list goes with it on macOS, and a POSIX one on Linux: the temporary file holds none while the text goes in, and
  takes the old file's only after it, or what its directory gives if it is new. If a list cannot be carried, the save is
  refused. The quarantine flag goes with it too on macOS, and if it cannot, the save goes on and says so. Other extended attributes are lost, and hard links break
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md), [ADR 0067](adr/0067-access-lists-and-the-quarantine-flag-in-a-save.md)). A secret buffer saves like
  any other: only the emergency save skips them. Messages name the path and never
  quote the text. A kill or a power cut during a save, or leaving past the 10 minutes it
  may hold an exit, can leave the temporary file behind, `0600` or by then the file's own
  mode, with the text in it, also a secret buffer's.
- A file changed on disk is read again as it was first read: opened, followed through its
  links and judged from the file that was opened. A reload never makes a buffer's verdict less
  strict, as undo can bring back what was read under the old one. Neither a load nor a
  reload logs a file's size. The watcher only looks at visited paths and never opens a file
  ([ADR 0083](adr/0083-reloading-files-changed-on-disk.md)).
- Org's tangle ([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md), steps 6
  and 7) writes the files an Org file's blocks name, anywhere the person may write, oso's
  configuration directory included, from `C-c C-v t` (`Person`; no agent tool runs it) and
  after the person's own saves of `.org` files, never the agent channel's, an emergency copy
  or a save carried over a restart. Opening an Org file runs nothing. The first tangle of a
  file asks once, with every target listed in a window withheld from agents, and its `y`
  keeps the file's canonical path, its target set and its stamp in `org/tangle-files` in the
  state directory (mode `0600`, at most 1,000 files, 256 targets each and 256 KiB read,
  written whole through a `.part`, never replaced when unreadable, never opened, changed or
  saved through the channel, by any name a link gives it, withheld from agents); a path with
  a tab or a line break is never kept. It asks again when the set changes, when an agent
  changed the buffer, or when the buffer read text from outside oso (a reload, or the file
  opened with a stamp other than the one kept), and a save then writes nothing and says why.
  A refusal comes before any question, and the plan and the writes run on a thread of their
  own. A process of the same user, an agent's shell among them, can write the record, and
  with it the file's stamp, as it can `browser/agent-sites`.
- oso's plugin for opencode ([ADR 0341](adr/0341-agent-drivers-per-session.md), section 10) is code that
  opencode runs, in `opencode-plugin/` in oso's state directory (`0700`, the file `0600`, refused if
  another user can change it or the way to it). It opens no file; its hook asks the system where the path of a
  read leads. Before each start its bytes are compared with the text in
  oso, and a file that differs is replaced. An agent's shell can still change it while a session runs, as
  it can any file of the person's.
- Dev state handoff for hot reload goes process-to-process in memory, never
  through files. Dev screenshots are the only dev-only files; see
  [Development](#development-t9).

### Terminal (T7)

Terminal output is untrusted input: a file `cat`ed, a page fetched, a remote host over `ssh`
([ADR 0120](adr/0120-the-terminal.md)).

- Each sequence is allowed, denied or answered from oso's own state, by one policy function per
  effect in `oso-term`, each with a test. A denied one is dropped without a reply. Text a sequence
  carries for oso to show has control, bidi and invisible characters dropped and is cut at 256 bytes.
- Registers never take text from a buffer that may hold secrets, nor the agent channel's from
  a buffer withheld from it; they live in memory only, `*Registers*` is withheld from the agent
  and shows no position in a buffer that may hold secrets, and inserting one needs a person
  ([ADR 0288](adr/0288-text-and-point-registers.md)).
- OSC 52 clipboard reads are disabled. A write goes to the kill ring, and to the OS clipboard only
  when parsed within 2 s of the person's key, input method text or mouse button in that terminal.
  A write without that takes the place of the program's last such write while it is still the
  newest kill, so a program cannot push out the person's kills. One that comes while the program
  reads a password is secret ([ADR 0120](adr/0120-the-terminal.md), "OSC 52 writes and links, as
  amended"), and is cleared from the clipboard as any secret copy is
  ([ADR 0283](adr/0283-clearing-a-secret-copy-from-the-clipboard.md)).
- Sequences that echo data back, such as title reporting, OSC 50 and `DECRQSS`, are disabled. Window
  moves and resizes are denied.
- OSC 8 hyperlinks, URLs and `path:line` show the real target before opening: a plain `https`
  address as a native transcript's does (oso's browser, or the OS's opener, unlogged), `file:` and
  `path:line` in oso; an `http` address, one whose host reads as another, and one over 2048 bytes
  are copied, and any other scheme is only shown and copied, never opened (ADR 0120, as amended).
  An OSC 8 target that is not UTF-8, is over 8 KiB, or holds a control, bidi or invisible
  character is no link at all, so the target shown is the one that opens.
- Kitty graphics are off until ADR 0120's step 12. Then: direct transmission only, never from a file
  or shared memory, at most 16 MiB and 4096 × 4096 pixels an image and 64 MiB a terminal, decoded as
  step 12 decides (T10). Sixel and iTerm2 images are denied.
- A shell runs an oso command only through oso's own sequence, and only when it carries the
  terminal's random token, the shell is in the foreground, the command is listed in `[terminal]
  commands-from-shell` (empty by default, and never one that changes trust, the agent channel or a
  terminal's reading or input), its one argument is a checked string, and the terminal is selected.
  vterm's OSC 51 is denied.
- The floating terminal's `cd` is the person's typing: the path is quoted, a path with a control
  character is refused, and nothing is typed while a job runs in the foreground, while the program
  reads a password, or where OSC 133 marks say the line may hold typed text; without them oso
  cannot tell, and types (ADR 0202). It types only for shells that read its quoting as POSIX
  shells do, and never to a directory a program reported (OSC 7). Showing and hiding the floating
  terminal sends its program nothing.
- A program in a terminal may ask oso to open files, as `oso FILE` typed there does
  ([ADR 0394](adr/0394-editing-a-file-for-a-program-in-a-terminal.md)). It asks over `<pid>-edit.sock`, in
  the control sockets' private directory with their user check. The socket is in release builds, is
  there only while oso has a terminal, and asks the person nothing.
  - Oso takes a request only from a process whose process group has the foreground of a terminal
    it holds. It asks the system for both, and for the process once more after that, before it reads
    the request and again just before the files open. A process that started after the connection is
    refused. So background jobs, agents' shells, which have no terminal, and programs outside
    oso open nothing. One that has the foreground has the terminal's keyboard already, and gains only
    that a file shows.
  - In a hosted session's terminal the person must be in it and have pressed a key within 10 s, and the command
    must say that its input is a terminal, as the session's hooks may share its group. The
    second stops accidents only.
  - A request holds at most 64 absolute paths and a place in each. The answers are oso's fixed
    words, and never say whether a file was open or what it holds. Opening runs nothing. The file
    takes the keyboard only while the person is in that terminal, no prompt is open, and no key came since
    the program started, or for 300 ms; else it opens unseen, and the echo area says so, out of `*Messages*` and of what agents read.
  - The command cannot tell oso from another program of the same user that listens in that
    directory. Such a one learns the paths, which it can learn as well by reading the processes'
    arguments. With `--wait` it can also answer for the person, which it can do as well by writing the
    file or setting `EDITOR`.
  - With `--wait` the program goes on once the person is done. Each terminal has one such wait. The header says
    which terminal waits until it ends, and the lines of a rebase's list that run a command are counted for the person. The agent
    channel can neither end a wait nor change the file. The program hears "done" only after the file was saved.
  - Such a file in the system's temporary directory is written in place, if it is a regular file of this user's with one
    name: the one save that a crash can leave half done ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)). It is known by the device and inode of the open file,
    never by its name alone, as others can make files there.
  - `oso --wait` goes on as `/usr/bin/vi` where no oso takes the file and it has the terminal's keyboard. As root it does so before it asks any
    oso. With nobody at a terminal it ends at once.
  - Terminals and TUI sessions get `EDITOR` with oso's own path. Nothing from a project, a program or an agent goes in it.
- An agent never types into a terminal, and reads or searches one only where the person allowed it
  for that terminal (`terminal-allow-agent-read`). While the PTY has echo off with line editing on,
  as a password prompt has it, the terminal is treated as secret: the channel waits while it is
  shown, its rows are withheld, secure input is on while it is selected, and input typed there
  drops a keyboard macro's recording. A mouse copy there is a secret kill-ring entry, and no
  mouse report or wheel arrow key (mode 1007) reaches its program. A copy reads concealed cells (SGR 8) as blanks.
  Terminal text never reaches the disk.
- A terminal parses on its own thread, reads at most 64 KiB at a time and queues at most 16 MiB of
  writes, so neither bulk output nor a large paste reaches the UI thread.

### Agent integration (T7, T9)

- Claude Code runs as its official TUI in a terminal view (M4,
  [ADR 0031](adr/0031-claude-code-integration.md)).
- Naming a space is the one run of `claude` with no terminal
  ([ADR 0159](adr/0159-space-new-starts-the-orchestrator-and-display-names.md), step 2): only
  on the person's `space-new`, unless `[spaces] naming = "local"` (any other value counts as
  `local`), and one at a time. The person's own `claude`, found as a session's is, runs
  `--print --safe-mode --tools= --strict-mcp-config --setting-sources=user
  --disable-slash-commands --no-session-persistence --model=haiku` with a fixed system prompt
  and JSON schema, through `oso_platform::process` on a thread of its own, in a session with no
  controlling terminal, in a new private directory of its own under the state directory's
  `space-naming`, removed after it; a directory already there is not used, as a file there
  could be a setting it reads. It takes the names a session's terminal passes on but the agent
  socket and oso's runtime directory, and sets none; its arguments are not logged, and its
  error output is thrown away. The description, which a buffer that may hold secrets cannot
  give, goes on its standard input, never in an argument; at most 64 KiB of its answer are
  read. Its whole session is killed past 20 s, when the space is closed, and at an exit or a
  restart's handoff. The answer is untrusted text: its display name is cleaned as a display name,
  its slug taken only if it is a slug as oso makes them, both made unique, and anything else
  gives way to oso's own names. A description that steers it can only pick the two names. No
  permission option is given: with no tool, nothing is asked.
- A native session's `claude -p` runs only in a trusted project, or in an issue space's own
  directory as below, as Claude Code asks it no trust question of its own ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), Q5): a
  new start at a trusted project's root, and a resume or a fork only at the root of a project
  trusted now, never under the trust the session started with. An open file or terminal of the project decides; with none open, the record of trusted projects
  does, by the root's path on the UI thread and by its path and identity on the start thread,
  as an issue space's member is (part 4a): a directory made again at the path and a link there
  are refused, and a linked worktree resumes only while git's files, read afresh, and the record
  say its main repository is trusted ("Worktrees' resumes"): the start thread walks the root
  again, with nothing run, where part 4a looks and once more just before the spawn. It so
  trusts the worktree's `.claude` settings, hooks and `.mcp.json` as they are then, also at
  `oso-restart`'s resume with no person there; a new start, a fork, an adoption and a move
  into a space in a worktree need an open, trusted file or terminal of it. No native session's
  transcript decides one ("Transcripts count as open"). A record not
  read yet is waited for, at most 5 s with ADR 0173's held starts, then nothing is trusted.
  Until its start thread reports, the UI takes a resume's or fork's trust back once its
  project is no longer trusted, a worktree's once any root has left the record, and the look
  before the spawn refuses it.
  The start thread looks at the root again before the spawn.
  The resume that follows an interrupt by signal is such a resume, judged again then, and none
  starts while the person is asked whether to stop the session, or oso waits to quit or
  restart (step 2c). So is `oso-restart`'s resume of the sessions it stopped (part 4c), which
  runs with no person there: only the ids the parent's state names that the new instance's
  own record has as stopped native sessions, at most 64, in the record's directory and root,
  under the trust judged then, once the instance before has gone, and refused by the start
  thread while the registry has the conversation live.
- A native session in an issue space's own directory runs under the space's gate, never
  under a project's trust ([ADR 0176](adr/0176-native-orchestrators.md)): only in an open
  space's directory that oso made under `[spaces] root`, with the identity it had then, for the
  space's current or an earlier orchestrator, a session of the person's there that oso made
  native there (a native fork of one), or the new orchestrator the person starts for that
  space (`o`, `space-new`, a successor; part O-3); never one an agent started, nor a terminal
  fork of it or an adoption. In a space's directory a new start is native by that gate alone,
  or a terminal. The records it judges by are files agents' sessions can write, as the
  session tools' roles are. Its line adds `--setting-sources=user`, so none of the
  directory's or its parents' hooks, `.mcp.json` servers, commands or `CLAUDE.md` load; the
  space's checks run on the start thread before it, as before every start there. No
  `TrustedRoot` is made for it, so it adds nothing to the session tools' trust and takes no
  baseline. Until its start thread reports, the UI takes the gate back once the space closed,
  its directory changed, the session is no longer the space's (a new orchestrator's start no
  longer its space's) or its buffer is gone, and the look before the spawn refuses it.
- A message oso wrote to a native session shows before the CLI replays it (ADR 0165, "Being
  sent, as built") in a part of the transcript's tail, with no face or mark of a prompt: only the
  replay of its own text, or the CLI's list saying that it is a command, makes it one, and nothing that came another way takes it out. What goes
  back to the composer at the process's end is only a text the person sent whose turn was under way.
- A native session's earlier turns (ADR 0165, part 5a) are read from Claude Code's transcript
  of its conversation once its process is spawned, before its stream: only a regular file of
  this user's with one name under the transcripts' directory, in a project directory that is
  not a link, opened without following a link, whose first line naming a directory names the
  session's, looked for within its first 1 MiB when the bytes read do not reach its start; at
  most its last 128 MiB and 131,072 lines, within 1 s on a thread the start thread waits for no
  longer, lines over 16 MiB not read, and at most 8 MiB and 2000 lines of it decoded. Attachment
  lines, which hold the account's email and organisation ids, and the CLI's own records are
  never decoded, but the `origin` and `source_uuid` of a message queued from another session
  (ADR 0200, "A message from another session, as amended"), and the `prompt` and `source_uuid` of
  one of the person's that a turn read as it ran (ADR 0303, step 2), and nothing read is logged. The
  latter is a `queued_command` attachment of `commandMode` `prompt` and `rowSource` `local` that has
  no `origin`; one that differs in any of the three shows nothing. The CLI does not say in it that the
  person wrote it. If it ever kept other words in just this form, they would show as the person's. That
  changes only what the transcript shows: no command, permission or answer comes from it. A
  message from another session is one only by its line's own `origin` or `turnOrigin`, never
  by its text, and shows as from another session, its name escaped. A message shows as the person's only where the
  transcript marks it so. Rows that hold the conversation read only what follows the ids of
  their newest messages (part 5b), by the same rules.
- A native session's replies are drawn without most of their Markdown's marks (ADR 0165, "The
  look: Markdown"): what is hidden is marks, a fence's language of at most 16 bytes, and a
  link's web address behind plain words, on a line of words alone, never other text; invisible and bidi characters show as anywhere. A line that could start as a row
  of oso's keeps its marks, or is drawn behind a bar in code; a fence's code can still have a
  tool row's colours, not its place. A table's box is in a class and a colour of its own, inside a
  reply's indent, so it is no card's frame, guide or diff; a cell hides nothing a line would not, and one broken inside a word says so with `↩`,
  and one that would not stand as it measures leaves the table as written, as do the bounds on
  its size. `w` copies the raw text, on the person's key.
- `RET` on what a native session's reply writes (ADR 0198), on the person's key only: a plain
  `https` address opens with the system's opener, out of the log; a link whose words hide its
  target opens it at once (the author's choice), the echo area naming it with its host whole,
  and the target is the one the renderer read for those words, never another written in them.
  A plain `http` address is copied; nothing else reaches the opener. In a build with the
  browser, a plain `https` or `http` address opens in oso's browser instead, as above
  ("Every other address"). A path opens in oso only if
  a file or directory is there, as `C-x C-f` would, outside the session's directory too (the
  echo area says so); it is looked for off the UI thread, at most four looks at once, and a path
  on another computer, an automounter's (`/net`, macOS's `/Network`) or a device's, a Windows
  device's name among them, is never looked at, nor reached through a link: each link on the
  way is read by its words and judged before it is followed (ADR 0207). A short path is matched,
  off the UI thread too, against the session's calls' paths, the files oso visits and the
  project's files as `project-find-file` walks them, within its limits, no link among them and
  never a root that holds the home directory; the machine is never searched and nothing is
  spawned. Several are offered in a prompt that keeps no history, and only if no key came since
  the `RET`, so nothing typed meanwhile picks one. What the echo area says of it is withheld
  from the log, `*Messages*` and the channel. The marks are drawn by shape alone: an address in
  a link's colour with no line under it (ADR 0165), and only where `RET` opens.
- The files a native session's `SendUserFile` call sends the person (ADR 0318) are the one
  place oso reads a file an agent named without a key: only for a call whose result is not an
  error, as it comes live, on a thread of its own. A path on another computer, an automounter's
  or a device's, also through a link, is never looked at; a name that may hold secrets, or one
  a link leads to, is never opened; only a regular file of this user's, with no link at its
  last name and opened without waiting, is read, and only a PNG, JPEG, GIF or WebP by its
  leading bytes, at most 20 MiB each and 64 MiB a call. oso decodes nothing: the copy is kept
  `0600` in the session's private directory and read by the sandboxed view helper, and the
  transcript that shows it stays withheld from agents. A turn read from the transcript reads no
  path, only its kept copy. `RET` on a card opens its path as one in a reply does.
- A native session on Claude Code, and on no other driver, can publish a page to claude.ai, with what the session put in it, as one in a
  terminal can: oso starts it with `CLAUDE_CODE_ARTIFACT=1`, which gives it Claude Code's
  `Artifact` tools (ADR 0165, "The Artifact tools, as amended"; the author, 2026-12-25).
  **Whether the person is asked follows the permission mode, and oso does not add a question.**
  In the default mode a new page asked (measured once, on CLI 2.1.358). By Claude Code's
  documentation, not measured, it may go out in `auto` after the classifier's review alone, and
  in `acceptEdits` or `bypassPermissions` perhaps unasked. A new page is private to the account
  at first, but a new version of a page already shared reaches those it is shared with. A
  request that does come is a call's like any other: Claude Code does not mark it as the
  person's alone, so a space's orchestrator may allow a worker's if the person lists `Artifact`
  in `orchestrator-answers`. `CLAUDE_CODE_ARTIFACT=0` in the person's environment turns the
  tools off, and `"Artifact"` in `permissions.ask` of their own settings has each call of that
  tool ask.
- A session on opencode ([ADR 0341](adr/0341-agent-drivers-per-session.md), step 6.6) runs only where Claude
  Code starts natively, at the root of a trusted project, on macOS alone, as nothing was measured elsewhere;
  what an agent starts stays on Claude Code. The socket it asks through listens before its process starts,
  or nothing starts.
  - It takes no message unless its plugin's word stands: at the start, during a reload, and after the plugin
    is gone. Gone for 10 s, or for good, the session is ended. The word proves the process, not who speaks
    in it (see the plugin's entry below).
  - A stop signals only the process oso started for the session, by the stream's own handle, which sends
    nothing once it was reaped. A turn under way is cancelled first, with at most 1 s for its answer.
  - At oso's exit each session whose prompt waits for its answer is sent a cancel, and oso waits for the
    answers, at most 1 s for all together. Then it kills each process group, answered or not. Measured with
    opencode 2.6.7: a cancel ended the running command in all 13 runs, and was answered within 52 ms. After a
    kill alone a command ran on for 1.15 to 10.2 s in one probe and for at most 0.12 s in the 41 runs of
    another; why they differ is not known. With oso's end of the input and the socket closed, as when oso dies,
    opencode and its command were gone within 0.19 s. A real oso killed outright was not measured.
  - A request (step 6.7) can be allowed only if it gives its input whole, which oso reads from the request
    itself, never from an earlier update of the call. One whose input is missing, over the limit or no object
    can only be denied, and the reader writes no allow for it whatever the app says. Lines its block has no
    room for are counted there, and only `C-u y` allows it then, after a question.
  - A request whose call's row shows another input than the request gives is denied unasked. "Allow always" is
    never sent, and no orchestrator answers a request of opencode's. A subagent's title is opencode's text, cut
    and shown as text; it decides nothing. A denial's words are queued as the person's next message, and the
    row says they were sent only if they were queued.
  - **A read is judged by where its path leads, not by how it is written.** `read`, `glob` and `grep` run unasked only in the
    session's directory and its project, each link followed. What leads out asks, and so does what cannot be told within 2 s. For
    a path that is written as outside opencode asks about its directory, and what leads out of that one too asks again. An
    `AGENTS.md` or `CLAUDE.md` that opencode gives with a file read is judged with it, and `.env` by both its names.
    - It does not cover a link that changes between the look and the read, a hard link, the `AGENTS.md` or `CLAUDE.md` of the
      session's own directory and above, which opencode reads at the start, or an opencode whose searches follow links (2.6.7's
      do not; looked at again with each new version).
    - opencode's experimental `machines`, which lets an agent change the session's working directory, is off in oso's sessions: oso
      ends `OPENCODE_FLAGS` with `-machines`, after the login shell's profile, and starts nothing where that cannot be set. While
      opencode lists a tool `cd` all the same, no read runs unasked. A later version that has it under other names is not covered
      (looked at again with each new version).
    - **A space's worker also reads the directories its start named, unasked:** each a trusted repository of the space or a
      worktree of one, checked again just before the start. That holds for every file in them but `.env` read by name; a
      search with no filter can show a line of one, and a file that holds a key is read like any other. A link that leads out of
      them asks, and so does a directory that moved or became a link since the start. Writes, edits and commands there ask. What
      was given holds until opencode ends, also if the person takes the trust back meanwhile; the next resume does not give it
      again. An `AGENTS.md` in such a directory can reach the model unasked.
    - **A space's orchestrator reads the space's trusted repositories unasked** (step 9.5), by the same rule and with the same limits.
  - **A space's orchestrator** (step 9.5) runs on opencode only where `[spaces] orchestrator-driver` says so, which
    oso reads at its start and never from a file that a group can change. It starts in its space's directory, under
    the gate of a native one there; no other session on opencode does. The project's configuration is off there, and
    oso's rules hold for it, also if it only orchestrated a space before: `opencode_permissions = "own"` does not
    count, and opencode's tools for sessions are off.
    - What it is told is in two files, `opencode-space/ID/` in oso's state directory (`0700`, the files `0600`). oso
      writes each whole and renames it into place, before each start and resume. If a write is refused, a link or
      something else is in a file's place or a file reads back otherwise, the session does not start, and oso says
      why. An agent's shell can still change them while the session runs, as it can any file of the person's; opencode
      then tells the agent the changed text.
    - Five of oso's tools go unasked in it, which change nothing: `session_list`, `session_state`, `space_status`,
      `worktree_list` and `session_report_read`. Policies allow them for an orchestrator alone. A tool of a plugin's
      with such a name is asked about. What they return is other agents' text and names too, which may hold bad words.
      Every other tool of oso's asks, but the next two points'.
    - **`session_report` goes unasked in a session that another session started,** by a policy for that session alone, as for
      Claude Code (ADR 0352). It writes oso's record of the worker's own report and nothing else.
    - **`device_ask` and `device_look` go unasked in every session** on macOS (ADR 0382): the first has a question of oso's own, and
      the second gives nothing without a loan.
  - **A tool that oso does not know as opencode's own asks before it runs,** by oso's plugin, whoever calls it: the agent, a
    script or a subagent. In opencode each tool asks by itself, and oso's plugin asks beside it. An MCP server's asks by itself,
    and a plugin's that does so too asks twice. With no answer it does not run.
    - It does not cover a plugin's tool that replaces one of opencode's and keeps its schema, or that takes the name of a
      connected MCP server, nor what a plugin does outside a tool's call: it is code in opencode's process, which only a trusted
      project or the person's own configuration brings.
    - What oso's plugin says of a call goes in opencode's request under a name that no file can have. The plugin refuses any other
      request that holds it, and oso takes it only while the hook is on, alone in its request; the person can only deny any other.
    - A `patch` that another plugin replaced or changed is refused with no question, as opencode shows it by the agent's own text.
    - The list of opencode's own tools, and which of them opencode shows so, is looked at again with each new version.
  - **A call that a plugin changed asks about what would run.** opencode's request shows what the agent wrote, so oso's plugin
    asks first, with both, and the tool's own request shows both too. A changed read is judged as it would run.
    - It does not cover a plugin that changes a call within a script, or one that adds its hook while the session runs. For a
      script's call that asks, the question shows what opencode is to judge, after such a change.
  - **For a call within a script oso answers opencode's request by itself, after the person's yes to oso's own question about
    the same call.** It is the one place where oso says yes to opencode without a key of the person's for that request. The
    plugin does it by the request's ID, once, and only if the request is the same in all that it holds and no other open call
    could have made it. oso's policy, by which opencode asks for each call, stands behind it: with no plugin, or one that
    says nothing, opencode's question goes to the person. Another plugin may move a command's directory after the question,
    and oso cannot tell.
  - With `opencode_permissions = "own"` what runs unasked is for opencode's own configuration to say, links that lead out
    too, and the footer says so in the alarm colour.
  - Every other turn that runs in the process (step 6.8), one that opencode started itself or a subagent's, is
    stopped at oso's exit by the plugin's interrupt, with a fixed wait of 100 ms inside the same second; no cancel
    of the session's own turn reaches it. Measured, a subagent's command was gone 30 to 40 ms after the interrupt,
    and up to 220 ms on a Mac held slow, so there the kill may come first.
  - A resume (step 7.1) is the person's alone, never an agent's, but for what `oso-restart` ended (step 7.3), which an
    agent can ask for (ADR 0230): the new oso, or this one if it stays, resumes that. Each is gated as a start is, by
    the trust and the permissions in force then. The restart goes on only once each such process has ended, and stays
    where one has not within 10 s. A resume opens the session's own conversation in its own directory, or nothing: an
    answer that names another is refused, and a directory opencode names instead is shown and not followed. oso sends
    nothing by itself. Another process on the same conversation is not noticed, by oso or by opencode.
  - The earlier turns that a load brings (step 7.2) are opencode's text, shown as such and held within limits while they
    come. They decide nothing: no state, trust or answer comes of them, and a request among them is refused.
  - Its models, levels and slash commands (step 8.1) come from opencode, a provider or the project. Their names and
    descriptions are escaped and cut before they are shown, one that is not a single plain word is not offered, and only
    an exact value from the list is sent back. `/model` and `/effort` are set by the person from the composer alone.
  - **Completion makes a project's command easier to send.** Its file can hold a shell block that opencode runs with no
    request when the person sends the command (section 5 of the ADR). oso cannot see which commands hold one, so it marks
    none. They are listed only for a session in a project the person trusted, and only the person sends one.
  - **An agent of opencode's is no permission mode** (step 8.2). `S-TAB` goes through them, and only the person presses it.
    What asks stays oso's hook and policies, whatever the agent. Its name may be a project's, so the footer shows it
    escaped and cut, behind oso's word `agent`, in the quiet colour, and after the warning of `"own"`. opencode calls
    its agent `plan` read-only, but its shell runs what is allowed: oso shows no description of an agent.
  - **opencode's questions are answered by the person alone** (step 8.3), in the float of Claude's. They are read from the
    form that the answer goes to, only of a call that the session showed, and whole or not at all. Their text is the agent's,
    escaped and kept from oso's rows as Claude's is. An answer goes once, each pick as the form's own value.
  - **A command that the agent detached lives on** after a stop, oso's exit and oso's death.
- A native session's control layer (ADR 0165, step 2c) writes only `initialize`,
  `interrupt`, `get_usage` (part 3a) and `set_permission_mode` (part 3b), and reads of an
  answer only its id, its success, its error, cut to 256 bytes and logged escaped,
  `initialize`'s slash commands (below), its models, its permission mode and whether Remote
  Control is available, `get_usage`'s cost and two windows, and `remote_control`'s address and
  id (ADR 0181), `remote_control` at the person's command alone; it answers no request of the CLI's. `SIGINT` goes to the session's
  process alone, never its group, and only on Unix: on Windows it would end the process at
  once and leave its tools running.
- A native session's model and effort level (ADR 0165, part 3c) go on a later process's
  command line, `--model=` and `--effort=`, one argument each, only from the person's own
  `/model` or `/effort`, sent from the composer, and only once the `result` that ends that
  command's turn names it, is no error, and its reply says the CLI set it. What a stream line
  says alone notes nothing: the model or level is the one the person sent, a model one word of
  ASCII letters, digits and `._:/@[]-` that does not start with `-`, a level one of the five
  `--effort` takes; an effort's reply must name the level asked. A forged `result` can at most
  note what the person asked, though it can do so where the CLI refused or capped it: a model
  or level the person's settings would not take on `/model` or `/effort` then goes on the
  command line, where whether the CLI holds it to those settings is not measured. The person's
  own command includes text an agent put in the composer (part 2f escapes only the start of
  what it puts) that the person then sent. Nothing of it is
  in the record across oso's restart; the restart's state carries it for a session the
  restart resumes (part 4c), read again by these rules. Completion over the models and levels shows the CLI's
  text as completion rows show any text, escaped, and puts the one chosen in the composer,
  unsent.
- oso changes a native session's permission mode (ADR 0165, Q4, part 3b) only on the
  person's key: `native-session-cycle-mode` (`S-TAB`, `Person`); no agent or channel method
  sets one, and a plan the person approves with `acceptEdits` or `auto` (part 3d) counts as
  their choice. The CLI changes it too, as approving a plan does. The modes oso sends, in
  `set_permission_mode`, `--permission-mode` and the bridge's `setMode` (only `acceptEdits` or
  `auto`, after a plan), are one type's, which has no value for
  `bypassPermissions` or `dontAsk`, so neither can be sent. A later process of the session is
  given the mode it held, as `--resume` keeps none: the one oso gave its process until that
  process says one, else the one the CLI said last if it is `default` or `plan`, or if the
  person switched to it here, else `default` once the person switched here. The stream is not
  authenticated, as a tool the session runs can write to it: a line that says `acceptEdits`
  or `auto` is shown but never carried unless the person chose it, and once the person
  switched, a later process never falls back to the settings' mode, which may ask less. Only
  the first `initialize` answer that succeeded is read; one after a refusal or a wait that
  ended is still taken, as the CLI speaks the protocol (step 2c). A fork starts as its
  source's next process would. A tier-1 switch whose resume is refused (the project not
  trusted now) is over. A new session gets no mode, and starts as the person's Claude
  Code settings say; so does one that comes back stopped after oso's restart. One that
  `oso-restart` resumes (part 4c) starts in the mode the instance before would have given its
  next process, from the parent's state, taken as the person's choice. A tier-1 switch stops
  only an idle process, and only while a resume may start (no stop asked, no quit or restart
  waiting); the resume is judged under trust then. A mode that is not readable as itself
  (ASCII letters, digits, `-`, `_`, at most 256 bytes) is not shown.
- The slash commands a native session's CLI lists (ADR 0165, step 2d) are the project's text
  as much as the CLI's, as a skill's description is its file's: at most 512 and 8 aliases
  each, each hint and description cut to one line and 256 bytes, a name or alias longer than
  that or holding a space, a control, an invisible or a bidi character dropped, a project's
  marked `not built in`, and shown only in the person's completion rows, which escape controls
  and bidi characters. `/clear`, which would move the conversation to a session id oso's
  record does not follow, is refused at each write, whatever a project's skill takes its name,
  and an agent's brief held in the composer; a session whose conversation moved anyway, as its
  stream's session id says, neither resumes nor forks while oso runs.
- A native session's `claude -p` asks the person about a call on its own stream, as its line
  names `--permission-prompt-tool=stdio`
  ([ADR 0195](adr/0195-a-native-sessions-requests-over-its-own-stream.md); before it, through its
  bridge's `permission` tool, [ADR 0165](adr/0165-native-claude-sessions-the-route.md), step 2):
  - The CLI writes a `can_use_tool` request on its standard output, and oso answers on its
    standard input, which only oso writes. No line of the stream answers a request: what a
    model, a tool or a project prints comes inside another line's JSON string. A line can close
    one, by a cancel of its id: the call does not run, and the session waits until it is
    interrupted (accepted, Q3 (a)).
  - An answer names only an id the CLI gave, once, never after the CLI cancelled it, and never
    carries `toolUseID`, which the CLI's orphaned-permission path would run again for an answer
    no request waits for (read in CLI 2.1.332; measured in P1 to run nothing without it). An id
    given twice closes oso's request and is denied once. A request oso cannot read but by its
    id is denied at once; one of another kind is refused at once; at most 16 of a session's
    wait, and the ids given are kept within 1,024. The writer keeps 16 places for answers
    beside the messages, so that a full queue of messages refuses none.
  - A request the CLI marks `requires_user_interaction` is the person's alone: a space's
    orchestrator never answers it. One for a tool oso has no place to ask in (all but
    `AskUserQuestion` and `ExitPlanMode`) is denied unasked, unless the auto mode's classifier
    handed it over. `permission_suggestions` are not read.
  - With Remote Control on, whoever holds the person's account answers the session's requests
    on claude.ai too, its calls, questions and plans; the CLI takes the first answer and
    withdraws the request here, and the call's row says `answered on claude.ai`.
  - The sessions' socket, `<pid>-session.sock`, stays for the bridge's early claim, and for
    the plugin of the next point: a second socket a release build listens on without the
    person's command, from a native session's start until none runs or starts, with the agent
    channel off or on. As a bridge it lets in only a running native session's, as ADR 0121's
    claim judges it, one per session; it never asks the person about a connection, and takes `version` and the
    claim alone. The bridge, started with `--claim`, connects as MCP's `initialize` comes,
    before the session's first turn, and lists no permission tool; a second process that claims
    a session's slot, as a command the session runs can, is refused, and the person is told.
    The slot is bound to the process that first held it while the session's `claude` runs, as
    the channel's is, below. The claim proves only who holds the session's slots: a request is
    the session's as it comes on the standard output of the process oso started. Neither is a
    boundary against another process of the same user.
  - The sessions' socket also takes oso's plugin in an agent's own process
    ([ADR 0341](adr/0341-agent-drivers-per-session.md), section 10), told from a bridge by its first line.
    It must be a child of the process oso started for a session, and the first one proved is the only one
    let in while that process runs. Of a session taken over, that process is known by its ID and by when it started, as
    for its bridge. The plugin's connection waits until the session's stream is here. This does not prove who speaks: it is the agent's program, not oso's,
    and a project's own plugin runs in it. So what it says is a state and gives no permission, no line of
    it is answered, and it reaches no method. **A project's plugin can pose as oso's** (the author,
    2026-12-24): when oso's is lost, and with it the hook, it can say that all stands, and oso cannot tell.
    Trust in the project is the guard. The plugin names the directory it works in, which is shown only
    escaped and cut; each directory that came must stand, at most 32, or the session ends. A command the
    session runs is one process deeper, and is refused. The plugin connects again to the same path when its
    connection closes, for as long as opencode runs; oso proves the process each time. Where oso closed it for what
    came on it (too many lines, or one that is none of the plugin's), the session ends and the plugin is not let in again.
  - opencode's own tools for sessions, worktrees and automations do not ask, but for a move to another
    project, and making a worktree runs the repository's `post-checkout` hook. oso turns them off in a session an agent started, also on the
    person's `y`, and in a space's orchestrator; they are on in one the person started (the author,
    2026-12-24). oso reads who started it from the session's record, at each start of its process, so a
    resume keeps the answer. The record is no boundary: an agent can write that file, and one that names
    the person there has the tools from its next start.
  - The person is asked about the call as the session's own stream has it, by its id and tool,
    and only if the request's input reads to the same target; a request whose call does not
    wait in the stream within 2 s, or that stops waiting before it is asked, is denied unasked,
    and Claude Code's call is asked about once. opencode asks as often as a call needs it, so there each
    request is asked and answered by its own id, once. A request that oso refuses unasked leaves a row in
    the conversation and a line in the log. What only the request carries is shown from it, marked so
    where it is a plan: a reason, an edit's strings, a question's text, an `ExitPlanMode`'s
    plan. So the CLI's request can show its own text for a waiting call, under that call's tool
    and target; an allow to it runs only that call (step 2e-2).
  - **A call** is asked in the session's conversation (ADR 0182): a block, the transcript's last text, of
    all it asks for, and a line of keys docked under the transcript, both withheld from agents, as the
    transcript is. Columns 0 and 1 of the block are oso's, its title names of Claude's side the tool
    alone, escaped, and the line is in oso's words; the bar, the ground and the chips are drawn where
    highlights say so that only oso's code gives. A subagent's call says so in the title, by the parent
    its message in the stream names, and the block's first row is then the task its agent was given, Claude's
    text: after oso's `for the task: `, on one line whatever it holds, cut at 200 cells with `…`, and read
    before `y` as every row is (ADR 0353). A path that is a link, or goes through one, has a row of oso's under it
    that says where it leads and whether that is in the project (ADR 0182, "Where a path leads"): for a read or a
    search only where it leads out. oso looks before the block is shown, off the UI thread, for at most 200 ms, and opens no
    file; where it cannot tell, the row says so. A link may change between the look and the call, a shell command's
    paths are not looked up, and the target is in no log and no report. A block shows at most 2,000 lines, and says how
    many are missing in a longer one. A file's path and its row stand before the change, on opencode too; only what comes
    after another long part, as what the agent wrote of a call that was changed, may have its path among those not shown.
    Its tabs and the spaces ADR 0097 names are marked, whatever the
    setting. `y`
    allows only once every row of it was read: shown whole, none of it under the composer's float or under
    the line, which lies over the transcript right above that float (ADR 0353), wrapped, in a frame that was
    presented, in the window that carries the line, while it or its docks are selected, oso's
    window is in front and in sight, and nothing is open over it nor drawn over its text: no prompt, menu,
    float or key list, and no mark of the rows below, draft's pill, message or search card. What was covered
    is read by a frame that shows it uncovered. No time is asked for (ADR 0315, "A going takes no wait"): that a call
    was read says that it was shown, not for how long, so `SPC SPC SPC y` allows a long call that nobody can have
    read. Its last row is in view at the key, and counts whether or not the call's
    text ends in a line break. Why a key did not answer shows in the line, over no row of the call.
    What is not shown, or was not read, is allowed by `C-u y` alone, after a question bound to the call,
    which closes as oso loses the front. A line
    the person went to takes their next key, once a presented frame showed all of it; before that a key is refused.
    So going there and typing on answers, if the first letter is `y` or `n`: nothing but the going itself keeps a key
    meant for elsewhere from answering. A wait of 500 ms, to a chord's or an argument's first key, is kept for what
    they did not go to: a call that took an answered one's place, one that shows again as a prompt closed over it (1.5 s
    more after one an agent opened), one that changed after they had seen it, and oso's window coming in front. Going to
    it, by `C-c C-j` too where point is there, ends that wait. No letter in the composer answers it. `C-c y`, `C-c d` and `C-c D` there do
    (ADR 0308, "An approval answered from the composer"), under the same checks, with the composer as the
    selected place, and there always 500 ms since point came there, the call was shown, oso came in front and the key
    before, and also not within 500 ms of a composition or a dictated text, nor during one;
    none allows a call not all read, and none comes from a macro, a held key's repeat, input held back or
    an agent. They answer no question. Point goes to the line only as the
    person goes there (`C-c C-j`, `C-x o`, a click; ADR 0315), never by itself, so that no key meant
    for the composer or the transcript answers it. An `ExitPlanMode` whose plan cannot be read is denied unasked, and said.
  - **A space's orchestrator** ([ADR 0186](adr/0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md))
    is listed, by `session_list`, `session_state` and `space_status`, the request each native
    worker of its own space shows now: oso's id for it, its tool, its input up to 8 KiB of JSON,
    and whether it may answer it. No other caller gets the field: not a worker, a former
    orchestrator, another space's, nor for the orchestrator's own requests or a terminal
    session. The input is `null` where any string of it, a Bash token as the shell may join it,
    or a search's pattern of names may name a secret by ADR 0044's names, or for a question or
    a plan. It may allow only a tool the person lists in
    `[spaces] orchestrator-answers`, by its name, which means that one tool, or by its kind
    (`kind:read`, `kind:search`, `kind:edit`, `kind:run`, `kind:fetch`; no other kind can be listed, and
    a call allowed by its kind alone must name its path or its command;
    [ADR 0341](adr/0341-agent-drivers-per-session.md)) (none by default; never an MCP tool; never from a file a
    group can write; none while either key has a bad value), with absolute paths lexically under
    the worker's directory and not in its `.git`, `.claude` or `.mcp.json` (a relative path, or a
    search with no `path`, follows the worker's `cd`, so stays the person's), and a command that
    matches no deny pattern, the built-in ones or the person's `orchestrator-answers-deny`, which
    only add to them, case ignored, in any reading of its quotes, continuations and empty
    expansions. Names are judged as the disk may fold them
    (ASCII case, letters macOS and Windows fold to ASCII, Windows' trailing dots, streams and
    short names), so a spelling only catches more. A path that is a link, or goes through one, is judged
    by where it leads too: one that leads out of the worker's directory or into those three, and one
    that could not be looked up, stays the person's to allow, and one that leads to a name of a secret
    has its input withheld. The listing says where a link leads. These checks are best-effort, not
    a boundary: a link may change after the look, and a command may spell a name
    or a command no pattern reads. Once Bash is listed, the orchestrator's judgment is the
    guard. It answers with `session_answer`, an agent-reach tool counted in the 30-a-minute
    limit: only as its space's current orchestrator, judged at the call, never a worker or
    another caller, never its own request, and only the request shown now, named by oso's id
    and its tool, judged again under the rules in force then. Its allow is the single
    `permission::allow()`, with no `updatedPermissions`, so nothing changes for later calls; a
    deny carries at most 200 plain characters of its reason. Questions and plans are neither
    allowed nor denied. A request the person answered, one answered already, and one whose
    `C-u y` question or note is open are refused. The person sees each answer on the call's row
    ("allowed by" and the orchestrator's name, or "denied" and, after what the call works on,
    "by" and the name), in the echo area and in the agent log.
  - **Only a key pressed now answers** a call, a question or a plan: no macro's, none held back while
    something else went on, no repeat of a held key, and no text an input method commits.
  - **Questions** are asked in the conversation, a call's all in one block (ADR 0182, R2b; ADR
    0310): read whole and made on the socket's thread, and denied unasked, never cut, over 64 KiB
    of input, 2000 lines of a block, 32 questions or 99 options, or where two
    questions or two of a question's options are alike, or a label of one that takes several
    holds `, `; the row and the echo area say why in oso's words. They are answered in one float,
    `*questions: NAME*`, which only `C-c C-j` opens, never by itself (ADR 0315): its buffer is
    internal, read-only and withheld from agents, who run no command while it is selected, a look
    included, as a mark or a scroll moved there would steer what is sent; oso's marks stand before
    Claude's label and
    description, which are escaped there, a line's start that would read as oso's mark on `◌`.
    Every other field of the request that holds something is there by name and value, after oso's
    `also`, as the answers give it back too, and is read with its question; Claude's own `answers`
    never go back, nor its `annotations`, the notes on them, which would read as the person's.
    Picks are free: `RET`, `SPC` and a digit take or toggle an option and send nothing, though a
    digit picks nothing before a presented frame showed the float. The send is the one gated act, and so is
    declining: `C-c C-c`, or `RET` on `Send`, sends every answer in the call's one reply only once
    each question has one and was read, all its rows in the float's view, under nothing open or drawn
    over them, while oso's window was in front, and a presented frame showed the float. As for a line, it waits 500 ms only
    for a float that came or changed by itself and for oso's window coming in front, and going to it ends that wait; it
    also waits 500 ms since a composition was committed and since a dictated text settled, and takes nothing while a
    dictation or its fix is under way. A change of picks starts no wait, so `RET` right after a digit sends a wrong pick
    before it can be noticed (ADR 0315, "A going takes no wait"). In a call of one single-choice question, which has no Send, a pick sends, and is
    gated so: one refused picks nothing. An own answer is read in a prompt from `Other…`, and
    stands in for a single-choice question's pick, or follows a multi one's picks, until the
    send. Only a request that waited behind one the person answered keeps point at its line,
    whatever the source; from one that went otherwise, or that a space's orchestrator answered,
    point goes to the composer. `y` and `C-u y` answer no question, however much of it was read.
    An own answer that a yank made secret, or one over 64 KiB, is refused; its prompt's history is
    the minibuffer's, never written to disk.
    Questions stay the person's whatever form they show in: a space's orchestrator is judged by the
    tool, never by the form, and answers them neither way (ADR 0186).
  - **Plans** are asked in the conversation too (ADR 0353, "A plan"): a block, the transcript's last text, and
    the same line of keys, both withheld from agents, and no agent command runs with it in front, a look included
    (below). Its title is oso's words alone. Its text is drawn as a reply is, with every word, every link's target
    and every mark that nothing else tells; `RET` shows it as written, and so it is with highlighting off or with a
    carriage return in it. Every line of Claude's starts after two of oso's cells, one that would join them after a
    base of its own, and what shows as nothing is boxed or escaped, so that none of it stands where oso's words do;
    the bar, the ground and the chips come only from oso's own spans. Every other field of its request that holds
    something is under it, by name and value, after a row of oso's, a text with a control character as JSON, as an
    approval gives them back too: they are read as the plan is, and where not all are shown the plan is never all
    read. A plan is no call: what answers it is decided by what the request is, in one place, so that no key, no
    command and no space's orchestrator ever gives a call's allow to a plan, an approval to a call, or either to
    questions, and an answer that is not of the request's kind is dropped before the request leaves the queue.
    `y`, `a` and `A` approve only once every row of it was read, by the rule of a call's rows above, with what lies
    over them counted; what was not, or a plan oso cut, only by `C-u y` or from its edit, after a question that says
    how much that is. What was read is kept in the plan's own bytes: another width, or as written and back, reads
    nothing that was not shown, and a table is read only once all its rows were. There is one text for all windows
    on the session, for the narrowest, and only the window that carries the line reads it. Its keys are `Person` and
    pass a call's gate above, from its line and, for `C-c y`, `C-c d` and `C-c D` alone, from the composer: the
    waits, oso in front, no macro, held key, composition or dictation, and a line shown whole. A
    plan drawn anew, or in rows of another width, under the hands of a person who had seen it, waits 500 ms,
    so that no key answers a text they had not seen so, and nor does the `y` of a question open before its approval. `a`, `A`, `e` and `C-u y` are
    the line's alone, and no letter in the composer answers. Whatever goes wrong, the bridge denies: a call runs
    only on the person's `y` or answers, an `allow`
    gives the CLI back the input it sent, and only an `AskUserQuestion`'s takes answers, the
    person's alone, and an `ExitPlanMode`'s the person's edit and mode (below). A
    note holding a yanked secret is refused, as `session-send`'s note is.
  - A plan (part 3d) is also approved with a mode after it, `acceptEdits` or `auto`, the
    only two the protocol and the bridge carry: an answer naming any other mode, or a plan
    that is not a string within 64 KiB, denies, and only an `ExitPlanMode`'s `allow` takes
    either, so no other call's answer sets a mode. `auto` lets the CLI's classifier run what it
    judges safe unasked; it is the person's `A` (or `C-c C-A` in the edit), under the
    checks of any key of its line, and then `y` to a question, as `A` begins many a typed
    sentence. The question is kept for the call it asked about, and its `y` approves only that
    call while it still waits, its edit checked again, and only after a quiet moment
    since the question opened, or oso's window came in front again, and since the key before
    it, as a question takes other keys
    without closing; a question closed otherwise is dropped.
    An edit of the plan, `*plan: NAME*`, is the person's draft: withheld from agents, which may
    not change it (`Mode::Plan`, kept as a composer's mode is), approved only by the person's
    keys there, once a presented frame showed the edit, 500 ms after oso's window came in front,
    never from a macro, and only for the call it was made for. One that differs from Claude's
    plan asks y or n first, saying how many lines differ; that question is as auto's, and its `y`
    approves only the edit as it was when asked. No agent command
    runs while it is selected, a look included, as cursors or a region would steer the
    person's typing into what they approve. It is sent
    only if it differs from Claude's plan, never cut, and never once a yank made it secret.
    While an edit that differs waits, the line's approvals are refused, so that a `y` never
    approves a plan the person changed. Claude's plan text in it is shown as an editor shows
    any text; what goes back unedited is the CLI's own plan, as its request gave it, and an
    edited one goes back whole as the person's, any of Claude's text left in it included.
  - A session's to-do strip (step 3, part 3e), `*todo: NAME*`, is withheld from agents too, and
    holds Claude's text apart from oso's: each item's text after oso's mark, in its state's
    face, which no word of oso's there but the mark has, its control characters as spaces, cut to
    the strip's width, so that none of it runs off the strip or stands where oso's keys show. (Until
    2026-11-24 the faces were not drawn, and the place alone told it.) Its list comes only from the main thread's
    to-do calls' results, matched with their calls, at most 100 items of 256 bytes; oso
    never reads the CLI's task files.
- A native session's host ([ADR 0312](adr/0312-a-host-per-native-session-that-outlives-oso.md),
  step 6b) is looked at, and stopped, only as the person asks:
  - `session-hosts` (`Look`) and `oso hosts`, in every build, look at each host in oso's private
    directory through `attach::look`, which proves it first (the listener is the process its
    socket names, and runs the host's code), and is told no blob, pin or line. A look takes no
    owner's place and does not restart the orphan timeout. The rows are escaped before they show.
  - A stop is `SIGTERM` to the host only, which ends its `claude` as a stop does, then itself; it
    is sent only after the person's `y` (in oso, `session-host-stop`, `Person`; from a shell, `y`
    on the terminal, and none with no terminal), through `process::Carried`, only while the
    process with that ID started when the look found it (read before and after the look, and
    kept only where both agree). A host its look did not prove, unreachable or unverified, is
    never signalled, as its ID may be another program's. That holds too for one whose program was
    replaced on disk since it started, and for one oso names a session for: the registry and the
    system's parents name it for what oso says alone, and prove nothing. A host attached here is stopped
    through its session, as `session-stop` stops one, with no signal.
  - `oso hosts stop` refuses the host it runs under, and so its `claude`, as the ADR's section 4
    has it:
    the far end of a socket pair it makes is itself, whose ancestry the system tells.
  - At start, a host is attached only if its look says it is orphaned, of this state
    directory, and runs a session the record has stopped; a host of wire version 1, which
    refuses a look, is attached as before, and kept only so. Since step 7a, every macOS build
    attaches so, at its start and through `oso-restart`, whatever `[sessions] host` says: the key
    decides only whether a new session starts through a host (on unless `false` since step
    7b, in every build).
    What is attached is unchanged; only the builds that may attach are wider.
  - `a` in `*Session Hosts*` (`session-host-attach`, `Person`) attaches the host at point only
    if its row says it is orphaned, of this state directory, and its session is stopped here; it
    is looked at again and attached as at start, and another oso's is not waited for.
  - A host that crashes (its connection ends with no end of `claude`'s, while oso neither let it
    go nor ended it, and its process is gone within 1 s) leaves its `claude` unread: one still
    running 5 s later is sent `SIGTERM`, its group while it leads one, through
    `process::Carried`, by its ID and the start its host said, so that a reused ID is never
    signalled.
  - A session on opencode (ADR 0341, step 7.4) is taken over the same way, and more is needed for its plugin, which asks
    the person's permission and knows only the socket of the oso that started its process:
    - oso listens at `PID-session.sock` of an oso that has gone, for the sessions' socket alone, and only when no
      process has that ID and nothing listens there. It proves each connection there as on its own socket: the same
      user, and a plugin only of the process taken over. If it cannot take the name, it ends that opencode through its
      host (`SIGTERM`, by the ID and the start proven at the look), and the session resumes under the trust in force
      once that process has gone, and not before, by the person's command neither.
    - Each session on opencode starts through a host where Claude Code's do, with the environment that a start without one
      gives it, and outlives its oso as long as theirs. If the host fails, a new session starts without one, and a resume does not start.
    - A resume looks at the hosts first, and is refused if one runs the session or does not say what it runs, unless
      Claude Code runs under it. The look signals nothing.
    - Until the plugin is back, opencode's calls that must be asked wait, and oso sends nothing.
    - Its earlier turns are read by a second opencode, which oso starts for this alone and ends with the reading, after
      30 s at the latest (its group: `SIGTERM`, then `SIGKILL`). It is started only in a project trusted as for a resume, looked at
      before each start, and only from the file that the proven process at work runs, when `--version`, run
      with no shell and an output of at most 4 KiB, names the version at work. A wrapper named in `[sessions] opencode` is not run
      for it, so what the wrapper sets or shuts off does not hold for this reading. The path reaches the login shell as an
      argument, never in its text. It gets no plugin, MCP server or model, and none of the person's or the project's opencode
      configuration; it is told to look for no update and no list of models. It is sent `initialize` and `session/load`
      alone, and what it asks is refused. Its text is held within a load's limits, and decides nothing.
    - The host's memory holds the brief a session is started with until opencode has it, as it already holds what the person
      sent in its log. Neither is written to a file or a log. It is never sent by itself.
  - Dev hooks, in no release build (`just release-safety`): `OSO_DEV_HOST_ORPHAN_MS` asks
    each host for a shorter orphan timeout, which a host takes only from its owner and only to
    shorten; `OSO_DEV_HOST_VERSIONS` makes the versions an attach and a look say; `OSO_DEV_HOST_ATTACH_DELAY_MS`
    and `OSO_DEV_HOST_PAST_DELAY_MS` have the look for the hosts, and what a taken-over session said, wait.
- Its MCP tools reach oso only through the `oso mcp` stdio bridge and the agent channel, a Unix
  socket with a peer user check (and a native session's permission questions through the
  sessions' socket, above); no TCP port is opened. There is no code-execution tool, and
  no way to write a file that could run code later without the person's yes: the channel opens
  only files that exist, saves without asking only buffers the person visited, and never saves
  oso's configuration or trust ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)). The threat is
  an agent steered by text it read, and other processes of the same user:
  - The channel is off until the person runs `agent-channel-start`, or `[agent-channel] start =
    true` in `config.toml` starts it at launch. Only the first look at the file starts it, and a
    reload never does; a file that other users in a group can change, or the way to it, does not
    start it ([ADR 0108](adr/0108-the-user-configuration-file.md),
    [ADR 0110](adr/0110-adr-0108-as-built.md)). Each new connection asks the person on its
    first request, however the channel started, from the keyboard only, naming the process as it
    reports itself, and `oso mcp` only when the process runs oso's own program. A connection
    that sends nothing within 2 s is closed unasked and uncounted, so a probe raises no
    question. One connection waits at a time, at most 10 ask a minute, at most 60 connect a
    minute and 2 are open at once (a hosted session's bridge apart, below), and a refusal holds off new connections for 60 s. One let
    in sends at most 30 requests a second. The modeline shows `Agent` while it is on, and
    `*Agent*` lists each request without its text.
  - While a native session's request waits in front of the person (its line, composer,
    transcript, plan's edit, or a call's whole input or result selected), `open` shows no file, one it is loading among them, which is
    dropped, and no command runs, a look included. With one in a window of the frame, no
    command that changes the windows or how they are drawn (line numbers, the current line's
    band), goes through the buffers or explains a session runs; with the side window selected
    too, no command runs and `open` shows nothing; and while any waits, an agent switches neither
    highlighting nor wrapping, nor the session shown. An explanation that comes late is not shown
    over a request, and a session that moves into a space starts behind where it would be;
    while a session's request waits, no agent
    renames it (ADR 0182, "Point" 8).
  - It runs registered commands only, by name, with arguments checked against their spec, and
    no keys. Each command declares a reach: `Look`, `Change` or `Person`. The channel refuses
    `Person` commands: exiting, `M-x`, answering prompts, reading the clipboard, emergency
    copies, passphrases, and later trusting a project, spawning processes, secret buffers and
    secure input. A channel action never starts a process by itself (M4 onward, as nothing that opening or
    saving starts in M3 runs one): what an agent's open would start waits for the person's
    first command in that buffer, and what its save would start, such as a format on save, a reload of the Flutter app that runs, a
    language server's check or the tests again, for the person's next save of it. oso's own work, such as the
    whitespace cleanup, runs at once. Each kind of thing opening or saving starts declares
    whether it runs a program, with no default, and the modeline and the agent's reply say what
    waits ([ADR 0118](adr/0118-what-an-agents-open-or-save-starts.md)).
  - A command or a menu the host hides until its feature is set up
    ([ADR 0191](adr/0191-local-tools-and-services.md)) is not there for it: `commands` leaves
    it out, and a run of it is refused as one of no command by that name, whatever its reach,
    so the channel learns nothing of what the person has set up. The dev socket's
    `run-command` refuses it the same way.
  - It runs nothing while a buffer that may hold secrets is shown, while the person is in a
    prompt, a key sequence, a composition or an isearch (ADR 0082), while a mouse button is
    held, within 1 s of the person's last key or mouse press or release, or while a
    question it opened is open. A session tool that changes something with no question of oso's waits
    that second out, up to 10 s, and is refused then; each key begins the second again. It is dropped
    with its connection, and as the person stops the turn. The channel does not open a path that matches the secret patterns, and
    shows a file it opened only once it is judged ordinary. Its state withholds what
    `get-state` withholds, and never has keys in progress, prompt input, the kill ring or the
    clipboard.
  - A question it opens starts with `Agent:`, is answered by the person, and takes no answer
    until a presented frame showed it. It opens only as the person goes to it (`C-c C-j`, ADR 0315),
    and then takes their next key, so going to it and typing on answers it if the first letter is `y` or `n`; till then
    it waits off the prompts, which the modeline says, and no key reaches it. One that comes in front by itself, as
    their `y` opens the next, takes no answer for 500 ms. `C-g` puts it back to wait and refuses nothing; `n` refuses. What the
    person's own `y` runs asks at once, as the person is there. Its kills never reach the OS clipboard, and its text enters
    no prompt history.
  - A picture of the window ([ADR 0259](adr/0259-a-picture-of-osos-window-for-agents.md))
    draws only the gutter and text area of the windows whose buffers `text` gives; every
    other pixel (other windows, a web page's, modelines, dividers, the echo area, and every
    float, with a cell's margin) is painted over on its own thread before encoding, by a list
    of what may show, so a new kind of pane is hidden until decided. It is refused while a
    buffer that may hold secrets is shown or around one, while a prompt is open, during a
    composition and while kills are listed; one at a time, at most two a second. Pixels
    never reach `*Agent*` or the disk.
  - The screen as text ([ADR 0294](adr/0294-the-screen-as-text-for-agents.md)) follows the
    same rule, in one module (`channel/sight.rs`): a window the picture paints over is a line
    that says its kind alone, never its buffer's name; while the picture would be refused, no
    window gives its rows, point, region or modeline; a modeline gives only the segments named
    (never the sessions' counts, the space's name, a page's words or a terminal's title); a
    prompt says its kind, and its label only for a question the agent caused; the echo area
    is withheld as `state` withholds it.
  - **Whose windows an agent sees and acts on** ([ADR 0292](adr/0292-an-agents-open-and-run-go-to-its-sessions-space.md)):
    a hosted session's `open`, `run`, `state` and `screen` have its own windows, its open space's, or for a
    session in no space those of spaces off. While others are in front it never reads, changes or pictures
    them. While spaces are off, the windows the person looks at are those of a session in no space, so its
    agent does read and act on them, by the rules above. So does an agent from outside oso, and a session
    whose space is closed or not made yet, on whatever is in front.
  - **No breakpoint is told** ([ADR 0371](adr/0371-a-debugger.md)): their commands are `Person`, `state` and the screen as
    text leave them out, a picture for an agent is drawn without the debugger's marks, what stands behind lines and the bands of the lines where
    a program stands and of a caller looked at. Why one was not placed is withheld where it is said, and their list withholds its text. An agent
    can guess that a file has one, or that a program stands in it, not where: in a file with no language server the text
    is a cell narrower while either is so, and a list's buffer is named as any other.
  - The dev socket's screenshots, restart handoff, timings and hot reload stay dev-only. A
    release build's handoff runs only from the person's `oso-restart`, or a hosted session's
    `restart` tool that the person's `y` or `[sessions] agents_restart_without_asking` allows
    ([ADR 0230](adr/0230-agents-restart-oso-after-an-install.md): without asking only from a
    session the person started, into a new build, with no launch-only setting of the file
    changed since the start, read again for the call), over a socket pair with its child
    ([ADR 0133](adr/0133-keeping-terminals-over-an-update.md)). It starts only the
    binary the instance came from, by the path it had at start, once no one but the person and
    root can change it or a directory above it; the agent channel stops before it. The new
    instance takes its end of the pair only from its parent, reads the terminals' masters only
    once that instance has gone, and restores no library snapshot until the snapshot is on, so
    its decoder reads nothing from the pair.
  - An agent it lets in reads any file oso can read, except files that may hold secrets, and
    edits the files oso has open. Any save of a buffer the person did not visit asks the person.
    `C-x C-f`, `C-x C-w`, `C-x p f`, `M-s r` and `kill-buffer` are the person's only. The channel switches buffers by
    name, but never to one that may hold secrets
    ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md),
    [ADR 0088](adr/0088-switching-and-killing-buffers.md)).
- oso writes no hook into Claude Code's settings. When the person sets
  `[sessions] steer_worktrees = true`, a session oso starts gets one `PreToolUse` hook for that
  session only, passed with `--settings`
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)); no hook reports a session's state.
  The hook is `oso hook deny-worktree`: it reads at most 64 KiB of standard input, starts
  nothing, and allows what it cannot read. It steers Claude, and is no boundary.
- **A worker in Claude Code's own interface tells oso of its commands through hooks**
  ([ADR 0352](adr/0352-a-workers-report-checked-by-oso.md), section 5). A session that another session
  started, and no other, is passed three more with `--settings`, around `Bash` and after an edit. Each runs
  `oso hook ran --pid PID` in the background, so it denies nothing and changes no call.
  - **What it sends:** the call's id, the time, the command's text cut to 2 KiB and its length, its directory,
    whether a subagent made it, and how it ended; of an edit, only that there was one. Never what a command
    printed: of an error it reads the status in the first line. It reads at most 8 MiB of standard input, writes
    no file and starts nothing.
  - **Where it sends it:** to `<pid>-ran.sock` in the private directory, a third socket a release build listens on
    without the person's command, while such a worker runs or starts. It answers nothing: it closes.
  - **Who is heard is judged before a byte is read,** by the system's word on the process that connected: it runs
    oso's own program, and its parent is the `claude` of a worker that runs now, by id and start. The hook names
    no session, so it can speak for no other worker. Another program under a worker's `claude` is refused and leaves
    that worker's record a gap: on Linux, where a program is told by its file, that is every hook once oso was
    replaced on disk as it runs. A hook waits until oso has its line, 2 s at most, so that oso
    can read its parent.
  - **It is a worker's own word, and no boundary.** A worker's shell can run the same hook with `exec` and tell of
    commands that never ran. The record says `from: "hooks"`, no state comes from it, and it gives no permission.
  - **The id and the start are read just after the connection, not with it.** If the hook ended and its id was used
    again meanwhile, oso judges the new process. That one is refused, unless it too is a hook of a worker: then the
    line counts as that worker's, a false entry in its record. If `claude` ended and its id was used again, the
    start differs, and the hook is refused.
  - **If `claude` ends before its hook is judged,** the hook has another parent, as Claude Code does
    not wait for it. It is closed as a stranger and its line is lost. Nothing in the record shows
    that, so of hooks oso never says that a list is whole.
  - **Limits:** 64 lines served at once, 16 of one worker; 1 s for a line of at most 32 KiB; 2,000 lines of one
    worker in 10 s. What goes past one is dropped, and that worker's record has a gap for good: a command it does not
    hold is then `not checkable`, never `not seen`. One worker's flood takes no place of another's.
  - **Any process of the same user can take every record its worth,** though not change one. Strangers take no
    place, but each is accepted and judged in turn, and while many wait the system may refuse a hook. So more than 600
    in a minute give every worker's record a gap. That fails to the safe side: oso then says less, and never that a
    command did not run.
  - **A text that may hold a secret is kept in oso's memory, and never given.** The hook judges the whole text before
    it cuts it, and oso judges what came again. Withheld whole are: a name such as `TOKEN` or `PASSWORD` given a value;
    `Authorization:` or `Bearer` with a value; an address with a password; the shape of a known key; a private key; a
    here-document; the name of a file that may hold secrets; and any text over 256 KiB. The answer has the entry with
    its end and `withheld: "may hold a secret"` in the text's place.
- Remote Control is off in every native session that neither the person's Claude Code settings
  nor the person connect
  ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), as amended,
  [ADR 0181](adr/0181-remote-control-of-native-sessions.md),
  [ADR 0189](adr/0189-remote-control-at-start-as-claude-codes-setting-says.md)): each other native
  start's, and each one-shot run's, `--settings` has `disableRemoteControl`, so the CLI refuses a
  request to connect it to claude.ai, whatever the project's settings say. Connected, the
  conversation is stored there, and messages and mode changes come from outside oso's window,
  past oso's rules on who makes them. A terminal's `claude`, the TUI a native session is handed to
  among them, follows the person's own settings. It is a setting of that one process: a `claude`
  the session runs reads its own, and it is no boundary against other processes of the same user.
  - Where the person's `remoteControlAtStartup` is `true` (in Claude Code's `settings.json`, or
    in a managed settings file, whose `false` comes first; a project's `false` turns it off),
    every native start connects, an agent's session and an orchestrator among them, with a row
    and the mark in place of a question. The configuration's thread reads the files, and the
    start thread again just before the line. What cannot be read is off. Whatever can write
    that file, a session's own tools among them, turns it on for later starts, as it does for
    the TUI. The person's command turns a session off, and it then stays off until they turn it
    on again.
  - The person's command connects one, by a question with a report of what is sent, whose `y`
    counts only with all of the report in a window and none of it under the question; leave for it
    is for one resume. Either leave is judged again under the trust of that start, or a space
    directory's gate, where the git remotes' addresses must hold no password and no user name
    but ssh's `git`; a space's own directory must be in no repository. The session is marked
    until its process ended. Whoever holds the account then drives it: its messages are no
    person's at oso, it answers the session's requests as said above, its session tools ask or go
    unasked as the configuration says, as a TUI session's do, and it may set a mode in which
    calls run unasked. What the session read stays on Anthropic's servers.
    `oso-restart` connects it again only where the session there, the directory, its repository
    and the trust are the same.
  - What the stream says of it is read strictly, and a process started blocked is off whatever it
    says: no line turns it on, makes a message the person's, or answers a card. Where a process
    may be connected, a mode no key here chose is shown and never carried to a later process, and
    a request to connect has a random id. The session's address is kept only of claude.ai's
    exact shape, never opened; neither it nor the session's id is logged.
  - The canary: in a process started blocked, an `initialize` that says it is available, or a
    `bridge_state` that says it connects, is said once, in a row and the log, and that
    process's messages and modes are then judged as a connected one's, which only takes away.
    Any process that writes to the stream can make it do so.
- The agents' session tools ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), step 6) act
  only for a session oso started, proven by its bridge, and only within its repository; any
  other connection may only read, within the selected window's project, or ask to move into a
  space. Starting a session asks the person each time, from the window only, after a quiet
  moment, and the process starts on
  the person's `y`, as the person's act; the question quotes and escapes every name in it, and
  `?` shows the whole brief. No tool types into a terminal, answers a session's dialog, passes a
  permission flag or reads Claude Code's token files; a guard test keeps the tools' files from
  the terminal and the process module.
  - A session's project is trusted as an open buffer of it has it now, its own terminal or
    transcript among them (ADR 0132; ADR 0165, "Transcripts count as open"); with none, a job
    runs under what the session started under while that holds, and nothing goes unasked.
  - A space's orchestrator's `session_resume` ([ADR 0153](adr/0153-agents-resume-sessions.md))
    takes only a stopped session of its space that is no orchestrator. It asks
    as a start does, or goes without asking under ADR 0135's rules, counted toward the limit
    while it runs. A conversation a live process runs is refused, and the agent never forks
    one. An archived session is brought back under the same rules, whoever archived it, as
    oso's record does not say; the echo area always says so, and one that does not start is
    archived again. With no buffer of its project open, it goes without asking only in a
    repository of the space, or a worktree the space holds, that oso trusts by path and
    identity and whose directory git confirms, as `session_start` has it looked at.
    One on opencode ([ADR 0341](adr/0341-agent-drivers-per-session.md), step 9.3) is taken only where the person lets the
    orchestrator use opencode, by `[sessions] agent_drivers`. It keeps the rules it has by who started it. Where those are
    opencode's own (`opencode_permissions = "own"`, for a session the person started), the call always asks, and the question
    says so. oso sends it nothing, so nothing runs in it until the person writes, or another agent that may.
  - A space's orchestrator's `space_add_repo`
    ([ADR 0161](adr/0161-an-orchestrator-adds-a-repository-to-its-space.md)) adds a
    repository's main checkout to its own space, under every check of `space-add-repo`, the
    path also naming it with no link or `..` on the way, and looked at again at the person's
    `y`. It asks as a start does, past no start limit (only the rate below and 16 members), and goes without asking only for a trusted
    repository oso knew before the call, by its identity; one oso does not trust always
    asks and joins restricted. A running orchestrator reads it once oso has typed and sent its own
    `/add-dir` there, or, run natively, resumed it with the repository, with no question, each
    judged again at each event until the session is idle and its input box empty
    ([ADR 0185](adr/0185-an-added-repository-is-given-to-the-orchestrator-without-asking.md)).
  - `session_rename` ([ADR 0155](adr/0155-renaming-sessions.md)) asks nothing, as it changes
    metadata only, and only the session tools' rate bounds how many it makes
    ([ADR 0178](adr/0178-a-rate-limit-on-the-session-tools.md)). An agent
    renames itself, the sessions it started and, as a current orchestrator, its space's
    sessions; never an orchestrator, whose name is the address its workers message. A rename
    takes no name another session, a space or an earlier orchestrator has, nor one another
    running session was started with or Claude Code's registry gives it, ASCII case aside.
    A registry name counts only from the entry of the session's own `claude`, and only a clean
    one.
  - `session_wake` ([ADR 0302](adr/0302-a-workers-turn-end-wakes-its-orchestrator.md)) asks
    nothing and counts toward the rate, as `session_rename` does. Only a space's current
    orchestrator calls it, and only on a worker of its own space, so a rule shapes only the wakes
    oso writes to the caller: more or fewer of its own turns, never more reach. It writes one of
    five fixed words to the worker's `wake` in the sessions record. A start's `wake` is taken
    only from a space's current orchestrator, else the whole start is refused before the person
    is asked. No agent turns wakes on or off: the person's `session-wakes-toggle` and
    `[sessions] wakes = false` do.
  - `session_message` ([ADR 0370](adr/0370-an-orchestrator-writes-to-a-worker-on-opencode.md)) asks nothing and counts
    toward the rate. With it one agent starts a turn of another's: the current orchestrator of a space writes to a worker of
    that space, and a session to one that it started, only where that runs on opencode, or where the sender does and the
    worker is a native one on Claude Code. **A message is words, never consent:**
    it answers no request, allows no tool and changes no setting, and the worker's tools ask as they did. oso's own line comes
    first, says that another agent wrote it, and no line of the sender's can pass for one of oso's. Who may write is judged at
    the call and again as the message goes. At most one waits for each worker, at most 16 KiB, after the person's own messages;
    the person sees it in the worker's queue and may drop it. Only its sender is told what became of it. The worker's model
    may still follow bad words in it, as it may follow those of `SendMessage`.
    To Claude Code it goes escaped as an agent's brief does, so that no `@` in it loads a file unasked. Into a terminal oso
    writes none. A sender on opencode is asked by its opencode each time.
    A message that waits passes through the state of `oso-restart`: the ids and the sender's words, which the new oso judges
    again. That state is as private as it is for the wakes.
  - `session_report` ([ADR 0352](adr/0352-a-workers-report-checked-by-oso.md)) asks nothing and counts toward the
    rate. Only a session that another session started calls it, and only for itself: it writes that session's report,
    at most 32 KiB, over the one before. **A report is information, never a permission:** nothing in oso acts on one.
    To a session that another started, and to no other, oso passes one permission rule in `--settings`,
    `mcp__oso__session_report`, so that Claude Code runs this tool with no question of its own. The only others of oso's
    are `device_ask` and `device_look`, on macOS and in every session ([ADR 0382](adr/0382-an-agent-asks-for-a-device.md)).
    In plan mode it asks all the same.
  - `session_report_read` only reads. A worker's report and the text of every command it ran go to the current
    orchestrator of its space and to the session that started it, and to nobody else; a worker reads its own report,
    without the commands. A session the person started is no worker, so its commands are given to no one. What a
    command printed is never kept, so never given. The number of a worker's last report, and whether it was read, are
    in `session_list` and `session_state` for every caller. The person reads the same in `*report: NAME*`, which is
    withheld from agents. A command that may hold a secret is given without its text; this
    is told by its look and misses some, so it keeps secrets from spreading by oso's hand and is no boundary. The
    worker's words and its commands stand in parts of their own, which the tool calls data and no instruction. A
    branch, a path and a directory in oso's own part are names the worker could have chosen.
  - **What of it is written to disk:** one file for each worker, `reports/ID.json` under oso's state directory, mode
    `0600` in a private directory, whole or not at all.
    - It holds the report as the worker wrote it; what git said as it was filed: commit, branch, at most 200 changed
      files with their counts of lines, and the id of the work tree; and for a worker in Claude Code's own interface
      the commands its hooks told, at most 512 of 2 KiB each, one that may hold a secret without its text. Never
      what a command printed, nor a file's contents.
    - To say after a restart how many files changed since, it also holds a list: the path, the mode and git's object
      id of each file that differed from the commit, at most 2,000. A file whose name says that it may hold secrets is
      not in it, only the number of such files. An object id is a hash of the contents: who can guess a file's whole
      contents can check the guess with it.
    - A file is at most 2 MiB: past that the list goes first, then the commands. At most 512 are kept: those read go
      first, the oldest before the others, then the oldest. It goes as its session is archived.
    - The user's other programs can change it. What is read passes a call's checks again, a link or a file of
      another user is neither read nor replaced, and nothing acts on it. The worker's own words are kept as they are,
      a secret it wrote into its report too.
  - `session_archive` ([ADR 0179](adr/0179-agents-archive-sessions.md)) archives a row in
    `session_rename`'s scope, never the caller, an orchestrator, current or earlier, a pinned or
    an archived session; the person's `A` brings it back, and no agent unarchives. A stopped
    session's archive asks nothing. One that runs is stopped first, as `k` stops it, only when
    its screen is settled and its own registry entry, matched to its process, says `idle`, read
    on a thread (one at a time per caller, answered within 5 s) and judged again on the UI
    thread before the stop, with the session's id and the caller's connection; `shell` (a
    background shell still runs) refuses it. The registry half is advisory against an agent of
    the same user, which could write that file, as it could signal the process itself; the
    screen half is oso's own. The stop asks unless the person's `agents_start_without_asking`
    allows it and the session is not shown in the selected window, with no trust asked, as it
    runs nothing, and no start limit, so only the rate bounds it; after a `y` the registry is
    read again, and a connection that goes meanwhile drops the stop, saying so. The stop is the
    watch's (`App::stop_quietly`), outside the tools' files, which the guard test keeps from
    terminals, as a removal's stop is. Its worktree, branch and images stay.
  - `space_new` ([ADR 0265](adr/0265-agents-make-spaces.md)) lets any hosted session make a
    space over a repository's main checkout and start its orchestrator. It is asked as
    `space_add_repo` is: unasked only under ADR 0135's rule and for a repository oso knew and
    trusts, looked at with `space_add_repo`'s path checks, and again at the person's `y`; an
    untrusted one joins restricted. The space is made behind the person, never entered, so it
    takes no keys. Its orchestrator's parent is the caller and its origin `Answered` or
    `Unasked`, so an unasked one asks for each of its own starts and counts toward the caller's
    `agents_start_limit`. The description reaches the orchestrator marked as the caller's words
    (`Stored::made_by`, the header's line); no naming `claude` runs over it. Each caller makes at
    most 2 spaces an hour and at most 4 open spaces are agents', bounding a loop's cost. Its
    `issue` ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md))
    is cleaned and at most 200 bytes, like the description the caller's words. oso never fetches
    an issue. The address `o` opens is built only for `github.com` or the host `GH_HOST` names,
    so an agent's issue cannot make the person's `o` load a site it picked. `#N` is read against
    the first repository's remote with `git` only in a trusted project.
  - `space_close` ([ADR 0219](adr/0219-agents-close-spaces.md)) lets any hosted session close
    any open space with no question, as `space-reopen` undoes it. Each running session of the
    space must be settled on screen and `idle` in its own registry entry, `session_archive`'s
    rule, read on `oso-session-idle` and judged again on the UI thread; a background shell, a
    draft in an input box, a starting or stopping session, or an unknown process keeps the
    space open. Every call counts toward the rate before the space is looked up, as a refusal
    names another space's session. The stops and the
    archive are `space-close`'s (`App::archive_space`, outside the tools' files). The caller's
    own space waits, in memory, for oso to see the caller at work after the call and then settled, at most 10 minutes
    and never past the channel's stop, then is checked again in full; a prompt injection's worst is stopping idle sessions the person resumes.
  - `space_pull_add` ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md))
    lets a space's current orchestrator add a pull request of a trusted repository of its own
    space to oso's record, with no question: one `gh pr view N --repo R`, through the tree's
    reader in oso's own empty directory, bounded as ADR 0243's reads, and one record write. At
    most 10 a session an hour, past the calls' own rate. The record keeps no title for agents:
    `space_status` gives a pull request's number, branch, state, base and `landed`, each
    escaped. The worst a prompt injection does is make the space wait on a pull request, which
    the person's `D` forgets; no tool forgets one.
  - `space_finish` ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md))
    lets any hosted session ask for an open space's finish. It does nothing the person's
    `space-finish` would not: the plan opens for the person, `Asks::Each`, and only the person
    marks a row or says `y`; `n`, `q`, killing the plan or leaving it refuses the call. The plan
    stays withheld from agents, as the person's is, and the reply says what was done. A finish of
    the caller's own space waits for its turn, at most 10 minutes, after the `y`. While the call
    waits, no other agent's question opens. The worst a prompt injection does is show the person
    a plan they refuse.
  - An agent's `worktree_remove` asks nothing once every check holds (the author's choice), and
    `worktree_list` runs git and `gh` without a question; both need a trusted project. A
    worktree whose branch check 5 finds not merged is removed only after the person's `y` to an
    `Agent:` question, asked every time whatever the configuration, that only the window answers
    and `session_answer` never reaches; the removal after it refuses a branch or tip other than
    the one asked about, and a session ready for review the question did not name. The question
    quotes the names in it and says what `y` does before them ([ADR
    0220](adr/0220-removing-an-unmerged-worktree-asks-the-person.md)).
  - The one exception, off by default: `[sessions] orchestrators_remove_worktrees_without_asking`,
    applied at oso's start only and never from a file a group can change, lets a space's
    orchestrator the person started remove a worktree its own open space holds with no
    question, landed or not, with uncommitted and untracked files too ([ADR
    0331](adr/0331-an-orchestrator-removes-its-spaces-worktrees-with-a-patch.md)). Every other
    caller asks as above; another space's session or a draft in the worktree still asks, and a
    busy session or an unsaved buffer still refuses. Before git runs, oso writes those files,
    never what git ignores, as one patch: built with git alone in an index and object directory
    of its own under the state directory (the repository's objects as the alternate; oso writes
    nothing to the repository, but a clean filter it configures, such as LFS's, runs as git adds
    the files and may write into it), at most 64 MiB, created new with mode `0600` in a private
    directory, `worktree-patches/REPOSITORY/WORKTREE-TIME.patch`, synced and its length read
    back. A file whose path matches the secret patterns, or a repository inside the worktree,
    refuses the removal, so no secret is copied there. Only after the patch is written does
    `git worktree remove --force` run, the one forced removal; a patch not written whole removes
    nothing, as check 2 refuses. The branch is kept, and oso never deletes a patch. The worst a
    prompt injection that reaches such an orchestrator does is remove its space's worktrees,
    whose commits stay on their branches and whose uncommitted files stay in patches; what git
    ignores goes, as with every removal.
  - **What oso sees of a worker's files** (ADR 0352, section 3) is read in the same way, only in a trusted project:
    a copy of the index and an object directory of oso's own under the state directory, gone when the read ends, with
    the repository's objects as the alternate. The repository gains no object, but a clean filter it configures runs
    here too. A file whose path matches the secret patterns is not added to that copy: it is counted, and its name
    is not told. Why something is not known is said in oso's words, never in git's. The paths and the branch's name
    that are told are names the worker could have chosen.
  - A listing's merge forecast of a branch not merged (`git merge-tree --write-tree`, ADR
    [0287](adr/0287-a-merge-forecast-for-worktrees.md)) writes no ref, index or work tree, and
    its objects go to a fresh directory under oso's state directory, with the repository's
    objects as its alternate, removed after each run: the repository gains no object. A
    repository whose configuration defines a merge driver is not forecast, as the driver is a
    command; `merge.renormalize` is off, so no filter runs. Only object ids oso resolved reach
    git. `worktree_list` gives at most 20 conflicted tracked files' paths, escaped, and never
    what git ignores.
  - An agent's `worktree_remove` of a worktree that holds a session of a space other than the
    caller's own (of any space or none, for a caller in no space) asks the person the same way, merged or not, naming each such session, its space and
    what `y` does to it (stopped and archived, archived, or only its directory gone); one that
    starts, works, needs input, is being stopped, runs a process oso does not know or whose
    terminal is scrolled back refuses, naming it. Text in the input box of any settled terminal
    session in the worktree, of the caller's space or another, asks the same way, the question
    quoting it as text only; that label is withheld from the agent channel's `state`, `?`'s
    buffer is withheld from agents, and the reply only counts the drafts. A faint placeholder,
    as Claude Code's suggested prompt, is no draft; a box changed since the question calls the
    removal off ([ADR 0248](adr/0248-a-draft-in-a-terminal-sessions-input-box-asks-on-removal.md)). A label the frame would cut is asked in a short form that counts
    the consequences, `?` showing it whole. Its `y` is judged again before the job and as the
    app clears the worktree, by the caller's space kept with the removal, not its connection: a
    session of another space the question did not name, or one that runs now though it was
    named stopped, calls the removal off. A prompt injection's worst is a question to the
    person; no space is closed ([ADR
    0221](adr/0221-removing-a-worktree-that-holds-another-spaces-session-asks-the-person.md)).
  - The person's `n` refuses the same call from a session for 60 s. It is kept by session, so a
    new connection does not reset it, and a branch's refusal by the name git resolved it to.
    No count of calls waits for the person ([ADR 0177](adr/0177-no-loop-guard-on-the-session-tools.md)),
    but a session makes at most 30 calls that ask or change in any 60 s, a sliding window kept
    by session; past that, each call is refused with how long to wait ([ADR 0178](adr/0178-a-rate-limit-on-the-session-tools.md)). Only a call
    the guard lets through counts, even one a later check or job refuses, so a failing removal's
    git and `gh` and a rename's probe of names run at most 30 times a minute per session.
    What else holds a runaway agent: the questions, one at a time; the refusals, which only a
    question's `n` records, so a tool that asks nothing is never refused; `agents_start_limit`
    where set, which caps the unasked sessions running at once, not those started over time;
    and the channel's 30 requests a second per connection, each session's bridge being one.
    A session that changes its target each time asks again after every `n`. With
    `agents_start_limit = "none"`, unasked starts have no limit but the rate. The rate is per
    session: sessions that run away together each get their own.
  - A tool's worktree jobs take the trust of the session's open project as it is at the call,
    and again at the person's `y`, so a project the person no longer trusts runs nothing.
  - `move_to_space` ([ADR 0151](adr/0151-moving-a-session-into-a-space.md)) is the one tool
    that acts for an outside connection, and it asks the person each time. The agent names only
    a space; the conversation, its directory and its process come from the registry entry of
    the bridge's parent, matched to when that parent started as the connection came. The
    question names that process as the system does, since any process of the person's can
    write an entry. Its repository must be trusted, at the call, at the `y` and again before
    the resume, and the question names it when the `y` adds it to the space.
    Nothing starts until the outside process has ended, and the start thread reads the registry
    again, so two processes never run one conversation. The moved session counts as started on
    the person's `y` (ADR 0135), which the question says. oso signals no process for it: the
    bridge of the session that moves sends `SIGTERM` to its own parent only, once oso saw its
    turn end after the reply, and only while that id is still its parent (a pidfd on Linux).
  - `draft_set` ([ADR 0127](adr/0127-source-control-and-github.md), step 6a) asks nothing: it
    writes only the commit message whose newest request, pasted by the person's `C-c C-d`,
    named its 32-bit id, from the session it was pasted into, in that worktree of a trusted
    project,
    within 15 minutes, once, at most 16 KiB cleaned as a paste is, and commits nothing. The
    requests oso pastes into a session are the person's, read before Enter; a fix request holds
    the failed run's output, which the log withholds from the channel, so only the person's
    paste gives it to the agent, and leaves out its lines shaped like a key or a token, saying
    how many. `app/vcs/draft.rs` is one of the tools' files the guard test keeps from
    terminals, and none of them may call `send_to_session`.
- Worktree sessions run git and `gh` only for a trusted project whose main repository is
  trusted too, on `oso-sessions-git` (a removal's `git worktree remove` on
  `oso-sessions-remove`), through `oso-platform::process`
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), step 4).
  - Each job checks the project's trust when it runs, and a worktree being made between its
    steps: a project no longer trusted, or whose root is no longer the directory that was
    trusted, runs no git.
  - Every git run has no hook and no file system monitor of the repository's, as a review's
    has, `git worktree add` included. It is killed after 10 s, except a landed judgment's fetch
    and a
    removal's `git worktree remove`: it runs only after every check held, has no time limit,
    and only the person's `worktree-remove-stop` stops it, after a warning, as a kill leaves
    the worktree half removed. Neither an agent nor revoking the project's trust ends it. It
    runs in a session of its own with no controlling terminal, so what it starts cannot wait
    on the terminal oso was started from.
  - A landed judgment (ADR 0275) fetches a trusted repository's main lines and landing
    branches only, each by a refspec oso builds from a plain branch name into its own
    `refs/remotes/R/B`, with the review fetch's git (`Git::for_fetch`: the empty hooks
    directory, the proxies, the SSH agent, no controlling terminal, `GIT_TERMINAL_PROMPT=0`),
    no tags, submodules, `FETCH_HEAD`, gc or commit graph, and stopped after 30 s. It never
    prunes and never writes a local branch. It runs for the person's `*Worktrees*`, and their
    read of a space's pull requests (`*Spaces*` and `*pulls*`), at most once
    a minute, and for an agent's `worktree_list` or a removal of work not yet landed at most once
    in five minutes per repository, never on a timer. What it reaches is what the repository's
    own config names for its remote (a credential helper, `core.sshCommand`), as the person's
    own `git fetch` there does; only a trusted repository is fetched. A failure shows git's own
    last line, never a `remote:` one. The landing branches come only from the person's
    `config.toml`, never from a repository or an agent.
    While it runs, its worktree is held: a second removal of it, its checks and a session
    started in it are refused, and at most 4 removals run at once.
  - A linked worktree is run in only once its claim and the main repository's record of it
    hold, with `GIT_DIR` and `GIT_WORK_TREE` given.
  - `gh` runs in an empty private directory and names the repository with `--repo`, so it runs
    no git in the repository. It is asked only about `github.com` or the host `GH_HOST` names,
    and gets only that host's tokens.
  - `.claude/worktrees` and every copy `.worktreeinclude` makes are created without following a
    link, and the copies are capped, so a repository cannot write outside itself. The
    worktree's place is checked again after git made it, before anything is copied. A source
    file with more than one name is not copied.
  - A removal never passes `--force` and never deletes a branch. The person's `y` runs every
    check again in the job that removes it, and git itself refuses a worktree that changed
    after that. The checks guard against losing work by mistake; they are no boundary against
    an agent that can write the repository's `.git`.
  - `*Brief*` is withheld from the agent channel, as `*Session explain*` is.
- Moving a worktree to another space ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md),
  step 9; `M`, `worktree-move-to`) is the person's alone, with no tool, and changes records
  only: the space that holds the worktree, its sessions' space and its pull requests'. It is
  refused while a session in the worktree runs, as that one was given the old space's
  directories. A moved session's link to the old space's orchestrator is dropped, so that the
  old orchestrator no longer reaches it as its child; its resume leaves out the directories it
  read as that orchestrator's worker. A space given the worktree's repository by the move must
  trust it first.
- Deleting a closed space ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md),
  steps 8a and 8b) is the person's alone (`space-delete`, `D`, `spaces-delete-closed`, which
  never takes a permanent space; no tool), and its plan,
  `*delete: spaces*`, is withheld from the agent channel. It is refused for an open space, one
  whose record holds a worktree, and one with a session not archived or still open. It deletes
  no file of the space's: on a thread apart, the directory is checked as a start checks it (the
  one oso made, by its identity, private and the person's own, under a root others cannot
  change) and moved by one rename, which follows no link and replaces nothing, into `.deleted`
  beside it, made `0700` or refused when it is looser or not the person's. One missing is only
  forgotten; one replaced is never moved. The space's instructions are copied whole, `0600`,
  into a new `instructions.md` there, never over a file, and only then is oso's own file
  removed; a copy that fails keeps it. Only once the move is done are the space's record, its
  pull requests and its archived sessions' records forgotten. oso never removes anything in
  `.deleted`. The record keeps the deleted space's id and slug, so a new space never takes the
  slug, whose path Claude Code keys its memory and transcripts by, and another instance's write
  does not bring the space back.
- `claude` hosts a Claude Code session in a terminal
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)). Its command line is built from parts oso
  controls, never from text an agent gave, and passes no permission option, so a session starts
  in the mode the person's own settings give it; only a native session's later process is
  given `--permission-mode`, the mode it was in or the person switched it to (ADR 0165,
  part 3b), and `--model` and `--effort`, the ones the person chose with `/model` and
  `/effort` (part 3c); and so is the TUI a native session is handed to (`session-switch-mode`,
  part 4d-1), with what the native session held, on its resume alone, never on a new or
  forked terminal's line. Through the login shell, its arguments are
  positional parameters of a fixed script, never script text, and `claude` is found on the
  shell's `PATH` as in any terminal the person opens, outside the session's directory and its
  project, unless `[sessions] claude` names it by absolute path. `[sessions] env` cannot pass `PATH` or the loader's variables.
  `opencode` ([ADR 0341](adr/0341-agent-drivers-per-session.md)) is found by the same rules, with
  `[sessions] opencode`; its settings are the person's, never a project's.
  What an agent's start runs on is the agent's own driver, or one of `[sessions] agent_drivers`, read at
  oso's start only and never from a file other users in a group can change. An agent's start on opencode
  runs only in a trusted project that is open.
  `opencode_permissions = "own"`, which lets opencode's own configuration decide what asks, applies
  from oso's next start only, never from a file a group can change, and an agent's restart
  question names it. It never counts for a session an agent started, also on the person's `y`: oso's
  rules hold there, at each resume too, by the session's record. That record is no boundary, as below for
  opencode's own tools. Starting,
  resuming, forking and `session-switch-mode` are `Person`. oso's start brings sessions back
  stopped, and runs nothing.
  - `session-switch-mode` keeps one writer of a conversation (ADR 0165, part 4d-1): the CLI lets
    two processes write one, so the TUI starts only once the stream said the native process
    ended and it was reaped (a stream whose end came with no reap, as when its reader failed,
    has its group killed then, and the switch is given up), its start the resume's registry
    look; a stop asked or made (the person's, a space's close, a worktree's removal), an exit or a
    restart asked meanwhile gives it up too. The TUI is not
    gated by oso's project trust, as no TUI session is: Claude Code asks its own question.
    Back from the TUI (part 4d-2), the native resume is gated as any native resume. A session
    keeps its TUI's `claude`'s process id and start time, read just after the spawn, until its
    end is seen reaped; every native resume of it waits first on its start thread, at most
    10 s, until no process with that id started when it did, as a TUI that ignores `SIGHUP`
    outlives its terminal's 2 s wait for its child, and a kill stops the session before the
    hang-up; else it is refused, and the record still says `tui`. A running TUI whose process
    id is not known does not switch.
  - A resume reads Claude Code's registry first, and refuses while a live process has that id,
    offering a fork. The registry is read on a thread, `<digits>.json` names only, bounded,
    without following links and only the reading user's; oso never reads the `*.key` files.
  - `session-adopt` (`Person`) lists Claude Code's transcripts, `<uuid>.jsonl` names only, on a
    thread, bounded, without following links and only the reading user's with one name. Of each
    it reads only the id, the change time, a name from lines that start as title lines, and the
    top-level `cwd`, found by a scanner that never decodes another value. It never reads what
    was said. A directory from either file is taken only absolute, with no `.` or `..` part.
    Names and directories are escaped before they are shown. Each candidate's text stands for
    one conversation, looked up in the list its prompt showed. The resume is a resume, refused
    while the registry says the conversation runs.
  - The float `claude` opens (ADR 0333) reads the names of the sessions oso hosts in its
    directory, on a short thread, `oso-session-titles`, at most 64 an ask: only
    `<projects>/<slug>/<id>.jsonl`, the slug made from the session's directory as given, then as
    it resolves, no other project directory looked in, and with `session-adopt`'s reader and
    bounds (a regular file of the reading user's with one name, not a link, at most its first
    64 KiB and last 128 KiB, a name only from lines that start as title lines). It reads no
    directory and never what was said; a name is escaped before it is shown, and is kept in
    memory only, with the file's length and change time, so an unchanged file is not read
    again. Nothing is written and no process is started.
  - A session's `oso mcp` names its session, and is let in without the question only if its
    parent is the `claude` oso started and has not reaped, it runs oso's own program or is the
    process its slot is bound to (below), and no other connection holds that session. Such a bridge is outside the channel's cap of 2, one a
    session, and keeps every rate limit. A driver other than Claude's may state that its bridge
    stands one process deeper
    ([ADR 0341](adr/0341-agent-drivers-per-session.md), section 7); then its parent's parent,
    and only that, must be the process oso started, and the process between must be named with
    its start and still be its parent. No driver states it yet. A claim that fails this asks as
    any connection does.
  - Each of a session's bridge slots, on the channel and on the sessions' socket, is bound to
    the process that first held it, by its id and when it started, until that session's
    `claude` ends or another starts, and a restart carries a terminal session's channel
    binding with it ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), "A
    bridge slot is kept for its first process, as amended"). The same bridge connects again
    after a dropped connection; another process is not let in unasked, and the person is
    told. Where the system does not say when a process started, as on Windows, no process
    holds a slot again. The cost: an MCP server that Claude Code itself starts again, as on a
    reconnect or after it crashed, is a new process, so it asks as any connection, has no
    session tools and asks no permission until the session is resumed.
  - A dist's update moves the build before aside at `oso-restart`
    ([ADR 0212](adr/0212-a-dist-updates-itself.md)), so a bridge started before it no longer
    runs oso's own program by its path. The process a slot is bound to is let in without that
    check, by its id and its start, both said and the same: an instance of oso proved that it
    ran oso's own program as it first held the slot. Any other process must run oso's own
    program. A claim refused only by that check is told to the person, who is asked to say n
    ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), "A bridge slot is kept for its first
    process, as amended", 2026-12-14).
  - A session's bridge takes its slots as MCP's `initialize` comes (a native session's
    sessions' socket first, then the channel). That early connection is refused at once if
    it is not let in unasked, never asked about. When oso restarts, or the agent cancels a call,
    the bridge makes its connection to the channel again by itself, as early and by the same
    proof, for a minute at most
    ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), "A bridge connects again by itself").
    After an end of oso's making it connects only to an instance that a follows record says took
    over, so a channel the person stopped stays stopped, and no bridge can turn one on. An early
    connection let in so counts apart from the 60 a minute, up to 60 more; one that is refused
    counts as any. While the channel slot is held, a claim of the very process the slot is bound
    to, its id and its start both known and the same, is refused with nothing told to the person:
    it is that bridge connecting again before oso saw its last connection end. Any other claim is
    told as before. A native session's channel slot is held only
    by the process its permission slot is bound to; where the system says no start, by the
    process with that id while its connection there is open.
- A hosted session's state comes from rules over its screen, which a model wrote: untrusted
  text ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)). No state authorises anything, and
  needs input is set only by a rule that knows a dialog; an unknown prompt is idle. The rules
  are oso's, compiled in, and the person's `agent-rules/claude.toml` beside `config.toml`, read
  with its checks and refused when other users, a group included, can change it; never a
  project's, never fetched. They use the `regex` crate only, each pattern with a 128 KiB size
  limit, at most 256 patterns and 128 rules a file, and the screen is cut to 40 rows of 1 KiB,
  so judging one is linear in at most some 41 KiB.
  - A look gets 5 ms, checked between patterns, not inside one: past it the state holds and
    the screen is looked at again later, less and less often.
  - A local rule that is the slowest of 3 late looks in a row is not used until the rules
    reload, and `*Messages*` names it. A bundled rule is never dropped.
  - So a crafted local file can still delay the sessions worker, and its sessions' states, by
    one pattern's run per look, and it costs memory when it loads. The file is the person's
    own, and nothing else waits on that thread.
- Sending to a hosted session (`session-send`, `session-mention`,
  [ADR 0121](adr/0121-agent-sessions-and-spaces.md) step 5) is the person's typing, `Person`:
  the agent channel never writes to a terminal. It goes through one path, which pastes as a
  bracketed paste, cleaned as any paste is, and never sends Enter; a native session's goes
  into its composer at point, unsent ([ADR 0165](adr/0165-native-claude-sessions-the-route.md),
  step 2f).
  - What it pastes is text oso composed from what others wrote, so it is escaped first, as is
    an agent's brief: a leading `/` gets a space, as Claude Code runs a message that starts
    with `/` as a command, and an `@` at the start or after whitespace (U+FEFF included) gets a
    `\`, as Claude Code puts a file an `@PATH` names in the context there, wherever the file is
    (ADR 0121, "Composed text, as amended" and "An agent's brief, as amended"). It is escaped
    once, as the paste will read it: a control character the paste drops, or an invisible one,
    is looked through, and a leading `!` or `#`, a mode of the TUI's input box, gets the space
    too. A worktree session's header and hand-off facts, and `session-mention`'s `@NAME`, are
    such text. An agent's brief for a session on opencode is not escaped, as opencode would show the
    escape as text: it always starts with oso's own words, so it is no command there
    ([ADR 0341](adr/0341-agent-drivers-per-session.md), step 9.2).
    Text put into a draft, a kept image's reference included, also leaves no `@` of the draft at
    the start of a word; the brief oso composes for an orchestrator's successor, of names agents
    choose, is escaped too. An image kept after the person left the session goes in without
    taking the selected window, and a composer a yank turned secret takes nothing. A kept image's `@PATH` is oso's own and
    goes as it is, as does what the person types. So does the `/add-dir PATH` oso types into
    its orchestrator's terminal and submits (ADR 0185), only while the box holds it alone, oso's own command, which only `Command::add_dir` makes, from
    a recorded repository the person trusts, while its path is absolute, in UTF-8 and one
    plain line, with no blank but a space, none at its end and no `@` after one, the command
    within 512 bytes; a native session is never given it (ADR 0165, part 2f, amended
    2026-11-23). Only `claude -p`'s reading was measured;
    the TUI's is taken to be the same.
  - A wake ([ADR 0302](adr/0302-a-workers-turn-end-wakes-its-orchestrator.md)) is oso's own
    note to a space's orchestrator that its workers' turns ended, which `sessions::wake` alone
    makes: cleaned session names, states from a fixed list, times, costs and the number oso gave a
    worker's report ([ADR 0352](adr/0352-a-workers-report-checked-by-oso.md)), never a word a
    worker wrote, as the model reads it as a user message. A worker's words still come only as
    the CLI's framed `SendMessage`, and no transcript text reaches an agent. It goes only while
    the orchestrator is idle, after the person's queued messages and requests; into a terminal
    orchestrator it is typed under all of the `/add-dir` path's conditions above, as one line,
    a `Line` that only `Notice::line` makes, and submitted only while the box holds it alone.
    The ends that wait cross `oso-restart` as values in the restart's state, with no version
    bump, as they guard nothing: an older build drops them. At most 1 a minute and 20 an hour per orchestrator; `[sessions] wakes = false` in the
    person's `config.toml`, never a record agents can write, turns every wake off. A woken turn
    has no more reach than a turn a peer's message starts.
  - Steering ([ADR 0303](adr/0303-steering-a-running-turn.md)): only the person's own text
    from the composer, which is withheld from agents, is written while a native turn runs, and
    Claude reads it after the current tool calls. No tool steers; an orchestrator's
    `SendMessage` already reaches a running turn, framed by the CLI. On opencode a message that its
    turn left unread is read by an empty prompt of oso's
    ([ADR 0341](adr/0341-agent-drivers-per-session.md), step 8.4): it holds no text, goes once for
    each message of the person's, and each call it leads to is judged as any other.
  - A call's questions in one float ([ADR 0310](adr/0310-all-of-a-calls-questions-in-one-float.md),
    accepted, not yet built; until it is, the questions rule above holds): `C-c C-j` alone opens
    it, a buffer withheld from agents that `screen` names but does not show. Picks, by `RET`,
    `SPC` or a digit, send nothing and are not gated. One send carries every answer, under the
    questions' whole gate (above). In a call of one
    single-choice question the pick is the send, and that key is itself gated: a pick within the
    gate, a macro's or a held key's repeat picks and sends nothing. A digit picks nothing before
    a presented frame showed the float.
  - A native session's prompt suggestion is Claude's text, which a file Claude read can
    steer: `C-c C-s` or `M-n` puts it into the composer escaped as composed text, unsent, so a
    suggested `/command` or `@PATH` runs only if the person takes the escape out; after a draft
    it goes with a space between, so that it joins no `/` or `@` of the draft's, and never after
    a command. It shows in the empty composer's placeholder, never without oso's words and key
    after it, so that it cannot pass for oso's hint, and is in no buffer. One holding a line
    break, a control, bidi or invisible character, or a variation selector that draws as
    nothing, is dropped, so that what goes in is one line
    that shows as it is in the composer, scrolled into view; a composer a yank turned secret takes none. The recap of a turn that ended unseen quotes the transcript, so it reaches only
    the echo area, marked `NAME (last reply): …` so that it cannot pass for oso's own message,
    unlogged and left out of what the control socket and the agent channel
    read ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), part 3f).
  - A session that is not running, not judged since it started, asking for input or held by a
    full-screen view is refused, as a paste into a dialog could choose an option. The check
    reads the last verdict, which can be some 100 to 200 ms old when the paste lands, and waits
    for a look judged in time while looks run out of time; a dialog
    that opens in that window receives the paste, which still carries no Enter.
  - A buffer that may hold secrets sends its path and lines only, never its text, and the echo
    area says so. A note goes as typed or yanked. A send is at most 256 KiB.
  - Following a message selects the sender's terminal, so it is `Person` too. Names that other
    programs give in Claude Code's registry are offered for a mention only without spaces,
    control or invisible characters.
  - A message's sender is read from a line of the screen, which any program in the terminal
    can print. It only sets the row's note and the session `session-follow-message` shows, and
    authorises nothing.
  - A language server's diagnostics go as its text, which a dependency's author may write to
    steer the agent ([ADR 0138](adr/0138-language-servers.md), step 11): every control, bidi or
    invisible character in it is written as `\u{…}`. `session-send-diagnostics` sends each
    one's first line; `session-fix-error` puts the whole message, at most 2 KiB, in a fence of
    its own under a line saying a language server wrote it, so that it cannot pass as the lines
    or the ask that follow. Neither sends anything of a buffer that may hold secrets.
  - `@cursor`, `@region` and `@diagnostics` in a native session's composer send code of the buffer
    used last in this space's windows ([ADR 0373](adr/0373-references-in-a-composers-message.md)).
    The message goes only once the person was told what goes: a name taken from the list, or shown by
    a send that stopped, that stands for what the row last said. A buffer that may hold secrets gives
    its place alone, and none of its diagnostics. Places, code and messages are escaped as above, and
    what is sent holds no name that a second pass would read.
  - The same list puts a project's file in as `@PATH`, and Claude Code reads that file into the
    message: never one whose name says that it may hold secrets, nor one open in a buffer that
    withholds its text: these go in as their paths alone, unread and unshown, and one that comes to
    withhold it stops the send. No link is listed, as it could lead to one. A path alone is written
    so that it attaches no file and runs no command. The row says which files are read, with their
    sizes. Claude Code reads a file as it is then: a secret saved in it by another program goes too,
    as does one saved in it before its buffer was closed, which oso no longer knows of. An `@PATH`
    typed by hand, or brought back in a message, goes as typed.
  - **`@stack` and `@variables` send what the debugger's window shows** of the program that stands in that file's project
    ([ADR 0371](adr/0371-a-debugger.md)). **A value can be a secret, oso cannot tell, and what goes reaches the model's maker.**
    - It goes only by a name in the person's own message, under the rule above. The person is told the place, how many values go
      and the outer ones' names, never a value. If the program went on or a value changed since, the send stops.
    - An expression that the person typed does not go, nor its value: only what they looked at by its name or by a selection in a file.
    - Only what is open in the window goes: at most 100 values and 100 calls, 200 characters of each name and value. Calls outside the
      project are counted. Nothing goes while the program runs or a value is asked for.
    - Names and values are the program's, which can hold text written to steer the agent. They go in a fence, with control, bidi and
      invisible characters written as `\u{…}`, under a line that says where they are from.
    - What a send that stopped says of them is withheld from agents and is in no log. Once sent, they are part of the conversation: the
      agent's own program keeps them in its transcript, and a message that waits is kept over a restart as any other.
- A draft in a native session's composer that begins with `!` is a shell command
  ([ADR 0374](adr/0374-a-shell-command-from-the-composer.md)), run as `M-!`'s are, by the person's shell and with none of the
  agent's permissions.
  - The text alone never runs at one press: the person's own key must have put the `!` there, which the dispatcher marks as
    it is typed. A paste, a dictation, an undo, a macro, a past message, a restart's draft or text of oso's own leaves no mark. Its
    first press says what would run and where, and only a next one, with the draft unchanged, runs it. The history's file is
    one of these, as any process of the person's can write to it.
  - A held key's repeat and a macro's play are no such press. A command that the composer does not show whole, or that holds
    a control, bidirectional or invisible character, is told first too, however it was typed.
  - oso puts none of its own text into a `!` draft, nor any that would make a draft one (`composer/composed.rs`).
  - Only the composer's send looks for a `!`. An agent cannot change a composer, and a brief, a wake, another session's
    message, a review's question and a queued message go by other paths, as text.
  - The command and its output are withheld from agents, in the conversation, in its buffer and in the echo area. The
    buffer is named after the session, as a refused restart tells an agent that name. A command that looks like it holds a secret is not
    written to the history's file. While it runs, any program of the person's can read it among the processes.
  - Its output goes to the session once it ended, with the person's next message, once the composer's row or a send that stopped
    named it (`composer/outputs.rs`). One that may hold a secret, by the command or by what would go, waits for the person's `+`. The
    check misses secrets under a plain name, and is no boundary.
  - A program may write words meant to steer the model. Its output stands in a fence longer than any run of backticks in it, after a line
    of oso's that says whose words they are, with the characters that do not show spelled out and each `@` escaped as above. oso's
    words on it stand outside every fence (`send/output.rs`). This lowers the risk, and does not remove it.
  - Over `oso-restart` an output that goes with the next message is in the restart's state, with its command, which goes only over the
    restart's pair or the dev socket, never to a file, the log or the agent channel (`carry/native_outputs.rs`). One that may hold a
    secret and that the person did not let go is not in it; its number is.
- **A run of a project's build or tests goes to a session only by the person's hand** (`run-send`,
  [ADR 0361](adr/0361-running-builds-and-tests.md), step 12). The command is `Person`, as is the one that reads which session, and the agent
  channel has no tool for a run: `*run: NAME*` and `*tests: NAME*` stay withheld from agents, and none learns that a run was handed to another.
  - It sends nothing. The run stands in the conversation of the native session that the person picked, and goes with their next message under the rules
    for a `!` command's output above: named in the composer's row first, held for their `+` if it may hold a secret, in a fence under a line of
    oso's that says whose words they are, and over `oso-restart` as such an output. A session in a terminal is refused, as nothing could wait there.
  - How its tests did and those that failed go, or the errors of one that failed, each with its place and what the run said of it; all that it
    wrote where there is neither, or by a prefix argument. **A test's message can print any value,** and the check misses secrets under a plain name.
  - A run whose command a secret was yanked into never goes, nor what it wrote. Nor does one that goes on.
  - The session may be of another project: the person picks it. The message then names the directory that the run was in.
- The agent channel's `diagnostics` (ADR 0138, step 11) gives the servers' text to the agent
  escaped as above, the messages, sources and codes and the paths a server names alike, at most
  500 entries and 40 KiB, made off the UI thread. It refuses a buffer that may hold secrets or
  that only the person reads, as `text` does, and leaves such buffers, those an agent's open
  still waits on, and the servers' reports of their files out of a project's. A file no buffer
  holds is judged off the UI thread by where its path really leads, links and all, as the
  loader judges a buffer's, so that a project's `conf.ts` linked to a credentials file gives
  nothing. `state`'s counts follow the same check.
- The agent channel's `outline` ([ADR 0350](adr/0350-code-outlines-and-symbol-places-for-agents.md))
  reads a source file from disk for the agent without opening it in a buffer, so the person does
  not see it: only the names of its definitions and their lines are given, never its text.
  - Only a file in a project, trusted or not, with one name, of at most 2 MiB. Nothing of the
    project runs.
  - It is judged once open, on the file opened, by its name and every place its links lead
    through, as the loader judges a buffer's. One that may hold secrets, one a buffer that may
    hold secrets or that only the person reads holds, by path or by device and inode, and
    oso's own lists of what the person allowed (sites, extensions) give nothing.
  - The names are the file's text, so they are escaped as a server's text is and stay on one
    line. `*Agent*` says how a call ended, never the path or a name.
  - The agent program's own rules on which files it may read do not reach this tool, as they do
    not reach `text` or `diagnostics`; the limits above are oso's own.
- `state`'s `list` (ADR 0138, step 15) gives the agent the list of a server's places or of a
  project's diagnostics that the person has open, as a frame shows it: the rows shown and the
  preview's rows as drawn, at most the float's rows and 256 bytes a row. It gives nothing while
  a buffer that may hold secrets is shown, and never the person's input itself, though the rows
  shown follow it. A row of a file whose name may hold secrets, or of a buffer the channel may
  not read or is still opening, gives its path and line only, and the preview of one is
  withheld; the rows' paths and texts are escaped as a server's text is. The preview's rows are
  what the person sees, as `text` gives a buffer's rows; a file outside the project shows as the
  person sees it, as the reader withholds those that may hold secrets. `M-g d` leaves out a file
  whose path really leads to one that may hold secrets, judged off the UI thread as the
  `diagnostics` tool judges one. The agent still opens no such list itself.
- `*Session explain*` shows
  screen text and is withheld from the agent channel, which can neither read it nor switch to
  it; what the channel's commands say or kill while it is shown stays out of its reach.
  `session-explain-file`, which reads a file, is `Person`.

- A window docked under a session's transcript, as the composer is
  ([ADR 0170](adr/0170-docked-windows-under-a-sessions-transcript.md)), is the person's: an
  agent's move into one is undone, its `Change` commands are refused while one is selected, and
  one whose buffer is withheld from agents is not listed in the channel's state, where its host
  gives its whole rect so that the composer's height says nothing of what was typed. A docked
  window's buffer changes only by its host's dock, never by a command that shows a buffer.
- A session's footer (ADR 0165, "The footer, as built") says the permission mode in oso's own words,
  and only what the running process said. The stream is not authenticated, as before: a line can make
  it say another mode until the CLI says one again. Of the stream's text it shows a model's name and
  an unknown mode's, ASCII and cut, dim or behind oso's `⚠ mode`. No agent reads it.
- **An agent can call the person** ([ADR 0393](adr/0393-a-session-tells-the-person.md)): `tell_person` puts a sign in the header, a line, and a block in its conversation.
  - oso cannot tell whether the person asked for it, so a text that steers an agent can make it call. At worst it shows one line of at most 120 cells of the attacker's words, at most 6 times an
    hour a session and once a minute. The words come after the session's name in quotes they cannot close, or under a title of oso's in that session's own conversation. Control, bidi and invisible characters are escaped. oso opens nothing from the
    echo area or a toast, and the block is no row of the conversation, so `RET` on an address in it opens nothing. The only key offered shows the conversation.
  - Only a native session's own bridge may call it, and only of a session that the person started or wrote to. Any other connection is refused, as is a worker whose starter is an agent.
    What others write to a worker never counts as the person's, also once it is read back from the transcript: a brief, oso's wake, another agent's message.
  - It runs with no question: the session's own settings allow that one tool by its whole name, and no pattern or server. It answers nothing, allows nothing and starts nothing.
  - oso itself tells, in its own words, that such a session's process ended with background work running. An agent can bring that about by ending its own process, once for each start, and a start is the person's or asks them.
  - Its words are in neither the log nor `*Messages*`, and the line is withheld from the dev socket and from agents. They stand in the session's own transcript, as its replies do, and an unseen notice goes
    to the next oso in a restart's state. A picture that an agent takes of oso's window can show them.
- The sound for what waits ([ADR 0358](adr/0358-a-sound-for-what-waits.md)), off unless the person sets it, plays on macOS from bytes
  oso computes: no file is read, and no setting names one. Before it plays, oso asks the system two things: whether the main
  display sleeps, and **how many seconds ago the last input on the computer was**. That is a number of seconds and nothing else: never which key
  or button, which device, where on the screen or in which app. oso posts, taps and listens to no event for it, and asks for no
  permission. It asks only as a sound is due, at most once in 10 s and only while something waits. The number becomes
  a yes or a no on the thread that asked; it is not kept, not logged, and in no state an agent or the dev socket reads.
  An agent cannot start, set or silence the sound: `notify-quiet` and `notify-try` are `Person`, and oso
  sounds at most once in 10 s for all that waits, of which an agent's own questions bring a sound forward at most once in 30 s.

### Denial of service (T8)

- Files load in the background, and the UI stays responsive on huge files and
  long lines. Only regular files are opened, so a pipe or a device cannot
  block or feed the loader forever. Opening never blocks on a special file: the
  loader opens without waiting and checks the open file
  ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
  Directories for `C-x C-f` are listed on worker threads, at most 4, bounded to
  100,000 names each, and no listed file is opened. A file of 2 GiB or more asks
  before it is read, as running out of memory aborts with no emergency save. Rendering shapes only the visible
  columns of a row, and rasterizes a bounded number of new glyphs per frame
  ([ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)).
- Parsing runs in the background with cancellation and timeouts. Tree-sitter parses no file over
  12 MiB, or over 2 MiB in Markdown and in a review's or a git status's text (ADR 0111, as
  amended 2026-12-18); oso's own reader of CSV, which makes no tree, takes up to 64 MiB, and only what windows
  show is painted ([ADR 0384](adr/0384-csv-and-tsv-as-a-table.md)). The worker stops highlighting a buffer whose first parse passes 5 s of the worker thread's CPU
  time or a later one 1 s, or whose highlighting takes 2 s of it (ADR 0111, as built; ADR 0172).
  The time is the thread's, at most the wall clock's: on a loaded machine the wall time crafted
  text takes to fail grows with the load. A buffer that may hold secrets, including one
  not judged yet, gets no job, and one that turns secret is dropped from the worker after the
  event that made it so: what waited for it never runs. A `.env` file's rows in view have colours all the same, made as they are
  drawn by a function over one line, and kept nowhere ([ADR 0385](adr/0385-names-of-files-that-may-hold-secrets.md)). The worker's
  queries are oso's own, compiled in, with a match limit; nothing is loaded at run time
  ([ADR 0111](adr/0111-tree-sitter-highlighting.md)).
- Opening a review parses text the person never opened: both sides of each changed file, the
  old one from git's history, as documents no buffer owns, which an agent's changes can reach
  with no other step. They go through the same worker, limits, stacks and caught panics as
  buffers, at most 8 a review at once, and only for a file every name of which is judged
  ordinary (`Entry::verdict`, the review's own check before it reads, with
  `Buffer::judge_name`); the scheduler refuses any other verdict. An abort in a grammar's C
  code is not caught, as for a buffer
  ([ADR 0122](adr/0122-agent-review.md), step 9).

### Untrusted parsers (T10)

- Image and PDF support (M4 and later) will use pure-Rust decoders, or isolate
  parsing in a separate process. How the terminal's Kitty images are decoded is ADR 0120's step 12
  ([ADR 0120](adr/0120-the-terminal.md)).
- The terminal engine, libghostty-vt, parses untrusted output in `oso-term`'s FFI: memory-unsafe
  Zig and C++ in oso's process, the second exception after the grammars. It is pinned to a signed
  release with one checked-in patch, so that row copies never abort (step 3 as built), built
  offline, and fuzzed through `oso-term`'s target at each change to its lock (`just fuzz-term`,
  an hour each built ReleaseFast and ReleaseSafe, on the Mac mini, and on Linux; a short run in
  `just test`); a crash in it ends
  oso with no emergency save, as one in a grammar does. Its Kitty images are decoded by Wuffs inside
  it, not by a pure-Rust decoder, unless ADR 0120's step 12 builds it without them
  ([ADR 0120](adr/0120-the-terminal.md), step 1 as built).
- Tree-sitter's grammars are the exception: generated and hand-written C that runs in the oso
  process on untrusted files ([ADR 0012](adr/0012-tree-sitter.md)). They are few, pinned to exact
  versions, with each `build.rs` and scanner read before a bump, and never run on a buffer that
  may hold secrets. Nine of them, tree-sitter-yaml, tree-sitter-ruby, tree-sitter-bash,
  tree-sitter-lua, tree-sitter-dart, tree-sitter-swift, tree-sitter-python, tree-sitter-make and tree-sitter-c-sharp, are built from oso's copies in `patches/`: the first two
  and Python's bound what their scanners serialize, Bash's checks a character class with a call that takes any
  code point, and Lua's, Dart's, Swift's and Python's no longer search to the text's or the line's
  end from every place, which made crafted text cost the square of its length; Swift's no longer reads past
  the end of a string constant when the text ends in `#if` or `#endif`; Make's is upstream's later
  grammar, which no release holds; C#'s reads ahead 512 characters at most. In tree-sitter-containerfile
  and codebook-tree-sitter-just, built as published, a crafted text can still cost the square of its
  length: the parse limits stop it, and the file stays plain
  ([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md),
  [ADR 0343](adr/0343-dart-and-flutter.md), [ADR 0346](adr/0346-swift.md),
  [ADR 0347](adr/0347-python.md),
  [ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md), [ADR 0390](adr/0390-csharp.md)). Every file of a copy
  is hashed in a list a guard test checks, the directory needs approval as dependencies do,
  and `cargo audit` does not look a patched crate up, so RustSec is checked for them by hand
  ([ADR 0157](adr/0157-highlighting-html-css-json-and-yaml.md),
  [ADR 0192](adr/0192-c-c-plus-plus-ruby-and-bash.md)). A memory error in one ends oso with no emergency save
  ([ADR 0111](adr/0111-tree-sitter-highlighting.md)).
- Fuzz targets (`cargo-fuzz`) cover file loading, decoding, highlighting and
  layout. What a language server sends is fuzzed through proptest targets in `oso-lsp`'s
  modules (framing, JSON, URIs, positions; [ADR 0138](adr/0138-language-servers.md)).

### The macOS app (T1, T6)

`just install` puts the release binary in `~/Applications/oso.app`
([ADR 0187](adr/0187-oso-starts-as-a-macos-app.md)):

- The Info.plist comes from a fixed template, `packaging/macos/Info.plist`. It
  declares no document types and no URL schemes, so Finder, `open` and links
  never hand oso a file or a URL, and starting the app opens nothing.
- Its one environment entry, `OSO_LAUNCHED_AS_APP`, only tells oso that
  LaunchServices started it. Children never get it, since they get only the
  allowlisted environment.
- The bundle is signed with the person's own self-signed certificate, or with
  the Developer ID that `OSO_SIGN_IDENTITY` names
  ([ADR 0205](adr/0205-developer-id-signing-and-notarization.md)), so its
  designated requirement stays the same across rebuilds. What macOS lets the
  app do (Files & Folders access) carries over to the next install, and never
  to a program signed otherwise. The recipe only lists the keychain's
  identities and never changes the keychain; codesign asks the person once
  before it uses the key. `OSO_SIGN_IDENTITY=-` signs ad hoc instead. Only
  `just install-devid`, which the author types, picks an identity by itself:
  the keychain's one "Developer ID Application", by its SHA-1.
- Every signature has the hardened runtime and no entitlements, ad hoc too, and
  the recipe fails if the signature it made has no runtime flag or has an
  entitlement. So no library is injected into an installed oso and no debugger
  attaches to it. Nothing printed names the identity, whose Developer ID name
  holds the person's name and Team ID (`just install-devid` prints only its
  SHA-1); the repository holds neither. Sessions
  never run a keychain-signed install; they check with an ad-hoc one.
- Builds with the `browser` feature add CEF's framework, two helper apps and
  the entitlements listed under Web content (T11)
  ([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)).
- The new bundle is put together in a fresh private directory beside the old
  one, checked with `plutil -lint` and `codesign --verify --strict`, renamed
  in part by part, and checked again in place. The recipe refuses a bundle
  path that is a link or not a bundle.
- There is one binary: `~/.local/bin/oso` is a link into the bundle. The agent
  channel's question says whether a peer runs this program by its resolved
  path, so `oso mcp` from a shell and an app-started oso count as one program.
- `just dist` builds the same bundle with the browser
  (`packaging/macos/app-bundle.sh` and `browser-bundle.sh`, shared with the
  install), with the newest CEF build of the builds list that serves oso's API
  version, fetched afresh and checked against the list's size and SHA-256; it
  reads no state directory. It signs every Mach-O from the inside out with a
  Developer ID, the hardened runtime and a secure timestamp, with the
  entitlements of ADR 0206's Developer ID column, notarizes the bundle through
  a notarytool keychain profile and staples it. It refuses ad hoc, the local
  certificate and a tree with changes before it reads the keychain, and checks
  after signing that the signatures are a Developer ID's, that every Mach-O is
  one it signed with exactly its entitlements, and that Gatekeeper takes it as
  notarized. Credentials pass only as the profile's name; codesign's,
  notarytool's and spctl's output, which name the identity, is not printed.
  Then it unpacks the zip afresh and smoke-runs it (`app-bundle.sh smoke`,
  ADR 0205, amendment of 2026-12-12): every library each Mach-O names must be
  the system's or a file in the app, and `oso --help`, `oso shell-integration
  zsh`, and the view helper, the session host and, in a dist that holds it, the device helper with no channel, run under `env -i` with a scratch
  HOME, OSO_STATE_DIR, XDG_CONFIG_HOME, CLAUDE_CONFIG_DIR and TMPDIR, no input,
  descriptor 3 closed and a 30 s limit, so no run sees the builder's home,
  settings or environment, and none may write there. The scratch
  directory goes whatever the end. `dist-publish` runs the same smoke on the
  bytes it publishes, as the author's user.
  CI neither signs nor notarizes. A dist holds `Contents/Resources/distribution`,
  and its CEF updater then only reads the list: no build is fetched, kept or
  signed on a Mac that holds no key.
- A dist is built on the author's own Mac by a standard macOS user of its own,
  `dist`, whose login keychain alone holds the Developer ID key (codesign only,
  made in that home and never exported) and the notary profile (an API key
  that cannot sign), locked whenever no build runs; its password is not the
  user's login password (ADR 0210, ADR 0272, [dist-build.md](dist-build.md)).
  The author's own user, where agents run, never holds them. The author reaches
  `dist` only by ssh to an sshd of its own that launchd runs on 127.0.0.1
  alone (Remote Login stays off, and denies `dist` if turned on), which forces
  one root-owned command; its settings, the allowed signers and the login keys
  are root-owned too, so nothing `dist` writes changes what runs. Nothing the
  author's user can write reaches the build either: `just`, `minisign` and Zig
  are root-owned copies pinned by SHA-256 in `dist-tools.lock`, Apple's tools
  are the Command Line Tools' (never Xcode in the admin-writable
  `/Applications`), every home is 700, and the setup runs only from a clone
  root owns. It builds only a `dist-N` tag fetched alone from the
  public repository: an annotated tag that names itself, with an ssh signature
  that the allowed signers (the author's key) accept, checked by git with none
  of the system's or `dist`'s settings, and N above the last build. Nothing is
  shared between builds: Cargo's home, the vendor directory, Zig's caches and
  the temporary files are new in each work directory, the Rust toolchain is
  root-owned and read-only, and a `.cargo` in a folder above the work
  directory, which cargo would read, or a dot file in `dist`'s home other than
  macOS's and a shell's history, which git or curl would read, stops the build.
  Accepted risk: a dependency's build script runs as `dist` with the keychain
  unlocked; it can also write elsewhere in `dist`'s home (`~/Library`), which a
  later build reads by no way known. Accepted risk (ADR 0272): the author's user
  is an admin of the same Mac, so code that gets root there, through the
  author's typed password or a macOS privilege escalation, reaches the key.
- A dist is published by the author as their own user (`just dist-publish N`,
  ADR 0211): it takes the zip with the forced command's one other word,
  `get dist-N`, which only reads a finished build's zip, so `dist` holds no
  GitHub credentials. It checks the zip again as another user than the one
  that made it
  (the signature, the ticket, Gatekeeper's "Notarized Developer ID", the dist
  mark, the version, and the smoke run above), then publishes it to a private repository with the
  author's own `gh` login: a draft release, read back, the line added to
  `dists.txt` naming the blob it read, then the release made public. The index
  is printable ASCII of a strict form, at most 64 KiB; one bad line makes it
  unread. Nothing about the route is trusted: a dist install takes a build only
  for its signature and build number (its `CFBundleVersion`, the N of its tag,
  which `just dist` writes and `dist-publish` checks, ADR 0212). The work Mac's token reads that
  repository alone, goes to `api.github.com` alone, never on a command line or
  in the environment, and the one redirect a release asset takes is followed
  only to `release-assets.githubusercontent.com`, without the token.
- A dist looks for a newer dist itself (ADR 0212, step 2), only when its own
  bundle holds the dist mark, a build number and a team. The token is one
  keychain item that the person adds, with oso as the program that may read it
  without asking; oso reads it through the Security framework on the
  updater's thread, keeps it as a `Secret` that prints as nothing and is
  overwritten when dropped, and gives it to `/usr/bin/curl` in its
  configuration on standard input, for `api.github.com` alone, never in its
  arguments, its environment or the log (a run with input logs no arguments,
  as they would name the private repository and an address signed for one
  download). The index is read strictly; the asset's one redirect is followed
  only to `https://release-assets.githubusercontent.com/`, by a second curl
  with no header of the first. The zip must be the index's size and SHA-256;
  it is unpacked by tar without the archive's owners, modes, attributes or
  metadata, bounded, into a private directory, and walked as a framework is.
  The app must be signed strictly with its nested code for this process's own
  team as oso, notarized, taken by spctl as a notarized Developer ID, with
  exactly the Developer ID entitlements on each Mach-O, and no Mach-O but those
  oso knows: its own, the view helper, a session's host and the device helper
  where there is one, the browser's helpers and the framework's. A program added
  to the bundle must be in that list first, in a dist already installed, or
  every dist refuses the new one; a test compares the list with what
  `packaging/macos` puts in the bundle. Its `Info.plist`
  and `cef-version` must say what the index line says, with a higher number
  and a CEF not older. A verified dist waits under the state directory. Only
  the person's `yes` installs it (an agent can neither open nor answer the
  question): it is checked again in full, renamed to `oso.app.new` (never
  copied, so nothing can change between the check and the move), checked
  there again, and swapped in at `oso-restart` by B7b's swap, which checks it
  once more, for this process's team and notarization, as the rollback checks
  the build before. A dist rolled back from goes to `dist/bad` and is never
  fetched or installed again.
- A copy at `oso.app.new` is removed, at an install or at start, only if the
  install's note names it: the same path of `oso.app`, and the device and inode
  of the copy's main executable. Any other stays, and stops an install. As
  macOS may number a volume anew over a restart, an old device number is read
  as today's, but only if the note has the same one for both bundles and
  `oso.app` lies on the state directory's volume, by its UUID, one of APFS,
  which never gives an inode twice; the inode must match all the same. When
  another `oso.app` was put in place, the note stays only to name the copy: it
  swaps nothing and rolls nothing back.
- A theme's font is fetched only after the person's own `y` ([ADR
  0377](adr/0377-a-themes-font-is-fetched-after-a-yes.md)). An agent can
  neither open nor answer the question. Only an oso with the browser whose
  keychain holds the dists' token can fetch. Before the `y` it asks the
  keychain whether the item is there and for its account, never for the token.
  It goes the way a dist goes: the token to `api.github.com` alone, one
  redirect followed without it. The asset, the size and SHA-256 of the archive,
  and those of each font are compiled in, so neither GitHub nor the route is
  trusted, and nothing is unpacked or installed that differs. The archive is
  unpacked into a private directory and may hold only the files expected, with
  no link. In the person's fonts folder nothing is overwritten. A failed
  install removes only the fonts the same run placed; one that was already
  there with the same bytes is not one of them. After a crash, only temporary
  files of exactly the names oso wrote down before making them are removed.
  Accepted risk: macOS parses the font in every program, as any installed font.
- **A bundle a session's host runs from (ADR 0320).** Where the updater
  would remove the build before or a build rolled back from, and a process
  runs from it, it renames the bundle into `browser/kept/<label>-<random>/`
  (each `0700`) instead, as a host whose executable is gone can never be
  proven again. Whether one runs is read from the process table only, with
  `proc_listallpids` and `proc_pidpath`; nothing is signalled or connected
  to, and an error counts as in use. Nothing in `browser/kept/` is run,
  opened, signed or trusted. A bundle to be removed is renamed there first, so
  that a removal cut short leaves no part of it at `oso.app.new`. Each start and each daily check remove, under
  the note's lock, the entries no process runs from, links not followed.

### Web content (T11)

In builds with the `browser` feature, oso shows web pages through CEF, the Chromium Embedded
Framework, on macOS on Apple silicon only
([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)). A page is a remote attacker's code
and text. ADR 0206 decides what follows, and its steps B1 to B7 build it. Points marked
*proposed* wait for the author's answer to the question named, before the step named.

- **Scope.** The feature is off by default, and CI and `just e2e` never load CEF. With it,
  nothing of CEF is touched until the first browser command. Opening a file or a project never
  loads CEF or a page: an `.html` file opens as text, and showing it in the browser is a
  command ([ADR 0009](adr/0009-project-trust.md), unchanged).
- **Loading.** The framework is loaded only from inside `oso.app`. Off the UI thread, oso checks
  that its signature is valid and made by the certificate that signed oso (only valid, for an
  ad-hoc install), loads it, and calls `cef_api_hash` before anything else, refusing a hash
  other than the one oso was built for. A failure says why in `*Messages*`, and the browser
  stays off.
- **The sandbox.** CEF's sandbox is always on, and there is no remote debugging port. CEF reads
  none of oso's own arguments, and oso drops every switch of the browser process not on its own
  list, among them `--no-sandbox`,
  `--remote-debugging-port` and a `--load-extension` of anything but oso's. No native oso code
  runs in a renderer: oso acts in a page only through CDP from the browser process, with a cap
  on each answer's size and a fuzz target for the answers it parses, and only with the requests
  `devtools::Request` writes. The only scripts of oso's a page runs are `oso-browser`'s built-in
  link hints (B4b), page text (B4c), find in a page ("Find in a page"), the acts an agent's
  pages are read and driven with (B6), and jejeje's submit's languages (ADR 0227), in an
  isolated world the page's scripts cannot reach, called with escaped strings; and the submit's
  fill, the one script of oso's in a page's own world, only through `Request::FillOn`, on an
  AtCoder submit page, from the person's command; every answer must carry a word oso gave the session, and a page
  text's must name the document the reading began on; the page can see and remove what it draws, and may move an element after it was
  labelled, which oso then does not click.
- **Find in a page** runs only on the person's pages, never an agent's. The string goes to the
  page's isolated world, never into the page's own scripts, as escaped strings; the page sees
  oso's element come and go, the scroll as each key moves the current match, and after `RET`
  the selection, from which a page made for it may guess what was looked for, as with
  Chrome's find. Its marks are clipped in a closed shadow root and take no pointer, so
  restyling oso's element tells the page nothing of where they are. Neither the string nor the
  page's text is logged, and nothing of the text leaves the page but the counts. A load once
  the find reached the page stops it, so nothing goes to another site's document.
- **A page as text** (B4c) goes into `*Page: HOST*`, named after the host and not the title, as
  agents list buffers' names; the buffer is internal, read-only, never saved and withheld from
  agents. Its text is what the page's elements give, hidden ones but `display: none` and
  `visibility: hidden` included, so it may hold text the person never saw on the page. Only
  the link marks oso wrote open anything, and only `http:` and `https:` addresses a page may
  open; its answer is read off the UI thread and put in at O(1).
- **Refusals** (B4d): frames load only `http:`, `https:`, `data:`, `blob:`, `about:blank` and
  `about:srcdoc`; no app is started for a scheme; certificate errors are refused with no way
  past them; every permission is refused without asking; no new tab opens. The profile's
  `Local State` is refused if it turns on Chromium's experiments. CEF's password manager and
  autofill are off. Downloads go to `~/Downloads` under a name made safe, and are never opened.
- **Nothing of its own reaches out, nothing of the pages is recorded** (ADR 0206, "What CEF
  reaches on its own" and "Chromium's own records"): AI Mode's eligibility check, the search
  engine preconnect, the network time query and Safe Browsing's list updates are off. Chromium
  saves no history, and its `History`, `Favicons`, `Top Sites`, predictor, shortcuts and visited
  links are deleted, each only if it is a regular file, and its shared database
  (`shared_proto_db`, where downloads kept their addresses) whole, only if it is a directory and
  following no link, before CEF starts and after it ends, so a page withheld from agents leaves
  no address or title there. The HTTP cache, cookies and
  sites' storage stay, as a profile's.
- **Accepted:** a page may write the clipboard through `navigator.clipboard` after a gesture,
  as in Chromium, a click of oso's link hints included (the author's choice, B4d).
- **The person's copy and paste** (`M-c`, `C-w`, `M-v` on a page, ADR 0206, "Copy and paste
  on a page") are the browser's own commands (`Cef::edit`), which Chromium runs as its Edit
  menu's: a copy writes the clipboard, and in a password field copy and cut do nothing. A paste,
  in a field or not, gives the page what the clipboard holds through its `paste` event, as
  Command-V in Chromium does: a stray `M-v` outside a field gives it to a page that listens (the
  author's choice). A page's scripts still cannot read the clipboard on their own
  (`readText()`, `execCommand`). They are `Person`, and refused on an agent's page, so that the
  person's clipboard goes to no agent; on a lent page copy, cut and paste are refused for the
  second its guard holds after an agent's act, and otherwise what the person pastes is in the
  page the agent reads.
- **Days behind Chromium.** CEF follows Chromium's fixes by a few days and has no Safe
  Browsing. What limits the harm: updates within days and the age warning (below), the sandbox,
  and the refusals below. The sites `[browser] brave_sites` lists, with their subdomains, never
  load in oso (B4f): a page's main frame or new window going to one is stopped, and opens in
  Brave only after the person's click or key in the selected window's page, at most once a
  second; an address typed at one
  opens there at once. While sites are listed, an address oso cannot check for them, too long
  to read its host or with a user or a password, is refused. Brave is started by `open -b` with its bundle ID, only for an `http` or
  `https` address of a URL's plain characters, the address left out of the spawn log, from one
  caller a guard keeps. No H.264 and no DRM (Q13), so such sites go to Brave.
- **What a page may ask.** Certificate errors are refused, with no way past them. Other schemes
  (`mailto:`, an app's scheme) are refused, and the echo area says which. Camera, microphone,
  location, notifications, screen capture, USB, MIDI and clipboard reads are refused without
  asking, before Chromium asks macOS, so they need no usage-description key. Bluetooth does:
  WebAuthn's hybrid transport asks macOS for it, with no Chromium switch to stop it and a
  Chromium guard that takes a self-responsible process for Chrome, and without the key macOS
  ends oso. The bundle's text tells the person to refuse; Web Bluetooth, digital credentials
  and Web Serial, the other ways a page reaches Bluetooth, are off (ADR 0206, "Bluetooth").
  The local network has a text naming its one use, pages the person opens there; another
  site's requests and WebRTC to it ask Chromium, which oso refuses. WebUSB, WebHID and Web
  Share are off (ADR 0206, "Devices and the local network").
  JavaScript dialogs and HTTP
  authentication become oso prompts marked as the page's, and a file chooser is a prompt the
  person answers (B4e): they open only while the page is selected and oso has the keyboard,
  their first 500 ms of keys dropped and no macro replay answering them; a dialog names the
  frame's site, and an embedded one says so; the site shows whole, on the float's chip or in its
  words, or the question is answered no (ADR 0315, "Where an asker has no room, as amended"); an
  authentication over `http:` says "(not encrypted)" before the site's text; a load asks at most
  three dialogs and three authentications; a file is uploaded only after the person said yes to its real path, never
  one whose name, or the name it leads to, may hold secrets (ADR 0044), and never a folder; a
  save chooser is refused. CEF shows none of its own dialogs. A pop-up becomes a page buffer,
  never a native window (B4e-2): CEF makes it in a hidden view of oso's, with oso's client and
  settings, so all that is refused or asked of a page is of it too; only after the person's
  click or key, at most three a load of its opener, one at a time. Residual: files with secrets under other names (a shell history,
  tokens in a tool's configuration) are not recognized, beyond the confirmation of the real
  path.
- **Downloads** are never opened by oso. *Proposed* (Q5, before B4): they go to
  `~/Downloads` with the quarantine attribute, and a name that is taken gets a number.
- **A site in oso's own words** shows whole or as `…`, as a part of its name can read as
  another site: in a page's header and modeline, in questions, messages, lists and completions
  (ADR 0313, "A site is never cut, as amended"). Residual: a window made smaller while a message
  shows cuts the message where it ends, and a page's title is the page's own text, whatever it says.
- **What a page learns of oso's look:** whether the theme is dark or light, and when that changes, as
  it did of the Mac's setting before; a site that asks gets it with each request. An agent's page is
  told the same. The theme's name is not told (ADR 0329).
- **A page's text in oso** is untrusted: bidi and invisible characters show as elsewhere (T3),
  it is cut at 4 MiB, and nothing is saved unless the person saves it. The modeline shows a
  host whose name mixes scripts in its ASCII form.
- **The profile.** `browser/` under the state directory is mode 0700, so a check with a scratch
  state directory never touches the person's profile, and the history file is 0600. An
  installed oso, signed with a certificate and on the person's own state directory, encrypts
  cookies with CEF's key in oso's own Keychain item, `oso Browser Safe Storage` (Q2, B2); dev
  builds, checks and scratch state directories use CEF's mock keychain instead, and a profile
  of their own (`profile-mock/`), so that no check makes a keychain item. *Proposed* (Q3, before B4): CEF's
  password manager and form autofill off, and 1Password the only store.
- **Extensions** (Q12, B5a): only those `oso_browser::extensions::EXTENSIONS` names, uBlock
  Origin Lite by default, and 1Password when `config.toml` lists it (B5b-2). Its native
  messaging host is named in the profile only then, and only if the helper in
  `/Applications/1Password.app` is signed by 1Password's team as that helper; oso writes no
  other host's manifest and removes any other there. Each comes from
  the Chrome Web Store's update service, asked for that one pinned ID, and is trusted only by
  its CRX3 proofs, verified as Chromium does: every proof, a developer key that gives the pinned
  ID, and a proof by the store's publisher key; RSA keys bounded. The packages are kept as
  fetched, and at each start of CEF verified again and unpacked afresh, off the UI thread, from
  the same reading, into a directory of that start's own; a version not newer than the one kept
  is never taken, and one the store has withdrawn is not loaded. CEF loads them with
  `--load-extension` and `--disable-extensions-except`, or `--disable-extensions` when none,
  and a frame loads `chrome-extension:` only with a loaded extension's ID. An extension reaches
  no file: `<all_urls>` becomes `*://*/*` and `file:` patterns go from its manifest as it is
  unpacked, and no request of oso's pages fetches a file (B5b). A tab or a window an extension
  opens is a browser of Chrome's own that loads nothing and is closed at once, its window hidden
  first; what it would have loaded opens in a page buffer if it is the extension's own page or a
  web page, and is refused otherwise.
  The unpacked copy also drops the declarative rulesets the extension does not enable, from
  its manifest and from uBlock Origin Lite's `rulesets/ruleset-details.json`, both read with a
  bound and as JSON. It does so only when both files are as expected; otherwise it changes
  neither, so the extension never gets fewer filters than it asks for (B5c).
  In 1Password's unpacked copy a script of oso's runs before its service worker (ADR 0206,
  "1Password's tabs"). It gives the worker the tabs Alloy does not list, so that open pages hear
  of an unlock: it keeps tab IDs in memory, asks a page only whether it is visible, and reads
  and logs no address or content. 1Password's own files run unchanged. When that script changes,
  oso deletes the service workers the profile keeps, every site's among them, before CEF starts;
  cookies and sites' other storage are not touched.
- **The person's own extensions**
  ([ADR 0311](adr/0311-the-persons-own-extension-signed-with-their-key.md)): beside the pinned
  ones, at most 4 that `[[browser.own_extensions]]` names, each by an ID and a `.crx` path,
  read at oso's start or before the browser starts, none from a file other users in a group
  can change. One loads only
  once the person said `y` to its ID and path at a start (kept in `browser/own-extensions`,
  as `browser/read-sites` is). At each start of CEF its package is verified as a pinned one's
  is, every proof and a developer key that gives the configured ID, but with no store proof
  (only an own extension may lack it), and unpacked afresh from the same reading; a link, a
  file or a directory on the way that others can write is refused, and a manifest `key` must
  be the developer key. It is narrowed as the pinned ones are, and loses `nativeMessaging`.
  No copy is kept and none older is tried when one fails. The key is the boundary: writing the
  sources, the built folder or the package is not enough, but a process of the same user that
  can read an unprotected key, or write both `config.toml` and the state directory, can load
  code into every page of the person's, 1Password's included; the user docs advise a key with
  a passphrase, outside every project. oso reads no private key: the person packs with
  `just pack-extension` or a Chromium browser's packer, and `pack-extension.py` hands the
  key's path to `openssl` alone, writes no file but the package, and refuses a key inside
  the directory it packs. *Proposed, if experiment E1 holds
  (step O4):* an entry with `agent_pages` also runs in the agents' contexts, split, an
  instance for each context with none of the person's cookies, and what agents read from
  such a page says the extension ran there.
- **What CEF spawns.** CEF starts its helpers itself, and, with 1Password, 1Password's native
  messaging host, outside `oso-platform::process` (ADRs 0010 and 0047, as amended by 0206). oso
  fixes the helpers' paths and logs each helper's launch to the spawn log, and writes the only
  native messaging manifest, whose host's signature it checks first; Chromium starts that host
  with no call to oso, so its launches are not logged. `curl`, `tar` and `codesign` go through
  `oso-platform::process`.
- **The agent.** A remote attacker's text reaches the agent through pages, and the browser
  commands' reaches follow ADR 0085. Installing CEF is `Person`, and so is starting it: an
  agent's `browser_open` while CEF has not started asks the person, `y` or `n`, first. The agent's pages are
  its own (B6a): a request context in memory for each connection, with none of the person's
  cookies, history or extensions nor another agent's, let go once its pages close; at most 4,
  closed when its connection goes. Every frame of one loads only `about:blank`, `about:srcdoc`
  and hosts `[browser] agent_sites` lists, over `https:`, or `http:` on the person's own
  machine, redirects included, never an address with a user or longer than oso reads; its
  other requests are not limited (Q3). A host off the list opens only once the person said `y`
  to the agent's `browser_open` of it, which lets agents open that host alone from now on; the
  question names the host in ASCII only, and the hosts kept, in the state directory, are never
  opened or saved through the channel. A link or a redirect off them never asks. What the person types into an agent's page they show
  is in what the agent reads. Its new windows, dialogs, authentications, file choosers and downloads are
  refused, none asked of the person. What it reads, a page's text or its accessibility tree, is
  fenced with a word drawn for each reply, its hidden characters shown, cut in parts, read off
  the UI thread. Every act is a row in `*Browser log*`, withheld from agents, its addresses
  without query or fragment. It clicks, fills fields, scrolls and takes pictures by a node the tree named (B6b), each a
  fixed script of oso's in an isolated world, synthetic: never an input event, which Chromium
  takes as a person's and after which a page may write the clipboard, open a window or
  download, so none of those follows an agent's act; what it types goes to the page only as a
  string argument. A person's page reaches an agent only while the person lends it (B6c,
  `browser-lend-page`, `Person`, after a `y` that names the agent and says it acts as them and
  sees what the page shows), to one connection, for one host and port. The choice of whom also
  lists running sessions that are not connected (`app/agent/borrowers.rs`): choosing one lends
  nothing, and neither the list nor the choice connects or tells an agent anything. The loan ends
  when the page's main frame shows another, when the agent leaves or the channel stops, when the page
  closes, at a restart and when the person ends it. Besides loans, every connection may read,
  and take the picture of, the person's pages on the sites `[browser] agent_read_sites` lists
  (ADR 0293), never act on them: the setting applies only from oso's start, from a file no group
  can change, and only what the person said `y` to at a start, kept in `browser/read-sites` (the
  same kind of file as `browser/agent-sites`); a later change only narrows it. An agent that
  writes files as the person can write that record too, so it saves a question and is no lock.
  Such a page's tree gives no field's value, its picture shows what the person typed, its text
  is untrusted, and each read is a row in `*Browser log*` naming the agent. On a lent page the agent acts in the
  person's request context, with their cookies, in the page's own document and in its frames,
  those of other sites included, whose host and port the lending question named, never in
  another or in an extension's: each act checks that the frame still shows, at such a host, the
  document that was read; it opens no address there but the page's own with another
  fragment, which loads nothing, and does not close
  the page, its tree gives no field's value, and it fills no password field nor one whose
  `autocomplete` names a payment card's part. Its picture shows what the page shows, values
  included. For a second after each of its acts, the page's new windows, downloads, dialogs
  (dismissed), file choosers and sites for Brave are refused, besides the user activation a
  synthetic act never gives. An agent's `browser_show` opens an address as the person's page,
  with their cookies, only after a `y`, which names the agent and shows the whole address as it
  will load: printable ASCII with no space, its host and port at most 100 characters and the
  rest at most 120, so that nothing of the agent's reads as oso's words; a question the frame
  would cut is not asked, the agent told to give a shorter address. That `y` also lets agents
  show the person that host alone, not its subdomains, from now on (the author, 2026-12-05),
  unless it is on the person's own machine (`localhost` and names under it, loopback and
  unspecified addresses in any form Chromium reads), which is kept with no port and so never
  kept:
  later shows of it open unasked, with whatever path and query the agent gives, which the site
  gets with the person's cookies. Those hosts are kept in `browser/show-sites`, apart from
  the hosts agents may open as their own (`browser/agent-sites`), as the same kind of file
  (mode `0600`, at most 1,000, written whole through a `.part`, never replaced when unreadable,
  never opened, changed or saved through the channel, by any name a link gives it, withheld
  from agents, the guard in every build), so that letting either
  lets nothing of the other. One page opens unasked at most every 2 seconds across every
  connection, others refused, to try again, so that agents cannot split the person's windows
  as fast as they call; they still split them until the selected window has no room, and the
  pages shown unasked are not capped. A name a resolver maps to the person's machine is kept
  like any other host. A site for
  Brave and the browser's start are asked every time, and `n` keeps nothing.
  `browser-show-site-forget` (`Person`) forgets one. The agent gets no page of it.
- **Updates.** The person's own responsibility for now (Q9):
  - A scheduled workflow in oso's repository lists CEF's builds once a day. It checks each
    against the SHA-1 of Spotify's build index, in a new empty directory, and appends the
    kind, the version, the API versions served, the address, the size and the SHA-256 as plain
    text to a branch of its own.
  - oso's updater, on a worker thread, fetches the list and the builds with `/usr/bin/curl`
    through `oso-platform::process`, with fixed arguments (HTTPS only, `--fail`, a size limit
    and a time limit), to the list's host and Spotify's only; and the extensions' packages from
    `clients2.google.com`, with only the browser's version and the extension's ID, and
    `clients2.googleusercontent.com`, the one host whose addresses an answer may name.
    `config.toml` can turn the daily look off.
  - A download is checked for its size and SHA-256 against the list. `/usr/bin/tar` extracts
    only the framework, and a walk refuses links that leave it. A failure removes the
    download, and a version marked `bad` is skipped. Only a build whose API versions hold the
    one oso pins is taken (Q7, widened by E3).
  - Installing is a `Person` command, with the person there, and a session never accepts it.
    The question opens on its own once a build is verified, the only one that does (ADR 0072
    as amended): only while the window has the keyboard and nothing was typed for 3 s, with
    keys in its first 500 ms and key repeats dropped, and answered only by `yes` or `no` typed
    out, with no default. It shows the SHA-256 of the list fetched for it, and is not asked
    without the list; staging signs only if the list fetched again gives that same SHA-256.
    What is signed comes only from a tarball checked afresh: the list is
    fetched again and read strictly, the kept tarball's copy is checked against its one line,
    and the framework is taken out of that copy, with no link in it; nothing extracted or
    written earlier in the state directory is trusted. An APFS clone of `oso.app` gets the
    framework, is signed again from the inside out with the identity that signed the install,
    and is checked: every Mach-O in it signed there, each with the hardened runtime and exactly
    its entitlements, and the bundle valid, strictly, as this app is signed. `oso-restart` swaps
    it in, and a failure at any step leaves `oso.app` untouched.
  - The old bundle is kept for one rollback. An instance whose first `CefInitialize` did not
    finish swaps the old bundle back and marks the version `bad`, and a command rolls back by
    hand.
  - `*Messages*` says when oso itself needs updating for newer builds, and says it louder once
    the installed build has not been the newest of its range for 7 days.
- **Entitlements.** The hardened runtime is on everywhere. A Developer ID install has only
  `allow-jit`, on the renderer helper, and library validation stays on. A local-certificate or
  ad-hoc install also has `disable-library-validation` on oso and both helpers, so it could
  `dlopen` a library of another signer. oso's own process loads only the framework in its own
  bundle, after checking its signature: the helpers' paths are only given to CEF, which starts
  them, and nothing is loaded from where they are. The helpers load the framework of the bundle
  they run from, found from
  their own path with its links resolved, without checking its signature, which would hash it in
  every helper. `just install` checks that exact set for each Mach-O, and builds
  without the feature keep none.
- **1Password's desktop app.** 1Password's browser helper is sandboxed. It checks the
  browser's signature by reading its app, and it may read only `/Applications` and
  `~/Applications`, where `oso.app` is. It accepts a Developer ID signature, with no
  notarization and no `disable-library-validation`. A local-certificate or ad-hoc install is
  expected to be refused, which loses the pairing with the desktop app but not the extension.

### Development (T9)

- The dev control socket and hot reload exist only behind cargo features that
  release builds never enable. `just release-safety` runs in CI and fails if
  a release build enables a `dev` feature, depends on a dev-only crate or
  contains a dev marker string. Each check first proves it can see the dev
  code in a dev build ([ADR 0032](adr/0032-control-socket-transport.md)).
- The control socket ([ADR 0032](adr/0032-control-socket-transport.md)):
  - lives in a private directory (`$XDG_RUNTIME_DIR/oso`, or `oso-<uid>` in
    the temporary directory), created `0700` and refused if it is a symlink,
    owned by another user or has a looser mode, or if other users can
    write to its parent and it is not sticky, and on macOS by the same rule for
    access lists, on the directory and its parent
    ([ADR 0065](adr/0065-access-lists-on-private-directories.md))
  - checks on both ends that the peer runs as the same user (`getpeereid`,
    `SO_PEERCRED`)
  - limits request and response lines to 1 MiB, clients to 4 (each disconnected after
    60 s idle) and `send-keys` to 4096 keys, and never blocks the UI thread
  - is not available on Windows yet
- Processes spawn only through `oso_platform::process`: executables come from
  an absolute path or from `PATH` without relative or missing entries, the
  current directory or the project, children get an allowlisted environment and a closed
  stdin unless the caller pipes it (a review's `git cat-file --batch`), and every spawn is logged. It ships in every build since the terminal
  needs it ([ADR 0120](adr/0120-the-terminal.md)); a child in a terminal gets the
  terminal's slave as its streams and controlling terminal, in a session of its own, and
  neither end of a terminal reaches any other child. One descriptor may be passed, as the
  child's descriptor 3 (`oso-restart`'s pair,
  [ADR 0133](adr/0133-keeping-terminals-over-an-update.md)). On macOS and Linux a child gets
  only its standard streams and that descriptor, however the rest were made, and is started
  with `posix_spawn`, never a fork, but a terminal's child on macOS, whose hook marks every
  other descriptor close-on-exec ([ADR 0137](adr/0137-starting-processes-with-posix-spawn.md)). `oso dev` builds offline,
  so a changed lock file fetches nothing by itself
  ([ADR 0047](adr/0047-process-spawning-and-restart-handoff.md)).
- The state handoff never carries a secret buffer's content, and no position in one
  either, so a restart starts it from the top
  ([ADR 0058](adr/0058-word-motion-prefix-argument-and-secret-positions.md))
  ([ADR 0047](adr/0047-process-spawning-and-restart-handoff.md)). It carries the
  unsaved text of other buffers, and kills that came from neither a secret buffer nor
  the clipboard, in pieces through the dev socket or `oso-restart`'s pair and memory only,
  never a file. A buffer
  that may hold secrets with unsaved edits holds the restart, and the refusal names it
  without quoting it ([ADR 0055](adr/0055-oso-dev-never-loses-unsaved-text.md),
  [ADR 0090](adr/0090-oso-dev-carries-unsaved-text.md)). The new instance judges each
  carried path again and withholds the buffer until then. Minibuffer histories are carried
  too; they never hold an answer given around a secret buffer or a passphrase. The
  fingerprints of secret kills are not carried, so a secret copied to the clipboard before a
  restart yanks back as ordinary text after it, under `oso dev` or `oso-restart`, unless the clipboard
  kept the concealed mark. Build errors reach the editor as
  cargo's message and span, never its rendered text with escape sequences.
- Dev builds trust the same user: any process running as the same user can
  run any command through the socket. Release builds contain none of this, only the agent
  channel above, with its own socket and fewer methods, and the state handoff for the person's
  `oso-restart`, over a socket pair with its own child and none of the dev methods
  ([ADR 0133](adr/0133-keeping-terminals-over-an-update.md)).
  This is reviewed when commands that spawn processes arrive (M3 onward)
  ([ADR 0044](adr/0044-control-socket-trust-and-secret-buffers.md)). A sandboxed
  client of the same user is trusted too, so giving it the socket gives it what
  the dev instance can read ([ADR 0051](adr/0051-m2-plan-decisions.md)). `send-keys` also
  edits any buffer it can show, secret or not ([ADR 0056](adr/0056-typing.md)). With
  `open-file` and `save-buffer` a client writes any file the dev instance may write, with no
  prompt of its own tool asking, and outside any sandbox of its own. `save-buffer` writes
  only where the file was, so this gives no way to read a secret buffer
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)).
- Secret-pattern buffers give no text and no pixels over the socket: while
  one is shown, `screenshot` fails, `get-text` fails and `get-state` returns
  only its metadata, without `cursor`, `scroll`, the window's selections or the modeline and
  echo area ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)), and later
  match counts ([ADR 0051](adr/0051-m2-plan-decisions.md)), and
  without its size while it is modified
  ([ADR 0058](adr/0058-word-motion-prefix-argument-and-secret-positions.md)), or at all for a
  copy being looked at or compared ([ADR 0064](adr/0064-recovering-an-emergency-copy.md)). What a command
  says while one is shown stays out of the log and `*Messages*`, but for a panic, which names
  only the command, and leaves the echo area once the window moves on, and its modeline shows
  no position. The path as opened, each symlink's target and the
  canonical path all count, so a link to a key or through a secret path is
  caught, and a path that cannot be resolved counts as secret. A file counts as
  secret from the moment it is visited until the loading thread has resolved
  its path ([ADR 0044](adr/0044-control-socket-trust-and-secret-buffers.md)).
- A pair of windows that scroll together moves nothing in step while either shows a buffer
  that may hold secrets, whatever its verdict was when they were paired, so no position in one
  reaches the other window, which the socket and the agent channel describe
  ([ADR 0122](adr/0122-agent-review.md), step 10).
- While a secret-pattern buffer is shown, `get-state` gives no `modified`, `saving` or size of
  such buffers, and `check-handover`, `export-state` and an `exit` with a generation are refused
  for one reason, whatever the buffers hold. `invalid_bytes` is null for such a buffer. Keys in
  progress, a composition and the prompts that were around one stay out of `get-state` and
  `screenshot` until they end, also once it is gone, and those prompts' answers enter no
  history. A restart does not show such a buffer again from behind an internal one
  ([ADR 0079](adr/0079-state-and-restarts-around-a-secret-buffer.md)).
- `take-timings` records no key if a secret-pattern buffer is shown just before or after
  it or when its frame is presented, and no frames while one is shown, but the first
  frame ([ADR 0060](adr/0060-timings-while-a-secret-buffer-is-shown.md)). It times no load of
  such a buffer, and no first screen drawn while one is shown. While one is shown, the log
  keeps warnings and errors only, from every crate
  ([ADR 0078](adr/0078-load-times-and-log-lines-around-a-secret-buffer.md)).
- Responses are safe to print: DEL, C1 controls, bidi controls and invisible
  characters from a file go out as `\uXXXX`
  ([ADR 0044](adr/0044-control-socket-trust-and-secret-buffers.md)).
- Screenshots are a dev-only exception to keeping screen and buffer
  contents off disk. They are written `0600`, without following symlinks,
  into the private directory, and removed on a clean exit or by the next
  dev instance.
- Human approval is required for:
  - changes to `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.claude/` and the
    files that define the checks (`Justfile`, `clippy.toml`,
    `rust-toolchain.toml`, `.cargo/`, `.github/`, gitleaks config).
    `.claude/settings.json` asks before agents edit them, and the pre-commit
    hook asks again before a commit that touches them. In auto mode these
    prompts do not reach a human, so agents must ask in the conversation and
    PR review is the backstop.
  - new `unsafe`
  - changes to process, file-writing or trust code
- Secret scanning runs through GitHub push protection, a gitleaks scan in the
  Claude Code pre-commit hook, and a full-history gitleaks scan in CI. Both
  scans ignore `gitleaks:allow` comments, and CI rejects gitleaks allowlist
  files.
- CI actions are pinned to commits by the workflow lockfile, which GitHub requires
  of every workflow, the workflow token is read-only, and checkout does not persist
  credentials ([ADR 0021](adr/0021-development-tooling.md),
  [ADR 0080](adr/0080-workflow-dependency-lockfile.md)). Tools a step downloads are
  checked against pinned checksums.

## What must never be committed

The repository is public. Never commit secrets, personal paths or environment
details, employer or client names, or descriptions of unfixed vulnerabilities.
Report and fix vulnerabilities through GitHub private security advisories, and
document them only after the fix.
