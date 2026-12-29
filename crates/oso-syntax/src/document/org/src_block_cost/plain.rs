//! The typical lines that `measure` times each grammar on.
//!
//! Must not depend on: a document or the worker; it holds text.

/// A typical line of each grammar.
pub(super) const PLAIN: [(&str, &str); 25] = [
    (
        "rust",
        "    let value = compute(&input, 42).unwrap_or_default(); // note\n",
    ),
    (
        "emacs-lisp",
        "(use-package foo :ensure t :config (setq foo-bar 42)) ; note\n",
    ),
    (
        "sh",
        "if [ -f \"$HOME/.x\" ]; then echo \"${name:-x}\" | grep -q y; fi # c\n",
    ),
    (
        "toml",
        "key = { version = \"1.2.3\", features = [\"a\", \"b\"] } # c\n",
    ),
    (
        "json",
        "  {\"name\": \"value\", \"n\": 42, \"ok\": true, \"list\": [1, 2]},\n",
    ),
    ("lua", "local x = vim.fn.expand(\"%:p\") -- note about it\n"),
    (
        "dart",
        "    final value = compute(input, count: 42) ?? fallback; // note\n",
    ),
    (
        "swift",
        "    let value = compute(input, count: 42) ?? fallback // note\n",
    ),
    ("python", "value = f(a, count=42) or b  # note\n"),
    ("dockerfile", "RUN compute --count=42 input && b # note\n"),
    ("make", "VALUE := $(call compute,42,$(INPUT)) # note\n"),
    ("just", "value := compute('42', input) / 'b' # note\n"),
    (
        "java",
        "        final var value = compute(input, 42).orElse(\"b\"); // note\n",
    ),
    (
        "kotlin",
        "    val value = compute(input, count = 42) ?: fallback // note\n",
    ),
    (
        "haskell",
        "value = maybe fallback (compute 42) input -- note\n",
    ),
    ("js", "const value = items.map((x) => x * 2); // note it\n"),
    (
        "ts",
        "const value: Map<string, number> = new Map(); // note\n",
    ),
    (
        "tsx",
        "const el = <Item key={id} value={x as number} />; // c\n",
    ),
    ("yaml", "  - name: value # comment\n    key: [a, b, c]\n"),
    (
        "html",
        "<div class=\"row\"><a href=\"/x\">link</a></div> <!-- c -->\n",
    ),
    (
        "css",
        ".row > a:hover { color: #fff; margin: 0 4px; } /* c */\n",
    ),
    ("c", "static int value = compute(&input, 42); /* note */\n"),
    (
        "cpp",
        "std::vector<int> value = compute<int>(input, 42); // c\n",
    ),
    (
        "ruby",
        "value = items.map { |x| x * 2 }.select(&:even?) # c\n",
    ),
    ("go", "\tvalue, err := compute(input, 42) // note\n"),
];
