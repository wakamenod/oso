//! Tests of Emacs Lisp and Lua (ADR 0228): their captures, docstrings and comments, Lua's long
//! strings and comments, their fences, and the work Lua's scanner does on crafted text, which
//! oso's copy of tree-sitter-lua keeps linear. The crafted nesting of every grammar is
//! `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Property, String, Type,
};
use tree_sitter::{Parser, Point};

use super::Document;
use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::{highlighted, runs};
use crate::language::Language;

type Runs = Vec<(std::string::String, Highlight)>;

#[track_caller]
fn assert_runs(runs: &Runs, expected: &[(&str, Highlight)]) {
    for (part, highlight) in expected {
        assert!(
            runs.iter().any(|(run, h)| run == part && h == highlight),
            "{part:?} as {highlight:?} in {runs:?}"
        );
    }
}

/// The first `part` of `text` is plain throughout.
#[track_caller]
fn assert_plain(document: &Document, text: &str, part: &str) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(classes.iter().all(Option::is_none), "{part:?}: {classes:?}");
}

const LISP: &str = ";;; init.el --- a config  -*- lexical-binding: t -*-\n\
                    (require 'cl-lib)\n\
                    (defvar my-count 0 \"How many.\")\n\
                    (defcustom my-name \"x\" \"A name.\" :type 'string)\n\
                    (defun my/greet (name &optional loud)\n  \
                    \"Greet NAME; say it LOUD.\"\n  \
                    (interactive \"sName: \")\n  \
                    (let ((s (format \"hi %s\" name)))\n    \
                    (when loud (setq s (upcase s)))\n    \
                    (message \"%s\" s)))\n\
                    (defmacro my-with (x &rest body) `(let ((y ,x)) ,@body))\n\
                    (use-package vertico\n  :ensure t\n  :init (vertico-mode 1)\n  \
                    :bind (\"C-c v\" . vertico-next))\n\
                    (with-eval-after-load 'org (add-hook 'org-mode-hook #'visual-line-mode))\n\
                    (setq-local fill-column 80 x ?a y ?\\C-x z 1.5)\n\
                    (provide 'init)\n";

#[test]
fn emacs_lisp_captures() {
    let document = highlighted(Language::Elisp, LISP);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            (
                ";;; init.el --- a config  -*- lexical-binding: t -*-",
                Comment,
            ),
            ("require", Keyword),
            ("cl-lib", Constant),
            ("defvar", Keyword),
            ("my-count", Property),
            ("0", Constant),
            ("\"How many.\"", String),
            ("defcustom", Keyword),
            ("my-name", Property),
            (":type", Constant),
            ("defun", Keyword),
            ("my/greet", Function),
            ("&optional", Type),
            ("\"Greet NAME; say it LOUD.\"", String),
            ("interactive", Keyword),
            ("let", Keyword),
            ("when", Keyword),
            ("setq", Keyword),
            ("defmacro", Keyword),
            ("my-with", Function),
            ("&rest", Type),
            ("use-package", Keyword),
            (":ensure", Constant),
            ("t", Constant),
            ("\"C-c v\"", String),
            ("with-eval-after-load", Keyword),
            ("add-hook", Keyword),
            ("visual-line-mode", Function),
            ("setq-local", Keyword),
            ("?a", Constant),
            ("?\\C-x", Constant),
            ("1.5", Constant),
            ("provide", Keyword),
            ("init", Constant),
        ],
    );
    // A call's head and its arguments are plain, as in Emacs.
    for part in [
        "format",
        "name)))",
        "upcase",
        "message",
        "vertico-mode",
        "fill-column",
    ] {
        assert_plain(&document, LISP, part);
    }
}

#[test]
fn a_lisp_comment_or_string_holds_no_code() {
    let text = "(f \"a (when x) ;\" ; (when y) \"z\"\n b)\n";
    let document = highlighted(Language::Elisp, text);
    assert_runs(
        &runs(&document),
        &[("\"a (when x) ;\"", String), ("; (when y) \"z\"", Comment)],
    );
}

const LUA: &str = "#!/usr/bin/env lua\n\
                   -- Move windows.\n\
                   local M = {}\n\
                   local MAX_COUNT <const> = 10\n\
                   --[[ a block\n  comment ]]\n\
                   local s = [==[long ]] string]==] .. 'q' .. \"d\\n\"\n\
                   local function helper(a, ...)\n  \
                   if a == nil or not a then return false end\n  \
                   for i = 1, #a do\n    if i % 2 == 0 then goto continue end\n    \
                   ::continue::\n  end\n  \
                   while true do break end\n  \
                   repeat a = a - 1 until a <= 0\n  \
                   return select('#', ...)\nend\n\
                   function M.run(self, opts)\n  print(opts.name, self)\n  \
                   hs.alert.show(\"x\")\nend\n\
                   function M:stop() return self.timer:stop() end\n\
                   M.go = function() end\n\
                   return M\n";

