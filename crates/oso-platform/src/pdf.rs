//! A PDF through the system's CoreGraphics and PDFKit, for the view helper's PDF role (ADR 0231,
//! step 5). On macOS, with the `view-decoders` feature, which only the view helper turns on: it
//! runs inside the helper's fonts sandbox, never in oso's own process.
//!
//! Must not depend on: the window layer, `text`, `image` or `image_io`; it reads a PDF and
//! writes pixels and lists.
//!
//! - [`warm_up`] draws, and reads the outline, labels and text of, a blank PDF made here, so
//!   that the system loads what it needs before the sandbox; never a byte of the person's file.
//! - [`Document::open`] takes a descriptor oso opened read-only, never a path, and refuses one
//!   that could write. It maps the file read-only; the mapping goes when the last of the
//!   system's references to its bytes does, as CoreFoundation unmaps it then. A file cut short
//!   while it is mapped ends the helper at the next read past its end: the helper's death,
//!   which oso already answers.
//! - Pages are drawn at any size asked, up or down, white under the page, turned as the page
//!   says: what the caller fits the size to, the limits decide.
//! - The outline, labels and pages' text come from PDFKit, which reads the same bytes on the
//!   first ask. A page's text is the file's, so untrusted: its `Debug` prints its size alone.

use std::ffi::c_void;
use std::fmt;
use std::os::fd::{AsRawFd, OwnedFd};
use std::ptr::NonNull;

use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_core_foundation::{
    CFAllocator, CFAllocatorContext, CFData, CFIndex, CFOptionFlags, CFRetained, CGAffineTransform,
    CGFloat, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDataProvider, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGInterpolationQuality, CGPDFBox, CGPDFDocument, CGPDFPage,
    kCGColorSpaceSRGB,
};
use objc2_foundation::NSData;
use objc2_pdf_kit::{PDFDocument, PDFOutline};

/// Why a PDF was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unopened {
    /// The descriptor could write: oso passes only read-only ones.
    NotReadOnly,
    /// Longer than the caller allows.
    TooLarge,
    /// Encrypted, with a password needed to read it.
    Locked,
    /// Not a regular file, empty, not mapped, or no PDF CoreGraphics reads.
    Failed,
}

/// A page's size in points as it shows, once turned, and its turn: `turns` quarter turns
/// clockwise, 0 to 3.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width: f64,
    pub height: f64,
    pub turns: u8,
}

/// One entry of the outline: how deep, from 0, the page it goes to, from 0, if it goes to one,
/// and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub depth: u8,
    pub page: Option<u32>,
    pub title: String,
}

/// A page's text as PDFKit reads it, and where each character is drawn: for each character of
/// `text`, its left, top, right and bottom, as fractions of the page's width and height as it
/// shows, from its top left, turned as the page is; `cut` when the page had more characters
/// than were asked for.
#[derive(Clone, Default, PartialEq)]
pub struct PageText {
    pub text: String,
    pub boxes: Vec<[f64; 4]>,
    pub cut: bool,
}

impl fmt::Debug for PageText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageText")
            .field("bytes", &self.text.len())
            .field("boxes", &self.boxes.len())
            .field("cut", &self.cut)
            .finish()
    }
}

/// An open PDF.
#[derive(Debug)]
pub struct Document {
    /// The file's bytes, mapped; CoreFoundation unmaps them when its last reference goes.
    bytes: CFRetained<CFData>,
    pages: CFRetained<CGPDFDocument>,
    /// PDFKit's reading of the same bytes, made on the first ask for the outline or labels;
    /// `None` inside when PDFKit does not read it.
    kit: Option<Option<Retained<PDFDocument>>>,
}

/// Loads what drawing a PDF and reading its outline, labels and text need, on a blank PDF made
/// here, before the sandbox shuts out the files they come from. PDFKit fails inside the
/// sandbox without it.
pub fn warm_up() {
    let blank = assemble(&[
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>".into(),
    ]);
    let data = CFData::from_bytes(&blank);
    let Some(mut document) = Document::from_data(data) else {
        return;
    };
    let mut pixel = [0u8; 4];
    let _ = document.draw_into(0, 1, 1, &mut pixel);
    let _ = document.outline(1, 1);
    let _ = document.labels(1);
    autoreleasepool(|_| {
        if let Some(kit) = document.kit() {
            // SAFETY: page 0 exists, as the count says; its text is a new string, dropped here.
            let _text = unsafe { kit.pageAtIndex(0).and_then(|page| page.string()) };
        }
    });
}

