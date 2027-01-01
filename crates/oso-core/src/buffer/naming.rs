//! A buffer's name and path as the editor changes them: the names that tell files with one
//! name apart, a write under a new name, the project the file is in, and the directory it
//! stands in (ADR 0087, ADR 0088, ADR 0114, ADR 0141).
//!
//! Must not depend on: `editor`.

use std::path::{Path, PathBuf};

use super::mode::by_text;
use super::{Buffer, ImageFormat, Mode};
use crate::project::ProjectId;
use crate::sum_tree::Bias;

impl Buffer {
    /// Renames the buffer, as the editor tells buffers of files with one name apart.
    pub(crate) fn set_name(&mut self, name: String) {
        if self.name != name {
            self.name = name;
            self.naming = self.naming.wrapping_add(1);
        }
    }

    /// Makes the buffer visit `path`, as a write under a new name does. What was known of
    /// the old file goes: its baseline, its own spelling, its project and what a save found
    /// there. The new name gives the mode, as a visit does (ADR 0111).
    pub(crate) fn set_path(&mut self, path: PathBuf) {
        // A name never gives the copies' modes, and an internal buffer is never written.
        self.set_mode(Mode::for_path(&path));
        self.path = Some(path);
        self.baseline = None;
        self.own_spelling = None;
        self.project = None;
        self.changed_on_disk = false;
        self.save_over = None;
        self.naming = self.naming.wrapping_add(1);
    }

    /// Makes the buffer visit its file at `path`, where it was moved (ADR 0134): its text, edits
    /// and baseline stay, the baseline at the new place, and it is judged by its new name,
    /// never less secret than before. Its project is looked for again.
    pub(crate) fn moved_to(&mut self, path: PathBuf) {
        let stricter = crate::secret::judge_name(&path).is_withheld();
        if let Some(baseline) = self.baseline.as_mut() {
            baseline.location.clone_from(&path);
        }
        self.path = Some(path);
        self.own_spelling = None;
        self.project = None;
        self.naming = self.naming.wrapping_add(1);
        if stricter {
            self.judge_moved_secret();
        }
    }

    /// The mode its file gives it: its name's, as [`Mode::for_path`] gives it, and for a name
    /// with no extension that gives Fundamental, the one its first line named an interpreter of
    /// ([`Mode::for_interpreter`]) when its text was all in and judged ordinary (ADR 0192). A
    /// name that still gives Fundamental gives image-mode when the file's leading bytes say
    /// PNG, JPEG, GIF or WebP, read when its text was all in and judged ordinary (ADR 0231), and
    /// diff mode when its first lines say a unified diff, read so too (ADR 0334), and XML mode
    /// when it starts with an XML declaration (ADR 0362). A `.m` file whose start says another language
    /// than Objective-C is Fundamental, and a `.h` file whose start is Objective-C's is that (ADR 0364); a `.pl` file whose start is
    /// Prolog's is Fundamental, and a `.t` file whose start is Perl's is that (ADR 0391).
    /// A buffer that may hold secrets shows no hint of its text in its mode, which agents see; and an edit of
    /// the line, which an agent can make, changes nothing until a write under a new name.
    /// Fundamental with no file.
    pub fn file_mode(&self) -> Mode {
        let Some(path) = self.path.as_deref() else {
            return Mode::Fundamental;
        };
        let mode = self
            .interpreter()
            .map_or_else(|| Mode::for_path(path), super::mode::mode_of_interpreter);
        match self.leading {
            Some(leading)
                if (mode == Mode::Fundamental || by_text::head_max(path).is_some())
                    && self.is_ordinary() =>
            {
                leading
            }
            _ => mode,
        }
    }

