//! Why a buffer cannot be edited, as [`super::Buffer::read_only`] says, and why its text is
//! withheld, as [`super::Buffer::why_withheld`] does.
//!
//! Must not depend on: `window`, `editor` or `command`.

use super::{Verdict, WhyWithheld};
use crate::decode::Encoding;

/// Why a buffer cannot be edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadOnly {
    /// The file is still loading.
    Loading,
    /// The file is in Shift_JIS or EUC-JP, which oso reads and cannot write yet (ADR 0384, step 8).
    Encoding,
    /// The file has invalid UTF-8, shown as `\xNN`. It can never be saved.
    InvalidUtf8,
    /// The file is binary (a NUL byte in its first 8 KB). It can never be
    /// saved.
    Binary,
    /// The editor keeps this buffer for itself, and only the editor changes it.
    Internal,
    /// A terminal's buffer, whose screen is its program's (ADR 0120).
    Terminal,
    /// A web page's buffer, whose text is what oso says of the page (ADR 0206).
    Page,
    /// Outside the parts that take typing: a listing's names while they are edited (ADR 0134).
    Field,
    /// A picture's file shown in image-mode, whose window draws the picture (ADR 0231): its
    /// text is the file's own, which an SVG's would be, and is not edited under the picture.
    Image,
    /// A PDF's file shown in pdf-view-mode, whose window draws its page (ADR 0231, step 5).
    Pdf,
    /// A unified diff in diff mode, until `C-x C-q` lets it take typing (ADR 0334). Unlike the
    /// others, it does not keep a save from writing what was typed before.
    Diff,
}

impl super::Buffer {
    /// Why the buffer cannot be edited, if it cannot. A reason that lasts
    /// wins over loading.
    pub fn read_only(&self) -> Option<ReadOnly> {
        if self.terminal {
            Some(ReadOnly::Terminal)
        } else if self.page {
            Some(ReadOnly::Page)
        } else if self.internal && !self.takes_typing && self.fields.is_none() {
            Some(ReadOnly::Internal)
        } else if self.is_viewed() && self.loading.is_none() {
            // Before binary: nearly every picture's or PDF's file is, and its mode is the reason
            // that tells the person and agents what the buffer is (ADR 0231).
            Some(self.viewed_read_only())
        } else if self.info.binary {
            Some(ReadOnly::Binary)
        } else if self.info.encoding != Encoding::Utf8 {
            Some(ReadOnly::Encoding)
        } else if !self.invalid_bytes().is_empty() {
            Some(ReadOnly::InvalidUtf8)
        } else if self.mode == super::Mode::Diff
            && !self.diff_takes_typing
            && self.waited_by().is_none()
        {
            Some(ReadOnly::Diff)
        } else if self.loading.is_some() {
            Some(ReadOnly::Loading)
        } else {
            None
        }
    }

    /// Why the text is withheld, exactly while [`Self::is_secret`] is true.
    pub fn why_withheld(&self) -> Option<WhyWithheld> {
        let loading = self.verdict() == Verdict::Unjudged && self.loading.is_some();
        self.is_secret().then_some(match loading {
            true => WhyWithheld::Loading,
            false => WhyWithheld::Secret,
        })
    }

    /// Whether a diff takes typing, as `C-x C-q` lets it (ADR 0334): false in any other mode.
    pub fn diff_takes_typing(&self) -> bool {
        self.mode == super::Mode::Diff && self.diff_takes_typing
    }

    /// Lets a diff take typing, or makes it read-only again (ADR 0334). Nothing in another mode.
    pub fn set_diff_takes_typing(&mut self, on: bool) {
        self.diff_takes_typing = on && self.mode == super::Mode::Diff;
    }

    /// Why a buffer whose window draws its file cannot be edited: a picture's or a PDF's.
    pub(super) fn viewed_read_only(&self) -> ReadOnly {
        if self.is_pdf() {
            ReadOnly::Pdf
        } else {
            ReadOnly::Image
        }
    }
}

impl ReadOnly {
    /// `"loading"`, `"encoding"`, `"invalid-utf8"`, `"binary"`, `"internal"`, `"terminal"`, `"page"`,
    /// `"field"`, `"image"`, `"pdf"` or `"diff"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Encoding => "encoding",
            Self::InvalidUtf8 => "invalid-utf8",
            Self::Binary => "binary",
            Self::Internal => "internal",
            Self::Terminal => "terminal",
            Self::Page => "page",
            Self::Field => "field",
            Self::Image => "image",
            Self::Pdf => "pdf",
            Self::Diff => "diff",
        }
    }
}