impl Document {
    /// Opens the PDF `file` holds, if it is at most `most` bytes.
    ///
    /// # Errors
    ///
    /// As [`Unopened`] says.
    pub fn open(file: OwnedFd, most: u64) -> Result<Self, Unopened> {
        let fd = file.as_raw_fd();
        // SAFETY: `fd` is open for the call, owned by `file`; F_GETFL reads its flags only.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
            return Err(Unopened::NotReadOnly);
        }
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: `stat` is a whole `struct stat` the call fills in, read only once it returns 0.
        if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } != 0 {
            return Err(Unopened::Failed);
        }
        // SAFETY: fstat returned 0, so it filled `stat` in.
        let stat = unsafe { stat.assume_init() };
        if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
            return Err(Unopened::Failed);
        }
        let len = u64::try_from(stat.st_size).map_err(|_| Unopened::Failed)?;
        if len > most {
            return Err(Unopened::TooLarge);
        }
        let len = usize::try_from(len).map_err(|_| Unopened::TooLarge)?;
        if len == 0 {
            return Err(Unopened::Failed);
        }
        let data = map(fd, len).ok_or(Unopened::Failed)?;
        // The mapping keeps the file; the descriptor is not needed past here.
        drop(file);
        let document = Self::from_data(data).ok_or(Unopened::Failed)?;
        if CGPDFDocument::is_encrypted(Some(&document.pages))
            && !CGPDFDocument::is_unlocked(Some(&document.pages))
        {
            return Err(Unopened::Locked);
        }
        Ok(document)
    }

    fn from_data(bytes: CFRetained<CFData>) -> Option<Self> {
        let provider = CGDataProvider::with_cf_data(Some(&bytes))?;
        let pages = CGPDFDocument::with_provider(Some(&provider))?;
        Some(Self {
            bytes,
            pages,
            kit: None,
        })
    }

    /// How many pages it has.
    pub fn page_count(&self) -> usize {
        CGPDFDocument::number_of_pages(Some(&self.pages))
    }

    /// Page `index`'s, from 0: CoreGraphics counts from 1.
    fn page(&self, index: usize) -> Option<CFRetained<CGPDFPage>> {
        CGPDFDocument::page(Some(&self.pages), index.checked_add(1)?)
    }

    /// Page `index`'s crop box, in the page's own space, and its turn; None if it has no page
    /// there or its box is no area.
    fn crop_and_turns(&self, index: usize) -> Option<(CGRect, u8)> {
        let page = self.page(index)?;
        let crop = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox);
        let sides = [
            crop.origin.x,
            crop.origin.y,
            crop.size.width,
            crop.size.height,
        ];
        if sides.iter().any(|side| !side.is_finite()) || crop.size.width <= 0.0 {
            return None;
        }
        if crop.size.height <= 0.0 {
            return None;
        }
        let angle = CGPDFPage::rotation_angle(Some(&page)).rem_euclid(360);
        // A turn that is no multiple of a quarter is none.
        let turns = if angle % 90 == 0 { angle / 90 } else { 0 };
        Some((crop, u8::try_from(turns).ok()?))
    }

    /// Page `index`'s size as it shows, from 0; None if it has none.
    pub fn page_size(&self, index: usize) -> Option<PageSize> {
        let (crop, turns) = self.crop_and_turns(index)?;
        let (width, height) = if turns.is_multiple_of(2) {
            (crop.size.width, crop.size.height)
        } else {
            (crop.size.height, crop.size.width)
        };
        Some(PageSize {
            width,
            height,
            turns,
        })
    }

    /// Draws page `index`, from 0, turned as it says, filling `width` × `height` pixels of `out`
    /// as 8-bit RGBA, opaque, rows from the top, on white. None if it has no such page or `out`
    /// is not `width * height * 4` bytes.
    pub fn draw_into(&self, index: usize, width: u32, height: u32, out: &mut [u8]) -> Option<()> {
        let stride = usize::try_from(width).ok()?.checked_mul(4)?;
        if width == 0
            || height == 0
            || out.len() != stride.checked_mul(usize::try_from(height).ok()?)?
        {
            return None;
        }
        let page = self.page(index)?;
        let (crop, turns) = self.crop_and_turns(index)?;
        // SAFETY: an immutable constant CoreGraphics exports.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
        let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
        // SAFETY: `out` holds `stride * height` bytes, what a `width` x `height` context of
        // 8-bit RGBA with `stride` bytes a row writes; it outlives the context, dropped at the
        // end of this function before `out` is read.
        let context = unsafe {
            CGBitmapContextCreate(
                out.as_mut_ptr().cast(),
                width as usize,
                height as usize,
                8,
                stride,
                Some(&space),
                info,
            )
        }?;
        let context = Some(&*context);
        let whole = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(CGFloat::from(width), CGFloat::from(height)),
        );
        CGContext::set_rgb_fill_color(context, 1.0, 1.0, 1.0, 1.0);
        CGContext::fill_rect(context, whole);
        CGContext::set_interpolation_quality(context, CGInterpolationQuality::High);
        CGContext::concat_ctm(context, placed(crop, turns, (width, height)));
        CGContext::clip_to_rect(context, crop);
        CGContext::draw_pdf_page(context, Some(&page));
        Some(())
    }

    /// Page `index`'s text, from 0, as PDFKit reads it, at most `most` characters, each with
    /// its box; None if it has no such page. A character PDFKit gives half of, as a lone
    /// surrogate, is U+FFFD; a line break, drawn nowhere, has a box of nothing.
    pub fn text(&mut self, index: usize, most: usize) -> Option<PageText> {
        let (crop, turns) = self.crop_and_turns(index)?;
        let unit = placed_in(crop, turns, (1.0, 1.0));
        autoreleasepool(|_| {
            let kit = self.kit()?;
            // SAFETY: PDFKit's own getter on a document it read.
            if index >= unsafe { kit.pageCount() } {
                return None;
            }
            // SAFETY: as above, on a page index below its count.
            let page = unsafe { kit.pageAtIndex(index) }?;
            let mut text = PageText::default();
            // SAFETY: PDFKit's own getter; the string is new, dropped here.
            let Some(string) = (unsafe { page.string() }) else {
                return Some(text);
            };
            let units = (0..string.length()).map(|at| string.characterAtIndex(at));
            // PDFKit's character indices count the string's UTF-16 units but none of the line
            // breaks it adds between lines: each line's indices are as many fewer as the
            // breaks before it.
            let mut at = 0usize;
            for decoded in char::decode_utf16(units) {
                if text.boxes.len() == most {
                    text.cut = true;
                    break;
                }
                let character = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
                if character == '\n' {
                    text.text.push(character);
                    text.boxes.push([0.0; 4]);
                    continue;
                }
                let Ok(unit_index) = isize::try_from(at) else {
                    break;
                };
                // SAFETY: `unit_index` is below the length of the page's string, whose
                // UTF-16 units, less its line breaks, PDFKit's character indices count.
                let bounds = unsafe { page.characterBoundsAtIndex(unit_index) };
                // A lone surrogate, made U+FFFD, was one unit, as U+FFFD is.
                at += character.len_utf16();
                text.text.push(character);
                text.boxes.push(shown_box(unit, bounds));
            }
            Some(text)
        })
    }

    /// PDFKit's reading of the bytes, made on the first call.
    fn kit(&mut self) -> Option<&PDFDocument> {
        let bytes = &self.bytes;
        self.kit
            .get_or_insert_with(|| {
                // SAFETY: CFData and NSData are toll-free bridged: the same object, either type.
                let data: &NSData = unsafe { &*std::ptr::from_ref::<CFData>(bytes).cast() };
                // SAFETY: `data` is a valid NSData PDFKit retains for as long as it needs it.
                unsafe { PDFDocument::initWithData(PDFDocument::alloc(), data) }
            })
            .as_deref()
    }

    /// The outline, depth first, at most `most` entries, none deeper than `deepest`.
    pub fn outline(&mut self, most: usize, deepest: u8) -> Vec<OutlineItem> {
        autoreleasepool(|_| {
            let mut items = Vec::new();
            let Some(kit) = self.kit() else {
                return items;
            };
            // SAFETY: PDFKit's own getter on a document it read.
            let Some(root) = (unsafe { kit.outlineRoot() }) else {
                return items;
            };
            // Each entry still to see, with its depth; the last is next, so children go in
            // backwards.
            let mut stack: Vec<(Retained<PDFOutline>, u8)> = children(&root)
                .into_iter()
                .rev()
                .map(|child| (child, 0))
                .collect();
            while let Some((entry, depth)) = stack.pop() {
                if items.len() == most {
                    break;
                }
                // SAFETY: PDFKit's own getters on an entry of its outline.
                let title = unsafe { entry.label() }.map(|label| label.to_string());
                // SAFETY: as above; the page is one of `kit`'s.
                let page = unsafe { entry.destination().and_then(|dest| dest.page()) }
                    .map(|page| unsafe { kit.indexForPage(&page) })
                    .and_then(|index| u32::try_from(index).ok());
                items.push(OutlineItem {
                    depth,
                    page,
                    title: title.unwrap_or_default(),
                });
                if depth < deepest {
                    let below = children(&entry).into_iter().rev();
                    stack.extend(below.map(|child| (child, depth + 1)));
                }
            }
            items
        })
    }

    /// The first `most` pages' labels, as the PDF names its pages, or their numbers from 1
    /// where it does not.
    pub fn labels(&mut self, most: usize) -> Vec<String> {
        autoreleasepool(|_| {
            let count = self.page_count().min(most);
            let Some(kit) = self.kit() else {
                return Vec::new();
            };
            (0..count)
                .map(|index| {
                    // SAFETY: PDFKit's own getters, on a page index below its count.
                    let label = unsafe { kit.pageAtIndex(index).and_then(|page| page.label()) };
                    label.map_or_else(|| (index + 1).to_string(), |label| label.to_string())
                })
                .collect()
        })
    }
}