#[test]
fn lua_captures() {
    let document = highlighted(Language::Lua, LUA);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            ("#!/usr/bin/env lua", Comment),
            ("-- Move windows.", Comment),
            ("local", Keyword),
            ("MAX_COUNT", Constant),
            ("const", Keyword),
            ("10", Constant),
            // A line break is never highlighted, so a comment is a run a line.
            ("--[[ a block", Comment),
            ("  comment ]]", Comment),
            ("[==[long ]] string]==]", String),
            ("'q'", String),
            ("function", Keyword),
            ("helper", Function),
            ("...", Constant),
            ("if", Keyword),
            ("nil", Constant),
            ("or", Keyword),
            ("not", Keyword),
            ("then", Keyword),
            ("return", Keyword),
            ("false", Constant),
            ("end", Keyword),
            ("for", Keyword),
            ("goto", Keyword),
            ("continue", Constant),
            ("while", Keyword),
            ("true", Constant),
            ("break", Keyword),
            ("repeat", Keyword),
            ("until", Keyword),
            ("select", Function),
            ("run", Function),
            ("self", Keyword),
            ("print", Function),
            ("name", Property),
            ("show", Function),
            ("stop", Function),
            ("go", Function),
        ],
    );
    // A variable, a parameter and an operator are plain.
    assert_plain(&document, LUA, "a == ");
}

/// An unclosed long string or comment runs to the text's end, as Lua reads it (oso's copy of
/// tree-sitter-lua): what follows is not read as code.
#[test]
fn an_unclosed_long_bracket_runs_to_the_end() {
    for (text, class) in [
        ("x = [[open\nlocal y = 1\n", String),
        ("x = [==[open ]] ]=]\nlocal y = 1\n", String),
        ("--[[ open\nlocal y = 1\n", Comment),
    ] {
        let document = highlighted(Language::Lua, text);
        let at = text.find("local").unwrap();
        assert_eq!(document.highlights().at(at), Some(class), "{text:?}");
    }
}

/// A NUL byte is text in a long string or comment, as Lua strings may hold one: oso's copy reads
/// on to the closer, where tree-sitter-lua 0.5.0's scanner stopped its search at a NUL.
#[test]
fn a_nul_byte_does_not_end_a_long_bracket() {
    for (text, part, class) in [
        ("x = [[a\0b]] local y = 1\n", "[[a\0b]]", String),
        (
            "--[==[ a\0b ]==] local y = 1\n",
            "--[==[ a\0b ]==]",
            Comment,
        ),
    ] {
        let document = highlighted(Language::Lua, text);
        let at = text.find(part).unwrap();
        for byte in at..at + part.len() {
            assert_eq!(
                document.highlights().at(byte),
                Some(class),
                "{text:?} at {byte}"
            );
        }
        let local = text.find("local").unwrap();
        assert_eq!(document.highlights().at(local), Some(Keyword), "{text:?}");
    }
}

#[test]
fn lisp_and_lua_fences_take_their_grammars() {
    for tag in ["emacs-lisp", "elisp", "Emacs-Lisp"] {
        let text = format!("Text.\n\n```{tag}\n(setq a :b) ; c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("setq", Keyword), (":b", Constant), ("; c", Comment)],
        );
    }
    for tag in ["lua", "LUA"] {
        let text = format!("Text.\n\n```{tag}\nlocal a = f() -- c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("local", Keyword), ("f", Function), ("-- c", Comment)],
        );
    }
    // `lisp` names no grammar here: Common Lisp is not Emacs Lisp.
    let text = "```lisp\n(setq a 1)\n```\n";
    assert_plain(&highlighted(Language::Markdown, text), text, "setq");
}

/// Lisp and Lua fences are parsed only under the fence cap, as every fence (ADR 0111).
#[test]
fn long_lisp_and_lua_fences_stay_plain() {
    for (tag, line) in [("elisp", "(setq a 1)\n"), ("lua", "local a = 1\n")] {
        let body = line.repeat(MAX_FENCE_BYTES / line.len() + 1);
        let text = format!("```{tag}\n{body}```\n");
        let document = highlighted(Language::Markdown, &text);
        assert_plain(&document, &text, line.trim_end());
    }
}

/// The bytes the lexer reads to parse `text` with `language`, from chunks of 64 bytes: how far
/// its lexing and its external scanner walk in all, which a scanner that searches to the end
/// from every place makes the square of the text's length.
pub(super) fn bytes_read(language: Language, text: &str) -> usize {
    let mut parser = Parser::new();
    parser.set_language(&language.grammar().unwrap()).unwrap();
    let bytes = text.as_bytes();
    let mut read = 0;
    let mut chunk = |at: usize, _: Point| {
        let chunk = &bytes[at.min(bytes.len())..(at + 64).min(bytes.len())];
        read += chunk.len();
        chunk
    };
    parser.parse_with_options(&mut chunk, None, None).unwrap();
    read
}

