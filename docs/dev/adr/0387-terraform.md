# 0387. Terraform

- Status: Accepted (the author, 2027-01-01). Steps 1 and 2 are built.
- Date: 2027-01-01

## Context

The author asked on 2027-01-01 for Terraform, among six other kinds of files. A `.tf` file opened in Fundamental mode. Its language is HCL, which OpenTofu, Packer and Nomad write too.

**The published grammar,** `tree-sitter-hcl` 2.0.0 (Apache-2.0, of 2026-12-30), was read and not run. Its scanner gives each character of a string and of a heredoc a token of its own, with the scanner's state. By that reading a
large policy in a heredoc would take far more memory than its text. Nothing was measured.

## Decision

- **`Mode::Terraform`** for `.tf`, `.tofu`, `.tfvars` and `.hcl`, `.terraform.lock.hcl` among them; `terraform` in the configuration, and `terraform-mode` by hand (reach `Look`). A `.tf.json` is JSON, and a `.tfstate` stays Fundamental.
- **`.tfvars` stays without colours:** it counts as a file that may hold secrets ([ADR 0385](0385-names-of-files-that-may-hold-secrets.md)). The mode gives it comments, pairs and moves.
- **Comments:** `#`, `//` and `/* */`; `M-;` writes `# `, as `terraform fmt` does. **Pairs:** the brackets and `"`.
- **Moves by defun** stop at a block at the line's start.
- **Colours and outline by a reader of oso's own,** `oso_core::hcl`, over the line reader that SQL and Groovy have. It adds no dependency.
  - **A block's word** is a name that starts its line with labels and a `{` after it, so `resource "a" "b" {` needs no list of words. Its labels are drawn as strings.
  - **An argument** is a name before a `=`, or before a `:` in braces.
  - **Code in a string,** `${…}` and `%{…}`, is read as code, up to six deep, in heredocs too. What is referred to, as `var.region`, is plain.
  - **A `"…"` ends with its line,** so one being typed spoils nothing below. A heredoc goes on to the line that is its word alone. A word may be of any length.
  - **The outline** has the outer blocks with their labels: `resource "aws_instance" "web"`.
- **Fences and Org blocks** tagged `terraform`, `hcl` or `tf`.
- **The icon** is Terraform's logo in magenta (the author, 2027-01-01, by pictures; [ADR 0355](0355-marks-and-icons.md)), from Devicon.

### Steps

1. The mode, names, comments, pairs, moves, colours, outline, fences and the icon.
2. Indentation, two columns a level as `terraform fmt`. Until then `RET` keeps the column of the line above.
3. The server, `terraform-ls`, after a trial (the author, 2027-01-01).

**oso offers no `plan`, `apply`, `destroy`, `import` nor `init`, and no key for them.**

### Indentation, as built (step 2, 2027-01-01)

- **By brackets alone,** with the rules in `indent/braces.rs` that SCSS has too ([ADR 0386](0386-scss.md)). A heredoc's lines keep their indentation, as they are data: a save, which reads from the file's first line, changes none.
- **A pass may start only at an outer block of Terraform's** (`resource`, `variable` and the like) at column 0: any other word with a `{` may stand there in a heredoc, as `server {` does.
- **The `=` of arguments below each other are not lined up;** that is left to `terraform fmt`.
- **Tried on the same public code:** 5 of 24,076 lines move, all closers of brackets that were opened on one line and are closed on two. A second run moves none.
- `oso_core::indent::terraform` joins the public API.

## Consequences

- **Tried on public code,** the 164 `.tf` files of `terraform-aws-vpc` 6.9.0 and `terraform-aws-eks` 21.31.0, both of `terraform-aws-modules`, 984 KB: each ends outside everything, each word taken for a block is one, and each of
  the 55 heredocs ends at its word.
- The reader knows no block, argument or provider, so a misspelled one has its colour.
- `Mode::Terraform`, `sexp::Table::Terraform`, `oso_core::hcl`, `Language::Terraform` and `Icon::Terraform` join the public API, and `hcl` the layer of `cabal` in `guardrails/layers.txt`.

## Alternatives considered

- **`tree-sitter-hcl`:** above. Exact, kept by an organisation and small in the program, but dear on long strings by its source.
- **A mode of its own for each of HCL's tools:** they differ in which blocks there are, which the reader does not ask.