/// An outline entry's children, in order.
fn children(entry: &PDFOutline) -> Vec<Retained<PDFOutline>> {
    // SAFETY: PDFKit's own getters, each index below the count it gives.
    let count = unsafe { entry.numberOfChildren() };
    (0..count)
        // SAFETY: as above.
        .filter_map(|index| unsafe { entry.childAtIndex(index) })
        .collect()
}

/// What takes the page's `crop` box, turned `turns` quarters clockwise, onto `width` × `height`
/// pixels, whose origin is at the bottom left as CoreGraphics counts.
fn placed(crop: CGRect, turns: u8, (width, height): (u32, u32)) -> CGAffineTransform {
    placed_in(crop, turns, (CGFloat::from(width), CGFloat::from(height)))
}

/// The left, top, right and bottom of `bounds`, in the page's own space, taken by `unit` onto
/// the page as it shows, as fractions from its top left.
fn shown_box(unit: CGAffineTransform, bounds: CGRect) -> [f64; 4] {
    let corner = |x: CGFloat, y: CGFloat| {
        (
            unit.a * x + unit.c * y + unit.tx,
            unit.b * x + unit.d * y + unit.ty,
        )
    };
    let (x0, y0) = corner(bounds.origin.x, bounds.origin.y);
    let (x1, y1) = corner(
        bounds.origin.x + bounds.size.width,
        bounds.origin.y + bounds.size.height,
    );
    // A quarter turn keeps a box's sides upright: two corners give it.
    [x0.min(x1), 1.0 - y0.max(y1), x0.max(x1), 1.0 - y0.min(y1)]
}

