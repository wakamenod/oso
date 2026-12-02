//! A page's icons (ADR 0206, "The list of pages"): the addresses a page names for its icon
//! (`OnFaviconURLChange`) are told to oso, which asks CEF for one ([`crate::Cef::download_favicon`]);
//! CEF fetches it as the page's renderer would and decodes it there, in the sandbox, and the
//! picture it gives is read here, checked, and told.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.
//!
//! - An address and a picture are a site's: at most [`MOST_ADDRESSES`] addresses are told, and
//!   one longer than [`ADDRESS_UNITS`] UTF-16 units is dropped, not cut, as a cut one would
//!   fetch another address. A picture is read only at most [`MOST_SIDE`] pixels a side, with
//!   exactly four bytes a pixel, else none is told.
//! - Only the download oso asked last for a page is told, and only while the page is open.

use std::ffi::c_int;
use std::fmt;

use super::display::ADDRESS_UNITS;
use super::{Event, Hooks, PageId, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_display_handler_t, _cef_download_image_callback_t, _cef_image_t,
    CEF_ALPHA_TYPE_PREMULTIPLIED, CEF_COLOR_TYPE_RGBA_8888, cef_download_image_callback_t,
    cef_string_list_t, cef_string_t,
};
use crate::strings;

/// The most addresses of a page's icons told.
pub(crate) const MOST_ADDRESSES: usize = 8;
/// The most pixels a side of an icon read: twice the 32 points asked for, as on a Retina screen.
pub(crate) const MOST_SIDE: u32 = 64;
/// The size in points oso asks CEF to bring an icon down to (`max_image_size`).
pub(crate) const ASKED_SIZE: u32 = 32;
/// The scale an icon is read at: a Retina screen's.
const SCALE: f32 = 2.0;

/// A page's icon: RGBA, 8 bits each, sRGB, premultiplied, row by row from the top. A site's
/// pixels, never printed.
#[derive(Clone)]
pub struct Favicon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl fmt::Debug for Favicon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Favicon")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// Makes the callback every icon's download ends in, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_download_image_callback_t {
    leak(
        cef_download_image_callback_t {
            base: super::base::<cef_download_image_callback_t>(),
            on_download_image_finished: Some(on_download_image_finished),
        },
        hooks,
    )
}

/// The display handler's: the page names other addresses for its icon.
pub(super) unsafe extern "C" fn on_favicon_urlchange(
    this: *mut _cef_display_handler_t,
    browser: *mut _cef_browser_t,
    icon_urls: cef_string_list_t,
) {
    // SAFETY: CEF calls it on the display handler `display::make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    // SAFETY: `icon_urls` is CEF's list, or null, for the call.
    let addresses = unsafe { read_list(hooks, icon_urls) };
    (hooks.events)(Event::FaviconAddresses { page, addresses });
}

/// The first [`MOST_ADDRESSES`] addresses of `list` no longer than [`ADDRESS_UNITS`].
///
/// # Safety
///
/// `list` is null or a valid list of CEF's, for the call.
unsafe fn read_list(hooks: &Hooks, list: cef_string_list_t) -> Vec<String> {
    let mut addresses = Vec::new();
    if list.is_null() {
        return addresses;
    }
    // SAFETY: the caller's promise.
    let size = unsafe { (hooks.table.string_list_size)(list) };
    for index in 0..size {
        if addresses.len() == MOST_ADDRESSES {
            break;
        }
        // SAFETY: all zeros is an empty string.
        let mut value: cef_string_t = unsafe { std::mem::zeroed() };
        // SAFETY: `index` is below the list's size; `value` gets a copy, cleared below.
        if unsafe { (hooks.table.string_list_value)(list, index, &raw mut value) } == 0 {
            continue;
        }
        // SAFETY: `value` holds CEF's copy, read before it is cleared.
        let units = unsafe { strings::units(&raw const value) };
        let address = (units.len() <= ADDRESS_UNITS).then(|| String::from_utf16_lossy(units));
        // SAFETY: `value`'s copy is freed once.
        unsafe { (hooks.table.string_clear)(&raw mut value) };
        addresses.extend(address);
    }
    addresses
}

