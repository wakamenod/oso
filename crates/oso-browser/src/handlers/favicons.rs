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
//! - An icon is fetched once, by Chromium's own favicon service (ADR 0206, "An icon fetched
//!   once"): oso's download of an `http:` or `https:` icon carries [`MARK`], a fragment, which
//!   is never sent, and the request handler (`navigation`) lets a marked icon request read only
//!   the HTTP cache. One that finds nothing waits for Chromium's own request of the page for
//!   that address to end ([`IconAsks`]), at most [`WAIT_FOR_CHROMIUM`], and reads the cache
//!   once more; then it fails, and the page shows its letter.

use std::ffi::c_int;
use std::fmt;
use std::time::{Duration, Instant};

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
/// The mark on oso's own icon downloads: a fragment, which is never sent, nor part of the
/// cache's key.
pub(crate) const MARK: &str = "#oso-favicon";
/// How long a download that found nothing in the cache waits for Chromium's own request.
pub(crate) const WAIT_FOR_CHROMIUM: Duration = Duration::from_secs(3);
/// The most of Chromium's own ended icon requests kept, to match a download that comes later.
const MOST_FETCHED: usize = 32;

/// `address` as oso downloads it: an `http:` or `https:` one with [`MARK`] in place of its own
/// fragment, any other as it is.
pub(crate) fn marked(address: &str) -> String {
    let web = ["http:", "https:"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    if web {
        let bare = address.split_once('#').map_or(address, |(bare, _)| bare);
        format!("{bare}{MARK}")
    } else {
        address.to_owned()
    }
}

/// `address` without [`MARK`]: a marked request's address is oso's download's.
pub(crate) fn unmarked(address: &str) -> Option<&str> {
    address.strip_suffix(MARK)
}

/// One of oso's downloads of a page's icon, waiting for CEF's answer.
struct Ask {
    page: PageId,
    /// The address the page named, unmarked.
    address: String,
    /// Asked from the cache again, after Chromium's request ended: a failure is told.
    again: bool,
}

/// oso's icon downloads, as they wait for the cache and for Chromium's own requests. Kept in
/// [`super::Pages`], from the main thread and the IO thread.
#[derive(Default)]
pub(crate) struct IconAsks {
    asked: Vec<Ask>,
    /// Downloads that found nothing, waiting for Chromium's own request, since when.
    waiting: Vec<(PageId, String, Instant)>,
    /// Chromium's own icon requests that ended, the last [`MOST_FETCHED`].
    fetched: Vec<(PageId, String)>,
    /// Downloads to ask the cache again for, on the main thread.
    again: Vec<(PageId, String)>,
}

impl IconAsks {
    /// oso asks for `page`'s icon at `address`: what it asked before is forgotten.
    pub(crate) fn ask(&mut self, page: PageId, address: &str) {
        self.forget(page);
        self.asked.push(Ask {
            page,
            address: address.to_owned(),
            again: false,
        });
    }

    /// The page closed, or asks for another icon.
    pub(crate) fn forget(&mut self, page: PageId) {
        self.asked.retain(|ask| ask.page != page);
        self.waiting.retain(|(waiting, _, _)| *waiting != page);
        self.again.retain(|(again, _)| *again != page);
    }

    /// CEF's download of `address` ended, an icon `found` or not, at `now`: the pages it is to
    /// be told to. A first that found nothing waits for Chromium's request, or is asked again
    /// at once if that ended already.
    fn finished(&mut self, address: &str, found: bool, now: Instant) -> Vec<PageId> {
        let (theirs, others) = std::mem::take(&mut self.asked)
            .into_iter()
            .partition::<Vec<_>, _>(|ask| ask.address == address);
        self.asked = others;
        let mut told = Vec::new();
        for ask in theirs {
            if found || ask.again {
                told.push(ask.page);
            } else if self.fetched.contains(&(ask.page, ask.address.clone())) {
                self.again.push((ask.page, ask.address));
            } else {
                self.waiting.push((ask.page, ask.address, now));
            }
        }
        told
    }

    /// Chromium's own request for `page`'s icon at `address` ended: true if a download waited
    /// for it, which is now to be asked again.
    pub(crate) fn chromium_fetched(&mut self, page: PageId, address: &str) -> bool {
        let key = (page, address.to_owned());
        self.fetched.retain(|fetched| *fetched != key);
        if self.fetched.len() == MOST_FETCHED {
            self.fetched.remove(0);
        }
        self.fetched.push(key.clone());
        let Some(at) = (self.waiting.iter())
            .position(|(waiting, at, _)| (*waiting, at.as_str()) == (page, address))
        else {
            return false;
        };
        self.waiting.remove(at);
        self.again.push(key);
        true
    }

    /// At `now`: the downloads to ask the cache again for, asked as such, and the pages whose
    /// wait for Chromium's request ran out, whose failure is to be told.
    pub(crate) fn due(&mut self, now: Instant) -> (Vec<(PageId, String)>, Vec<PageId>) {
        let again = std::mem::take(&mut self.again);
        for (page, address) in &again {
            self.asked.push(Ask {
                page: *page,
                address: address.clone(),
                again: true,
            });
        }
        let (out, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition::<Vec<_>, _>(|(_, _, since)| {
                now.saturating_duration_since(*since) >= WAIT_FOR_CHROMIUM
            });
        self.waiting = waiting;
        (again, out.into_iter().map(|(page, _, _)| page).collect())
    }

    /// Whether nothing waits: the pump's calls need not look.
    pub(crate) fn idle(&self) -> bool {
        self.waiting.is_empty() && self.again.is_empty()
    }
}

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
    let address = (!image_url.is_null())
        .then(|| String::from_utf16_lossy(unsafe { strings::units(image_url) }));
    let address = address
        .as_deref()
        .map(|address| unmarked(address).unwrap_or(address));
    // SAFETY: CEF hands a valid image or null, with a reference given back below.
    let icon = unsafe { read_image(image) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(image) };
    let waited: Vec<PageId> = {
        let mut pages = hooks.pages();
        let open: Vec<PageId> = pages.open.iter().map(|(page, _)| *page).collect();
        let told = match address {
            Some(address) => (pages.favicons).finished(address, icon.is_some(), Instant::now()),
            None => Vec::new(),
        };
        let again = !pages.favicons.idle();
        drop(pages);
        if again {
            // A download to ask again, or a wait to end: the pump's call sees to it.
            (hooks.schedule)(Duration::ZERO);
        }
        told.into_iter()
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

    use std::time::{Duration, Instant};

    use super::{Favicon, IconAsks, MOST_SIDE, PageId, WAIT_FOR_CHROMIUM, fits, marked, unmarked};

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

    const ICON: &str = "https://example.com/icon.png";

    #[test]
    fn web_icons_are_marked_and_the_mark_comes_off() {
        assert_eq!(marked(ICON), format!("{ICON}#oso-favicon"));
        assert_eq!(
            marked("HTTP://h/i.ico#theirs"),
            "HTTP://h/i.ico#oso-favicon"
        );
        assert_eq!(
            marked("data:image/png;base64,AA"),
            "data:image/png;base64,AA"
        );
        assert_eq!(unmarked(&marked(ICON)), Some(ICON));
        assert_eq!(unmarked(ICON), None);
    }

    #[test]
    fn an_icon_found_in_the_cache_is_told_at_once() {
        let mut asks = IconAsks::default();
        asks.ask(PageId(1), ICON);
        assert_eq!(asks.finished(ICON, true, Instant::now()), [PageId(1)]);
        assert!(asks.idle());
    }

    #[test]
    fn nothing_found_waits_for_chromiums_request_and_asks_once_more() {
        let now = Instant::now();
        let mut asks = IconAsks::default();
        asks.ask(PageId(1), ICON);
        assert!(asks.finished(ICON, false, now).is_empty());
        assert!(!asks.chromium_fetched(PageId(2), ICON), "another page's");
        assert!(asks.chromium_fetched(PageId(1), ICON));
        let (again, out) = asks.due(now);
        assert_eq!(again, [(PageId(1), ICON.to_owned())]);
        assert!(out.is_empty());
        // The second that finds nothing is told: the page shows its letter.
        assert_eq!(asks.finished(ICON, false, now), [PageId(1)]);
        assert!(asks.idle());
    }

    #[test]
    fn chromiums_request_that_ended_first_makes_it_ask_again_at_once() {
        let now = Instant::now();
        let mut asks = IconAsks::default();
        assert!(!asks.chromium_fetched(PageId(1), ICON));
        asks.ask(PageId(1), ICON);
        assert!(asks.finished(ICON, false, now).is_empty());
        assert_eq!(asks.due(now).0, [(PageId(1), ICON.to_owned())]);
    }

    #[test]
    fn a_wait_for_a_request_that_never_comes_runs_out() {
        let now = Instant::now();
        let mut asks = IconAsks::default();
        asks.ask(PageId(1), ICON);
        assert!(asks.finished(ICON, false, now).is_empty());
        let early = now + WAIT_FOR_CHROMIUM - Duration::from_millis(1);
        assert_eq!(asks.due(early), (Vec::new(), Vec::new()));
        assert_eq!(
            asks.due(now + WAIT_FOR_CHROMIUM),
            (Vec::new(), vec![PageId(1)])
        );
        assert!(asks.idle());
    }

    #[test]
    fn a_new_ask_or_a_close_forgets_the_old() {
        let now = Instant::now();
        let mut asks = IconAsks::default();
        asks.ask(PageId(1), ICON);
        assert!(asks.finished(ICON, false, now).is_empty());
        asks.ask(PageId(1), "https://example.com/other.png");
        assert!(!asks.chromium_fetched(PageId(1), ICON));
        assert!(asks.finished(ICON, true, now).is_empty());
        asks.forget(PageId(1));
        assert!(
            asks.finished("https://example.com/other.png", true, now)
                .is_empty()
        );
    }
}