/// What takes the page's `crop` box, turned `turns` quarters clockwise, onto a `width` ×
/// `height` area whose origin is at the bottom left.
fn placed_in(crop: CGRect, turns: u8, (width, height): (CGFloat, CGFloat)) -> CGAffineTransform {
    let (x0, y0) = (crop.origin.x, crop.origin.y);
    let (x1, y1) = (x0 + crop.size.width, y0 + crop.size.height);
    // Shown x' = a·x + c·y + tx and y' = b·x + d·y + ty, in points.
    let (a, b, c, d, tx, ty) = match turns {
        1 => (0.0, -1.0, 1.0, 0.0, -y0, x1),
        2 => (-1.0, 0.0, 0.0, -1.0, x1, y1),
        3 => (0.0, 1.0, -1.0, 0.0, y1, -x0),
        _ => (1.0, 0.0, 0.0, 1.0, -x0, -y0),
    };
    let (shown_w, shown_h) = if turns.is_multiple_of(2) {
        (crop.size.width, crop.size.height)
    } else {
        (crop.size.height, crop.size.width)
    };
    let sx = width / shown_w;
    let sy = height / shown_h;
    CGAffineTransform {
        a: a * sx,
        b: b * sy,
        c: c * sx,
        d: d * sy,
        tx: tx * sx,
        ty: ty * sy,
    }
}

