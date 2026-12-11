//! Which pictures image-mode shows, by a file's extension or its leading bytes (ADR 0231). The
//! bytes are only compared; the view helper reads the file again and decides.
//!
//! Must not depend on: `editor`, `window` or `command`.

/// The extensions of pictures oso shows in image-mode on every system (ADR 0231).
const IMAGE_EXTENSIONS: [(&str, ImageFormat); 7] = [
    ("png", ImageFormat::Png),
    ("jpg", ImageFormat::Jpeg),
    ("jpeg", ImageFormat::Jpeg),
    ("gif", ImageFormat::Gif),
    ("webp", ImageFormat::Webp),
    ("bmp", ImageFormat::Bmp),
    ("svg", ImageFormat::Svg),
];

/// The extensions of pictures only macOS's own decoders read (ADR 0231).
const SYSTEM_IMAGE_EXTENSIONS: [(&str, ImageFormat); 4] = [
    ("heic", ImageFormat::Heic),
    ("heif", ImageFormat::Heic),
    ("tif", ImageFormat::Tiff),
    ("tiff", ImageFormat::Tiff),
];

/// What kind of picture an image-mode buffer holds, by its file's name or its leading bytes
/// (ADR 0231). The view helper reads the bytes again and decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Svg,
    Heic,
    Tiff,
}

impl ImageFormat {
    /// Its name as Emacs's `image-type` gives it, which the modeline shows: `Image[png]`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Svg => "svg",
            Self::Heic => "heic",
            Self::Tiff => "tiff",
        }
    }

    /// The format a file's leading bytes say, of the four the ADR opens a file of any name as:
    /// PNG, JPEG, GIF and WebP.
    pub fn of_leading_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    /// The format a file's extension names, ignoring ASCII case: HEIC, HEIF and TIFF only on
    /// macOS, where its decoders read them.
    pub(super) fn of_extension(extension: &str) -> Option<Self> {
        let system: &[(&str, Self)] = if cfg!(target_os = "macos") {
            &SYSTEM_IMAGE_EXTENSIONS
        } else {
            &[]
        };
        IMAGE_EXTENSIONS
            .iter()
            .chain(system)
            .find(|(known, _)| extension.eq_ignore_ascii_case(known))
            .map(|&(_, format)| format)
    }
}

/// What the modeline calls image-mode with a picture of `format`, as Emacs's image-mode names
/// itself, with its `image-type`.
pub(super) fn name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "Image[png]",
        ImageFormat::Jpeg => "Image[jpeg]",
        ImageFormat::Gif => "Image[gif]",
        ImageFormat::Webp => "Image[webp]",
        ImageFormat::Bmp => "Image[bmp]",
        ImageFormat::Svg => "Image[svg]",
        ImageFormat::Heic => "Image[heic]",
        ImageFormat::Tiff => "Image[tiff]",
    }
}