    /// The interpreter its first line named, of those that give a mode (`bash`, `sh`, `dash`,
    /// `ksh`, `zsh`, `ruby`, `jruby` and `truffleruby`), where that line gives
    /// [`Self::file_mode`]: read when its text was all in, for a file whose name has no extension
    /// and gives Fundamental, judged ordinary then and now. A server may skip some, as
    /// bash-language-server zsh's (ADR 0192, Q5).
    pub fn interpreter(&self) -> Option<&'static str> {
        self.shebang.filter(|_| self.may_take_shebang())
    }

    /// Whether it shows as a picture, in image-mode (ADR 0231): read-only, with no line numbers.
    pub fn is_image(&self) -> bool {
        matches!(self.mode, Mode::Image(_))
    }

    /// Whether it shows a PDF's pages, in pdf-view-mode (ADR 0231, step 5): read-only, with no
    /// line numbers.
    pub fn is_pdf(&self) -> bool {
        self.mode == Mode::Pdf
    }

    /// Whether its windows draw what the view helper makes of its file, a picture or a PDF's
    /// page, in place of its text (ADR 0231).
    pub fn is_viewed(&self) -> bool {
        self.is_image() || self.is_pdf()
    }

    /// The picture whose file it shows as text after `C-c C-c` in image-mode, as Emacs's
    /// `image-minor-mode` marks it, so that `C-c C-c` shows it as a picture again; any mode set
    /// since forgets it (ADR 0231, step 4b-2).
    pub fn picture_as_text(&self) -> Option<ImageFormat> {
        self.picture_as_text
    }

    /// Marks it as showing `format`'s picture as text, once its mode is set to show it so.
    pub(crate) fn mark_picture_as_text(&mut self, format: ImageFormat) {
        self.picture_as_text = Some(format);
    }

    /// Reads which interpreter its first line names, once its text is all in, where a shebang
    /// may give its mode, and which picture its leading bytes say, for a file judged ordinary;
    /// otherwise forgets them. At most 129 bytes of the text are read, and of a `.m`, a `.pl` or a `.t` file
    /// 4 KiB, of a `.h` file 16 KiB.
    pub(crate) fn read_shebang(&mut self) {
        let mut line = [0; super::mode::FIRST_LINE_MAX + 1];
        self.shebang = (self.loading.is_none() && self.may_take_shebang())
            .then(|| super::mode::first_line(&self.text, &mut line))
            .flatten()
            .and_then(super::mode::interpreter);
        let judged = self.loading.is_none() && self.path.is_some() && self.is_ordinary();
        let leading = if judged {
            self.leading_bytes()
        } else {
            Vec::new()
        };
        let path = self.path.as_deref().filter(|_| judged);
        if let Some((path, max)) = path.and_then(|path| Some((path, by_text::head_max(path)?))) {
            self.leading = by_text::mode_of_head(path, &self.start_of_text(max));
            return;
        }
        self.leading = match ImageFormat::of_leading_bytes(&leading) {
            Some(format) => Some(Mode::Image(format)),
            None if leading.starts_with(b"%PDF-") => Some(Mode::Pdf),
            None if starts_as_xml(&leading) => Some(Mode::Xml),
            None => (judged && self.starts_as_diff()).then_some(Mode::Diff),
        };
    }

    /// The start of its text, at most `max` bytes.
    fn start_of_text(&self, max: usize) -> String {
        let end = (self.text).clip_offset(max.min(self.text.len()), Bias::Left);
        self.text.chunks_in_range(0..end).collect()
    }

    /// Whether its first two lines say it is a unified diff (ADR 0334), read up to
    /// [`crate::diff::HEAD`] bytes each.
    fn starts_as_diff(&self) -> bool {
        let (mut first, mut second) = (String::new(), String::new());
        crate::diff::head_into(&self.text, 0, &mut first);
        if self.text.max_point().row > 0 {
            crate::diff::head_into(&self.text, 1, &mut second);
        }
        crate::diff::looks_like_diff(&first, &second)
    }

    fn is_ordinary(&self) -> bool {
        self.verdict() == crate::secret::Verdict::Ordinary
    }

    /// The file's first 12 bytes, or fewer, as they were on disk: the text's, with each U+FFFD
    /// that stands for an invalid byte given back as that byte.
    fn leading_bytes(&self) -> Vec<u8> {
        const WANTED: usize = 12;
        // Each byte is at most one U+FFFD, three bytes of the text.
        let end = self.text.len().min(WANTED * 3);
        let mut head = String::new();
        for chunk in self.text.chunks_in_range(0..end) {
            head.push_str(chunk);
        }
        let mut bytes = Vec::with_capacity(WANTED);
        for (offset, ch) in head.char_indices() {
            if bytes.len() >= WANTED {
                break;
            }
            match self.invalid_bytes().get(offset) {
                Some(byte) if ch == char::REPLACEMENT_CHARACTER => bytes.push(byte),
                _ => bytes.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        bytes.truncate(WANTED);
        bytes
    }

    /// Whether a shebang may give its mode (ADR 0192): it visits a file whose name has no
    /// extension and gives Fundamental (`bin/setup`, a git hook; not `notes.txt`, the author's
    /// choice), and it is judged ordinary.
    fn may_take_shebang(&self) -> bool {
        self.path.as_deref().is_some_and(|path| {
            path.extension().is_none() && Mode::for_path(path) == Mode::Fundamental
        }) && self.is_ordinary()
    }

    /// Changes whenever the name or the path does.
    pub fn naming(&self) -> u32 {
        self.naming
    }

    /// The project its file is in, once the host has found it. A buffer with no file, or a
    /// file in no project, has none.
    pub fn project(&self) -> Option<ProjectId> {
        self.project
    }

    pub(crate) fn set_project(&mut self, project: Option<ProjectId>) {
        self.project = project;
    }

    /// The directory it stands in when no file, listing or project says one, if it has one of
    /// its own (ADR 0141).
    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    pub(crate) fn set_directory(&mut self, directory: Option<PathBuf>) {
        self.directory = directory;
    }

    /// The directory its terminal's program last said it is in, which only a prompt for a path
    /// starts at (ADR 0141).
    pub(crate) fn reported_directory(&self) -> Option<&Path> {
        self.reported_directory.as_deref()
    }

    pub(crate) fn set_reported_directory(&mut self, directory: PathBuf) {
        self.reported_directory = Some(directory);
    }
}

/// Whether a file that starts with `leading` starts with an XML declaration (ADR 0362): `<?xml` and a blank, not
/// another instruction such as `<?xml-stylesheet`.
fn starts_as_xml(leading: &[u8]) -> bool {
    (leading.strip_prefix(b"<?xml"))
        .and_then(<[u8]>::first)
        .is_some_and(u8::is_ascii_whitespace)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::buffer::{Buffer, ImageFormat, Mode};
    use crate::display_map::TabWidth;
    use crate::load::decode_all;

    /// A buffer visiting `path` that loaded `text`, judged by its path if `judged`.
    fn loaded(path: &str, text: &str, judged: bool) -> Buffer {
        let path = PathBuf::from(path);
        let mut buffer = Buffer::visiting(path.clone());
        if judged {
            buffer.judge_secret(Some(&[path]));
        }
        buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
        buffer
    }

    fn loaded_bytes(path: &str, bytes: &[u8], judged: bool) -> Buffer {
        let path = PathBuf::from(path);
        let mut buffer = Buffer::visiting(path.clone());
        if judged {
            buffer.judge_secret(Some(&[path]));
        }
        buffer.apply_load(decode_all(bytes, TabWidth::default()));
        buffer
    }

    /// ADR 0231: a file whose name gives no mode opens in image-mode when its leading bytes
    /// say a picture, its invalid bytes read back as they were on disk.
    #[test]
    fn a_file_named_for_no_mode_whose_bytes_say_a_picture_takes_image_mode() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0";
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
        let mode =
            |path: &str, bytes: &[u8], judged: bool| loaded_bytes(path, bytes, judged).file_mode();
        assert_eq!(mode("/p/shot", png, true), Mode::Image(ImageFormat::Png));
        assert_eq!(
            mode("/p/a.txt", &jpeg, true),
            Mode::Image(ImageFormat::Jpeg)
        );
        assert_eq!(mode("/p/shot", png, false), Mode::Fundamental, "unjudged");
        assert_eq!(
            mode("/p/.ssh/shot", png, true),
            Mode::Fundamental,
            "may hold secrets"
        );
        assert_eq!(
            mode("/p/a.rs", png, true),
            Mode::Rust,
            "the name decides first"
        );
        assert_eq!(mode("/p/shot", b"plain text\n", true), Mode::Fundamental);
    }

    #[test]
    fn a_dot_m_file_is_objective_cs_unless_its_text_says_another_language() {
        let of = |path: &str, text: &str, judged: bool| loaded(path, text, judged).file_mode();
        for text in [
            "",
            "#import <Foundation/Foundation.h>\n",
            "// a\n%\n",
            "\n@implementation A\n@end\n",
            "int main(void) {\n  return 5 % 3;\n}\n",
            // A comment before the words of another language.
            "/*\n(* a *)\n*/\n",
            "functional();\n",
            "% a\n#import <A.h>\n",
        ] {
            assert_eq!(of("/p/a.m", text, true), Mode::ObjectiveC, "{text:?}");
        }
        for text in [
            "% Adds.\nx = 1;\n",
            "function y = add(a)\ny = a;\n",
            "function [y, z] = add(a)\n",
            "classdef Tide < handle\nend\n",
            ":- module hello.\n",
            "(* ::Package:: *)\n",
            "\n\n  % a\n",
        ] {
            assert_eq!(of("/p/a.m", text, true), Mode::Fundamental, "{text:?}");
            // An Objective-C++ file is that alone, and the mode of one that may hold secrets says
            // nothing of its text.
            assert_eq!(of("/p/a.mm", text, true), Mode::ObjectiveC, "{text:?}");
            assert_eq!(of("/p/a.m", text, false), Mode::ObjectiveC, "unjudged");
            assert_eq!(of("/p/.ssh/a.m", text, true), Mode::ObjectiveC, "secret");
        }
        // What is far down is not read.
        let far = format!("{}% a\n", "x\n".repeat(4096));
        assert_eq!(of("/p/a.m", &far, true), Mode::ObjectiveC);
        assert_eq!(of("/p/a.m", &"é".repeat(5000), true), Mode::ObjectiveC);
    }

    #[test]
    fn a_header_is_objective_cs_when_its_text_says_so() {
        let of = |path: &str, text: &str, judged: bool| loaded(path, text, judged).file_mode();
        let far = |lines: usize| format!("{}@class A;\n", "int a;\n".repeat(lines));
        for text in [
            "#import <Foundation/Foundation.h>\n",
            "/* a\n * b */\n\n@class Tide, Port;\n",
            "#ifdef __OBJC__\n  @import Foundation;\n#endif\n",
            "#include <a.h>\r\nNS_ASSUME_NONNULL_BEGIN\r\n",
            "@interface Tide (Port)\n",
            "char *a = \"/*\";\n@protocol Port;\n",
            "/* a */ // /*\n@protocol Port\n",
            "/* a\n*/ @interface Tide\n",
            &far(2000),
        ] {
            assert_eq!(of("/p/a.h", text, true), Mode::ObjectiveC, "{text:?}");
            // Any other name of a header is C++'s, and the mode of one that may hold secrets says
            // nothing of its text.
            assert_eq!(of("/p/a.hpp", text, true), Mode::Cpp, "{text:?}");
            assert_eq!(of("/p/a.h", text, false), Mode::Cpp, "unjudged");
            assert_eq!(of("/p/.ssh/a.h", text, true), Mode::Cpp, "secret");
        }
        for text in [
            "",
            "#include <stdio.h>\nint a(void);\n",
            "class A {};\n",
            // A comment that tells of a class.
            "/**\n@class A\n  @interface B\n*/\nclass A;\n",
            "int a; /* b\n#import <A.h>\n*/\n",
            "// @class A\n",
            "#important\n@classes\nNS_ASSUME_NONNULL_BEGINS\n",
            "int a; @class B;\n",
            &far(4000),
        ] {
            assert_eq!(of("/p/a.h", text, true), Mode::Cpp, "{text:?}");
        }
        assert_eq!(of("/p/a.h", &"é".repeat(9000), true), Mode::Cpp);
        // One long line costs its length.
        for piece in ["/*", "\"", "/", "\\", "/**/", "@class"] {
            let text = format!("x{}", piece.repeat(20_000));
            assert_eq!(of("/p/a.h", &text, true), Mode::Cpp, "{piece:?}");
        }
    }

    #[test]
    fn a_file_named_for_no_mode_that_starts_with_an_xml_declaration_takes_xml_mode() {
        let xml = "<?xml version=\"1.0\"?>\n<a/>\n";
        let of = |path: &str, text: &str, judged: bool| loaded(path, text, judged).file_mode();
        for path in ["/p/web.config", "/p/.classpath", "/p/feed"] {
            assert_eq!(of(path, xml, true), Mode::Xml, "{path}");
        }
        // A byte order mark is no part of the text.
        let marked = format!("\u{feff}{xml}");
        assert_eq!(of("/p/web.config", &marked, true), Mode::Xml);
        // The name comes first.
        assert_eq!(of("/p/a.html", xml, true), Mode::Html);
        for text in [
            "<a/>\n",
            " <?xml version=\"1.0\"?>",
            "<?xml-stylesheet href=\"a\"?>",
            "<?xml",
        ] {
            assert_eq!(of("/p/web.config", text, true), Mode::Fundamental, "{text}");
        }
        // A file that may hold secrets shows no hint of its text.
        assert_eq!(of("/p/web.config", xml, false), Mode::Fundamental);
    }

    /// ADR 0334: a file whose name gives no mode opens in diff mode when its first lines say a
    /// unified diff; a name that gives one decides first, and a file that may hold secrets keeps
    /// Fundamental.
    #[test]
    fn a_file_named_for_no_mode_whose_first_lines_say_a_diff_takes_diff_mode() {
        let git = b"diff --git a/x b/x\nindex 1..2 100644\n";
        let plain = b"--- a.c\t2026-12-21\n+++ b.c\t2026-12-21\n@@ -1 +1 @@\n";
        let mode =
            |path: &str, bytes: &[u8], judged: bool| loaded_bytes(path, bytes, judged).file_mode();
        assert_eq!(mode("/p/changes.txt", git, true), Mode::Diff);
        assert_eq!(mode("/p/out", plain, true), Mode::Diff);
        assert_eq!(mode("/p/fix.diff", b"notes\n", true), Mode::Diff);
        assert_eq!(mode("/p/out", git, false), Mode::Fundamental, "unjudged");
        assert_eq!(
            mode("/p/.ssh/out", git, true),
            Mode::Fundamental,
            "may hold secrets"
        );
        assert_eq!(
            mode("/p/a.md", git, true),
            Mode::Markdown,
            "the name decides first"
        );
        assert_eq!(
            mode("/p/out", b"--- \nnot a diff\n", true),
            Mode::Fundamental
        );
    }

    /// ADR 0231, step 5: so does a PDF's, in pdf-view-mode, read-only.
    #[test]
    fn a_file_named_for_no_mode_whose_bytes_say_a_pdf_takes_pdf_view_mode() {
        let pdf = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n";
        let mode =
            |path: &str, bytes: &[u8], judged: bool| loaded_bytes(path, bytes, judged).file_mode();
        assert_eq!(mode("/p/download", pdf, true), Mode::Pdf);
        assert_eq!(
            mode("/p/download", pdf, false),
            Mode::Fundamental,
            "unjudged"
        );
        assert_eq!(
            mode("/p/a.rs", pdf, true),
            Mode::Rust,
            "the name decides first"
        );
        assert_eq!(
            mode("/p/notes", b"%PDF is a format\n", true),
            Mode::Fundamental
        );
        let buffer = loaded_bytes("/p/a.pdf", pdf, true);
        assert!(buffer.is_pdf() && buffer.is_viewed());
        assert_eq!(buffer.read_only(), Some(crate::buffer::ReadOnly::Pdf));
    }

    /// ADR 0231: a picture's file, binary as nearly every one is, is read-only for image-mode,
    /// which says what it is, and for loading while it loads.
    #[test]
    fn a_binary_picture_is_read_only_as_an_image() {
        let mut buffer = loaded_bytes("/p/a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", true);
        assert!(buffer.file_info().binary);
        assert_eq!(buffer.read_only(), Some(crate::buffer::ReadOnly::Image));
        let mut text = loaded_bytes("/p/a.svg", b"<svg/>", true);
        assert_eq!(text.read_only(), Some(crate::buffer::ReadOnly::Image));
        assert!(buffer.set_mode(Mode::Fundamental));
        assert_eq!(buffer.read_only(), Some(crate::buffer::ReadOnly::Binary));
        assert!(text.set_mode(Mode::Fundamental));
        assert_eq!(text.read_only(), None);
    }

    #[test]
    fn a_file_named_for_no_mode_takes_its_shebang_once_judged_ordinary() {
        let script = "#!/usr/bin/env bash\necho hi\n";
        assert_eq!(loaded("/p/bin/setup", script, true).file_mode(), Mode::Bash);
        assert_eq!(
            loaded("/p/bin/console", "#!/usr/bin/env ruby\r\n", true).file_mode(),
            Mode::Ruby
        );
        assert_eq!(
            loaded("/p/bin/setup", script, false).file_mode(),
            Mode::Fundamental,
            "unjudged"
        );
        assert_eq!(
            loaded("/p/notes.md", script, true).file_mode(),
            Mode::Markdown,
            "by name"
        );
        assert_eq!(
            loaded("/p/a.rs", "#!/bin/sh\n", true).file_mode(),
            Mode::Rust
        );
        assert_eq!(
            loaded("/p/bin/run", "#!/usr/bin/env python3\n", true).file_mode(),
            Mode::Python
        );
        assert_eq!(
            loaded("/p/bin/run", "#!/usr/bin/env awk\n", true).file_mode(),
            Mode::Fundamental
        );
        assert_eq!(
            loaded("/p/bin/run", "echo\n#!/bin/sh\n", true).file_mode(),
            Mode::Fundamental
        );
        assert_eq!(
            Buffer::from_text("a", script).file_mode(),
            Mode::Fundamental,
            "no file"
        );
    }

    #[test]
    fn the_interpreter_is_named_where_the_shebang_gives_the_mode() {
        let zsh = "#!/usr/bin/env zsh\n";
        assert_eq!(
            loaded("/p/bin/prompt", zsh, true).interpreter(),
            Some("zsh")
        );
        assert_eq!(loaded("/p/bin/prompt", zsh, true).file_mode(), Mode::Bash);
        assert_eq!(
            loaded("/p/bin/up", "#!/bin/bash5\n", true).interpreter(),
            Some("bash")
        );
        assert_eq!(
            loaded("/p/run.sh", zsh, true).interpreter(),
            None,
            "by name"
        );
        assert_eq!(
            loaded("/p/bin/prompt", zsh, false).interpreter(),
            None,
            "unjudged"
        );
        assert_eq!(
            loaded("/p/credentials", zsh, true).interpreter(),
            None,
            "secret"
        );
        assert_eq!(
            loaded("/p/bin/run", "#!/usr/bin/awk\n", true).interpreter(),
            None
        );
        // A name with an extension goes by its name alone, one oso knows or not (the author's
        // choice).
        for name in ["/p/notes.txt", "/p/x.awk", "/p/a.conf", "/p/run.sh-old"] {
            let script = loaded(name, zsh, true);
            assert_eq!(script.interpreter(), None, "{name}");
            assert_eq!(script.file_mode(), Mode::Fundamental, "{name}");
        }
        let dotted = loaded("/p/.hooks", "#!/bin/sh\n", true);
        assert_eq!(
            dotted.file_mode(),
            Mode::Bash,
            "a dot name has no extension"
        );
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_keeps_fundamental() {
        let script = "#!/bin/sh\nexport TOKEN=x\n";
        assert_eq!(
            loaded("/p/credentials", script, true).file_mode(),
            Mode::Fundamental
        );
        assert_eq!(
            loaded("/p/.ssh/rc", script, true).file_mode(),
            Mode::Fundamental
        );
        let mut unresolved = Buffer::visiting(PathBuf::from("/p/run"));
        unresolved.judge_unresolved(&[]);
        unresolved.apply_load(decode_all(script.as_bytes(), TabWidth::default()));
        assert_eq!(unresolved.file_mode(), Mode::Fundamental, "unresolved");
        let mut yanked = loaded("/p/run", script, true);
        yanked.treat_as_secret();
        assert_eq!(yanked.file_mode(), Mode::Fundamental, "a secret yanked in");
    }
}
