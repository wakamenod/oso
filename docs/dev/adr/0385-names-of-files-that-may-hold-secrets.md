# 0385. Names of files that may hold secrets, and a mode for `.env` files

- Status: Accepted (the author, 2027-01-01)
- Date: 2027-01-01

## Context

A file's name decides whether oso takes it to hold secrets ([ADR 0028](0028-secrets-handling.md),
[ADR 0044](0044-control-socket-trust-and-secret-buffers.md)). Modes for `.env` files and for Terraform are to come. Terraform has two kinds of files that
often hold passwords: the values given to a configuration (`.tfvars`), and its state, which its documentation says is plain text.

## Decision

- **These names count too** (the author, 2027-01-01): `*.env`, `*.tfvars`, `*.tfvars.json`, `*.tfstate` and `*.tfstate.*`. As with the others, the case of ASCII letters does not matter.
- **A backup or an auto-save counts as the file it was made from:** `prod.tfvars~`, `prod.tfvars.~2~` and `#prod.tfvars#`. This holds for every name of the list, so also for `.env~` and `server.pem~`.
- **`.envrc` does not count** (the author, 2027-01-01). It is a shell script, and keeps its colours and its server.
- **`process.env` and `import.meta.env` name no file where a text is judged:** a command, the code of an edit, and what a search looks for. They are what JavaScript calls the environment.
  Only a word that is exactly one of the two is left out, so `cat prod.env` and `grep process.env prod.env` still count. A path or a file of that name counts as any other.
- **All that holds for a buffer that may hold secrets holds for these,** with no rule of their own: `oso_core::secret` is the one place that knows the names.
- **What an oso with a shorter list left is judged again as it is read,** and nothing of the person's is deleted:
  - Unsaved text handed over by a restart stays in its buffer, which is then withheld.
  - An emergency copy that is there stays and can be recovered. What is shown of it is withheld, and no new one is written.
  - A path in the list of recent files is not taken over, and goes at the next write of that list, as any path that may not be kept.
  - A saved review is written without the lines of such a file from the next time on.

### A mode for `.env` files

- **`Mode::Dotenv`** is for `.env`, `.env.*` and `*.env`, by the name alone, in any letter case; `dotenv` in the configuration, and `dotenv-mode` by hand (reach `Look`). A `.env.toml` or the like, whose ending oso knows, is of that mode.
  The mode has no say in whether a file may hold secrets: the name has.
- **Colours on the screen only** (the author, 2027-01-01). [ADR 0111](0111-tree-sitter-highlighting.md) keeps highlighting away from a buffer that may hold secrets, and that stays so: no job, no tree, no highlights and no timing. What a frame needs,
  it asks `oso_core::dotenv` for, a plain function over one line, for the rows in view. It is made for that frame and that window, and no report, log or agent is given it.
- **A name, a value, a comment and `export`** are told apart. A value is one piece, so its colour does not say whether it is a number or names a variable.
- **Each line is read by itself.** A value in quotes over several lines is one on its first line alone; a later line that looks like `NAME=…` has that look's colours. A line past 16 KiB is plain.
- **`M-;` writes `# `,** `"` and `'` pair, and a `#` starts a comment at the line's start or after a blank. There is no outline, as the names would stand in a list, no indentation, and no server.
- **Its icon** is a key in yellow, drawn for oso (the author, 2027-01-01, by pictures).

## Consequences

- Such files have no colours but a `.env` file's, no language server and no completion.
- `C-x b`'s preview, a review and an emergency copy show no `.env` file in colour: the first two do not show its text at all.
- `Mode::Dotenv`, `sexp::Table::Dotenv`, `oso_core::dotenv` and `Icon::Dotenv` join the public API, and `dotenv` the layer of `cabal` in `guardrails/layers.txt`.
- Agents do not read them through oso. An agent's own tools may still read them from the disk, as before.
- A command or a tool's request that names such a file is taken to hold a secret, as one that names `.env` is ([ADR 0352](0352-a-workers-report-to-its-orchestrator.md),
  [ADR 0186](0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md)). Code like `app.env` or `Deno.env` in one is too: in doubt it withholds.
- An example file, `example.env` or `example.tfvars`, counts too: its name cannot prove what is in it.
- A kill that a restart hands over keeps the mark it had when it was made.

## Alternatives considered

- **No colours in a `.env` file:** the rule of ADR 0111 with no exception, but a mode that looks like none.
- **The syntax threads for `.env` files too:** a copy of the text on other threads, and highlights in the buffer that every report would have to leave out.
- **Only `*.env` and the state:** `.tfvars` would have colours and completion, but it often holds passwords.
- **`.envrc` too:** it may hold a token, but it would lose the colours and the help it has as a script.
- **Names of the person's own in the configuration:** still open, as open buffers would have to be judged again when it changes.

## Changes to accepted ADRs

- **[ADR 0111](0111-tree-sitter-highlighting.md),** "Secret buffers (Q2)": "Such a buffer shows plain text". A `.env` file does not: its rows are coloured as they are drawn. All else there holds.
- **[ADR 0355](0355-marks-and-icons.md),** the icons: a `.env` file has a key.
- **[ADR 0028](0028-secrets-handling.md),** "Default secret patterns": the names above join the list.
- **[ADR 0044](0044-control-socket-trust-and-secret-buffers.md),** "The matcher", broader in two ways: in a third way too, for backups and auto-saves.