/// The crafted texts that made tree-sitter-lua 0.5.0's scanner search to the end from every
/// place, 64 KiB each, as an Org block's cap (ADR 0228): oso's copy reads each at most about
/// three times, as it does a plain script twice; tree-sitter-lua 0.5.0 read `@ ` 16,000 times.
#[test]
fn crafted_lua_is_read_a_bounded_number_of_times() {
    const BYTES: usize = 64 << 10;
    let plain = "local x = 1\n".repeat(BYTES / 12);
    let baseline = bytes_read(Language::Lua, &plain) / plain.len();
    for atom in [
        "@ ",
        "[=",
        "::",
        "function(",
        "]= ",
        "--[[ ",
        "[[",
        "--[==[",
        "x=[[a]] ",
        ") ",
    ] {
        let text = atom.repeat(BYTES / atom.len());
        let read = bytes_read(Language::Lua, &text);
        assert!(
            read <= 8 * text.len(),
            "{atom:?}: {read} bytes read for {} (a plain script reads {baseline} times its length)",
            text.len()
        );
    }
}

/// The same for Emacs Lisp's grammar, which has no external scanner.
#[test]
fn crafted_lisp_is_read_a_bounded_number_of_times() {
    const BYTES: usize = 64 << 10;
    for atom in [
        "(", ")", "[", "#(", "\"", "'", "`(,@", "?\\", "#s(", "]= ", ";", "#[", "\\",
    ] {
        let text = atom.repeat(BYTES / atom.len());
        let read = bytes_read(Language::Elisp, &text);
        assert!(read <= 8 * text.len(), "{atom:?}: {read} bytes read");
    }
}

/// oso's change to the scanner leaves a valid script's tree as it was: the long strings and
/// comments of each level, `]]` inside a longer bracket, nested indexes and labels.
#[test]
fn valid_lua_parses_as_before() {
    let text = "-- a line comment\n\
                --[[ a block\ncomment ]]\n\
                --[==[ level two ]] still ]==]\n\
                local s = [[long\nstring]] .. [=[with ]] inside]=]\n\
                local t = { a = 1, [\"k\"] = [[v]], f = function(x) return x[1] end }\n\
                local u = t[ [[k]] ]\n\
                x = a[b[c]]\n\
                print(\"a\" .. 'b', #t, 0x1f, 1e3)\n\
                goto done\n\
                ::done::\n\
                for i = 1, 10 do if i % 2 == 0 then break end end\n\
                local function f(...) return select('#', ...) end\n";
    let mut parser = Parser::new();
    parser
        .set_language(&Language::Lua.grammar().unwrap())
        .unwrap();
    let tree = parser.parse(text, None).unwrap();
    assert!(!tree.root_node().has_error());
    assert_eq!(tree.root_node().to_sexp(), VALID_LUA_TREE);
}

/// The tree tree-sitter-lua 0.5.0 as published gives the text above.
const VALID_LUA_TREE: &str = concat!(
    "(chunk (comment content: (comment_content)) (comment content: (comment_content)) ",
    "(comment content: (comment_content)) local_declaration: (variable_declaration ",
    "(assignment_statement (variable_list name: (identifier)) (expression_list value: ",
    "(binary_expression left: (string content: (string_content)) right: (string content: ",
    "(string_content)))))) local_declaration: (variable_declaration (assignment_statement ",
    "(variable_list name: (identifier)) (expression_list value: (table_constructor (field ",
    "name: (identifier) value: (number)) (field name: (string content: (string_content)) ",
    "value: (string content: (string_content))) (field name: (identifier) value: ",
    "(function_definition parameters: (parameters name: (identifier)) body: (block ",
    "(return_statement (expression_list (bracket_index_expression table: (identifier) ",
    "field: (number))))))))))) local_declaration: (variable_declaration ",
    "(assignment_statement (variable_list name: (identifier)) (expression_list value: ",
    "(bracket_index_expression table: (identifier) field: (string content: ",
    "(string_content)))))) (assignment_statement (variable_list name: (identifier)) ",
    "(expression_list value: (bracket_index_expression table: (identifier) field: ",
    "(bracket_index_expression table: (identifier) field: (identifier))))) (function_call ",
    "name: (identifier) arguments: (arguments (binary_expression left: (string content: ",
    "(string_content)) right: (string content: (string_content))) (unary_expression ",
    "operand: (identifier)) (number) (number))) (goto_statement (identifier)) ",
    "(label_statement (identifier)) (for_statement clause: (for_numeric_clause name: ",
    "(identifier) start: (number) end: (number)) body: (block (if_statement condition: ",
    "(binary_expression left: (binary_expression left: (identifier) right: (number)) right: ",
    "(number)) consequence: (block (break_statement))))) local_declaration: ",
    "(function_declaration name: (identifier) parameters: (parameters (vararg_expression)) ",
    "body: (block (return_statement (expression_list (function_call name: (identifier) ",
    "arguments: (arguments (string content: (string_content)) (vararg_expression))))))))",
);
