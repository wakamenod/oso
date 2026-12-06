//! What a file holds, by its first bytes, never by its name (ADR 0231).
//!
//! Must not depend on: `decode`, `serve` or a decoder; it only looks at bytes.

use oso_view::message::Format;

/// The format `bytes` start as, if the helper may read it.
pub(crate) fn format(bytes: &[u8]) -> Option<Format> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if starts(b"\xff\xd8\xff") {
        Some(Format::Jpeg)
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some(Format::Gif)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(Format::Webp)
    } else if starts(b"BM") {
        Some(Format::Bmp)
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        Some(Format::Tiff)
    } else if is_heif(bytes) {
        Some(Format::Heic)
    } else if is_svg(bytes) {
        Some(Format::Svg)
    } else {
        None
    }
}

/// A PDF: `%PDF-` within its first KiB, where readers look for it. Only the PDF role reads
/// it, which is macOS's alone, as `pdf` is (ADR 0231).
#[cfg(target_os = "macos")]
pub(crate) fn is_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|window| window == b"%PDF-")
}

/// An ISO media file whose major brand is one of HEIF's.
fn is_heif(bytes: &[u8]) -> bool {
    const BRANDS: [&[u8; 4]; 6] = [b"heic", b"heix", b"hevc", b"heif", b"mif1", b"msf1"];
    bytes.get(4..8) == Some(b"ftyp")
        && bytes
            .get(8..12)
            .is_some_and(|brand| BRANDS.iter().any(|b| b[..] == *brand))
}

/// Text whose first element, past a byte order mark, a declaration, comments and a doctype,
/// is `<svg`, within its first 4 KiB.
fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    let head = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let Ok(text) = std::str::from_utf8(head)
        .or_else(|error| std::str::from_utf8(&head[..error.valid_up_to()]))
    else {
        return false;
    };
    let mut rest = text.trim_start();
    loop {
        if rest.starts_with("<svg") {
            return true;
        }
        let skipped = if let Some(after) = rest.strip_prefix("<?") {
            after.find("?>").map(|end| &after[end + 2..])
        } else if let Some(after) = rest.strip_prefix("<!--") {
            after.find("-->").map(|end| &after[end + 3..])
        } else if let Some(after) = rest.strip_prefix("<!") {
            after.find('>').map(|end| &after[end + 1..])
        } else {
            None
        };
        match skipped {
            Some(after) => rest = after.trim_start(),
            None => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_view::message::Format;

    use super::format;

    #[test]
    fn each_format_is_known_by_its_bytes() {
        assert_eq!(format(b"\x89PNG\r\n\x1a\nrest"), Some(Format::Png));
        assert_eq!(format(b"\xff\xd8\xff\xe0"), Some(Format::Jpeg));
        assert_eq!(format(b"GIF89a..."), Some(Format::Gif));
        assert_eq!(format(b"RIFF\0\0\0\0WEBPVP8 "), Some(Format::Webp));
        assert_eq!(format(b"BM...."), Some(Format::Bmp));
        assert_eq!(format(b"II*\0...."), Some(Format::Tiff));
        assert_eq!(format(b"\0\0\0\x18ftypheic\0\0"), Some(Format::Heic));
        assert_eq!(format(b"\0\0\0\x18ftypmp42\0\0"), None, "a video");
        assert_eq!(format(b"%PDF-1.7\n"), None, "a PDF is no picture");
        assert_eq!(
            format(b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<!DOCTYPE svg>\n<svg/>"),
            Some(Format::Svg)
        );
        assert_eq!(format(b"<html><svg/></html>"), None, "an SVG inside a page");
        assert_eq!(format(b"hello"), None);
        assert_eq!(format(b""), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_pdf_is_known_by_its_mark_within_its_first_kib() {
        use super::is_pdf;
        assert!(is_pdf(b"%PDF-1.7\n"));
        let mut late = vec![b' '; 1000];
        late.extend_from_slice(b"%PDF-1.4");
        assert!(is_pdf(&late), "after other bytes, as readers allow");
        let mut too_late = vec![b' '; 1024];
        too_late.extend_from_slice(b"%PDF-1.4");
        assert!(!is_pdf(&too_late));
        assert!(!is_pdf(b"\x89PNG\r\n\x1a\n"));
    }
}
