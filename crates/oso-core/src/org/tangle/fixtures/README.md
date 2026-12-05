# Org tangle golden fixtures

Each directory is one case for `oso_core::org::tangle::plan` (ADR 0228, step 5). The test
`golden_tests::every_golden_fixture_plans_emacs_bytes` plans each `case.org` and compares
every target's bytes and mode with what Emacs wrote.

Every `case.org` is synthetic: written for these tests, not taken from anyone's notes.

## A case

- `case.org`: the Org file. The test places it at `/fixture/work/case.org`, with the home
  directory at `/fixture/home`.
- `args` (optional): `4 LINE` for `C-u` or `16 LINE` for `C-u C-u`, with point at the start
  of line `LINE`. Without it the whole file is tangled.
- `out/`: the files Emacs wrote, under `work/` (beside the Org file) and `home/`.
- `modes`: one line per file written, its mode in octal, a tab, then its path under `out/`.

## Regenerating

`regen.sh [CASE_DIR...]` regenerates every case, or the named ones. It is for development
only, not CI, and needs Emacs with Org 9.8.10; it checks `org-version` first.

For each case it:

1. copies `case.org` into a new temporary directory;
2. runs `emacs -Q --batch -l tangle.el` with `HOME` set to a temporary home and umask 022,
   so no init file, site file or real home directory is read;
3. copies what Emacs wrote into `out/` and records the modes.

`tangle.el` turns off file-local variables and calls `org-babel-tangle`, with a prefix
argument when the case has `args`. If Org signals an error, the case is reported and left
as it was.

## Adding a case

Write a new directory with a `case.org` (and `args` if it needs a scope), run
`./regen.sh NEW_DIR`, and read `out/` before committing it. If `plan` must refuse what the
case holds, test that in `tests.rs` instead: a golden case is only for files Emacs tangles
and `plan` reproduces.

## Coding tables

`coding-tables.el` writes, for one Emacs coding, every code point it can encode and the bytes,
for the development-only test `differential_tests`. Make them in a scratch directory, never
committed, and run the ignored test with `OSO_CODING_TABLES` set to it:

```sh
for c in latin-1 euc-jp shift_jis cp932 iso-2022-jp; do
    HOME=$(mktemp -d) emacs -Q --batch -l coding-tables.el "$c-unix" "$DIR/$c.tsv"
done
OSO_CODING_TABLES=$DIR cargo test -p oso-core --lib differential -- --ignored
```