unsafe extern "C" fn on_download_image_finished(
    this: *mut _cef_download_image_callback_t,
    image_url: *const cef_string_t,
    _http_status_code: c_int,
    image: *mut _cef_image_t,
) {
    // SAFETY: CEF calls it on the callback `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: `image_url` is CEF's string or null, for the call.
    let address = (!image_url.is_null()).then(|| unsafe { strings::units(image_url) }.to_vec());
    // SAFETY: CEF hands a valid image or null, with a reference given back below.
    let icon = unsafe { read_image(image) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(image) };
    let waited: Vec<PageId> = {
        let mut pages = hooks.pages();
        let open: Vec<PageId> = pages.open.iter().map(|(page, _)| *page).collect();
        let (theirs, others) = std::mem::take(&mut pages.favicons)
            .into_iter()
            .partition(|(_, asked)| Some(asked.encode_utf16().collect()) == address);
        pages.favicons = others;
        (theirs.into_iter())
            .map(|(page, _)| page)
            .filter(|page| open.contains(page))
            .collect()
    };
    for page in waited {
        let icon = icon.clone();
        (hooks.events)(Event::Favicon { page, icon });
    }
}

/// `image` at [`SCALE`], if CEF gave one that fits.
///
/// # Safety
///
/// `image` is null or a valid image of CEF's, for the call.
unsafe fn read_image(image: *mut _cef_image_t) -> Option<Favicon> {
    // SAFETY: the caller's promise.
    let get_as_bitmap = unsafe { image.as_ref() }?.get_as_bitmap?;
    let (mut width, mut height): (c_int, c_int) = (0, 0);
    // SAFETY: a valid image's own function; CEF gives the bytes with a reference, given back
    // below.
    let binary = unsafe {
        get_as_bitmap(
            image,
            SCALE,
            CEF_COLOR_TYPE_RGBA_8888,
            CEF_ALPHA_TYPE_PREMULTIPLIED,
            &raw mut width,
            &raw mut height,
        )
    };
    // SAFETY: CEF hands a valid binary value or null.
    let methods = unsafe { binary.as_ref() }?;
    let size = methods.get_size.map_or(0, |get_size| {
        // SAFETY: a valid binary value's own function.
        unsafe { get_size(binary) }
    });
    let fits = fits(width, height, size);
    let pixels = fits.and_then(|_| {
        let get_data = methods.get_data?;
        let mut pixels = vec![0u8; size];
        // SAFETY: `pixels` holds `size` bytes, which CEF copies at most.
        let copied = unsafe { get_data(binary, pixels.as_mut_ptr().cast(), size, 0) };
        (copied == size).then_some(pixels)
    });
    // SAFETY: the binary value's reference, used no more.
    unsafe { give_back(binary) };
    let ((width, height), pixels) = (fits?, pixels?);
    Some(Favicon {
        width,
        height,
        pixels,
    })
}

/// `width` and `height` if they are from 1 to [`MOST_SIDE`] and `size` bytes are four a pixel.
fn fits(width: c_int, height: c_int, size: usize) -> Option<(u32, u32)> {
    let side = |side: c_int| {
        u32::try_from(side)
            .ok()
            .filter(|side| (1..=MOST_SIDE).contains(side))
    };
    let (width, height) = (side(width)?, side(height)?);
    let bytes = usize::try_from(width * height * 4).ok()?;
    (bytes == size).then_some((width, height))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Favicon, MOST_SIDE, fits};

    #[test]
    fn an_icon_fits_with_four_bytes_a_pixel_up_to_64_a_side() {
        assert_eq!(fits(16, 16, 16 * 16 * 4), Some((16, 16)));
        assert_eq!(fits(64, 32, 64 * 32 * 4), Some((64, 32)));
        assert_eq!(fits(65, 1, 65 * 4), None);
        assert_eq!(fits(0, 16, 0), None);
        assert_eq!(fits(-1, -1, 4), None);
        assert_eq!(fits(16, 16, 16 * 16 * 3), None);
    }

    #[test]
    fn an_icon_s_pixels_are_not_printed() {
        let icon = Favicon {
            width: 1,
            height: 1,
            pixels: vec![1, 2, 3, 4],
        };
        assert_eq!(format!("{icon:?}"), "Favicon { width: 1, height: 1, .. }");
    }

    proptest! {
        #[test]
        fn whatever_cef_says_a_fitting_icon_is_small_and_whole(
            width in any::<i32>(),
            height in any::<i32>(),
            size in any::<usize>(),
        ) {
            if let Some((w, h)) = fits(width, height, size) {
                prop_assert!((1..=MOST_SIDE).contains(&w) && (1..=MOST_SIDE).contains(&h));
                prop_assert_eq!(Some(size), usize::try_from(w * h * 4).ok());
            }
        }
    }
}