/// `len` bytes of `fd` mapped read-only, as data CoreFoundation unmaps when it lets go of it.
fn map(fd: i32, len: usize) -> Option<CFRetained<CFData>> {
    // SAFETY: a new private, read-only mapping of an open descriptor; nothing else aliases it.
    let at = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            fd,
            0,
        )
    };
    if at == libc::MAP_FAILED {
        return None;
    }
    let mut context = CFAllocatorContext {
        version: 0,
        // The length, which `unmap` needs: no pointer, so nothing to retain or release.
        info: len as *mut c_void,
        retain: None,
        release: None,
        copyDescription: None,
        allocate: Some(allocate_nothing),
        reallocate: None,
        deallocate: Some(unmap),
        preferredSize: None,
    };
    // SAFETY: `context` is whole, and its callbacks are the functions below, which match it.
    let unmapper = unsafe { CFAllocator::new(None, &raw mut context) };
    let Some(unmapper) = unmapper else {
        // SAFETY: the mapping made above, not handed to anything yet.
        unsafe { libc::munmap(at, len) };
        return None;
    };
    let length = CFIndex::try_from(len).ok();
    // SAFETY: `at` holds `len` readable bytes until `unmapper` unmaps them, which CoreFoundation
    // does once, when the data's last reference goes.
    let data = length.and_then(|length| unsafe {
        CFData::with_bytes_no_copy(None, at.cast(), length, Some(&unmapper))
    });
    if data.is_none() {
        // SAFETY: as above: CoreFoundation took no ownership of the bytes.
        unsafe { libc::munmap(at, len) };
    }
    data
}

/// The unmapper's allocation: it allocates nothing.
unsafe extern "C-unwind" fn allocate_nothing(
    _size: CFIndex,
    _hint: CFOptionFlags,
    _info: *mut c_void,
) -> *mut c_void {
    std::ptr::null_mut()
}

/// Mappings unmapped, for the tests.
#[cfg(test)]
static UNMAPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Unmaps the bytes [`map`] mapped; `info` is their length.
unsafe extern "C-unwind" fn unmap(at: *mut c_void, info: *mut c_void) {
    #[cfg(test)]
    UNMAPPED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(at) = NonNull::new(at) {
        // SAFETY: `at` is the start of the mapping `map` made, `info` its length, and
        // CoreFoundation calls this once, when no reference to the bytes is left.
        unsafe { libc::munmap(at.as_ptr(), info as usize) };
    }
}

/// A PDF of `objects`, each the text of object 1, 2, … in turn, object 1 its catalog, with its
/// cross-reference table.
fn assemble(objects: &[String]) -> Vec<u8> {
    use std::fmt::Write;
    let mut text = String::from("%PDF-1.7\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (number, object) in (1..).zip(objects) {
        offsets.push(text.len());
        let _ = write!(text, "{number} 0 obj\n{object}\nendobj\n");
    }
    let table = text.len();
    let _ = write!(text, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(text, "{offset:010} 00000 n ");
    }
    let _ = write!(
        text,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    );
    text.into_bytes()
}

#[cfg(test)]
mod tests;
