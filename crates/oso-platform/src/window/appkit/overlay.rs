//! What the app draws over a child view (ADR 0313, ADR 0323): chips, pictures the app made,
//! each at its place. A child view's native contents draw over oso's own view, so these cannot
//! be in oso's frame: they are layers in a view of their own, a sibling just above the child view, which follows its place and whether it shows.
//!
//! Must not depend on: the run loop's hooks, the delegates or the handler; it holds layers and
//! nothing else.
//!
//! - The view takes no click, no wheel and no keyboard: its `hitTest:` answers nil, so AppKit
//!   gives each event to the child view beneath, and it never becomes the first responder.
//! - Its layers are AppKit's backing layers of plain views, which change at once, with no
//!   implicit animation.
//! - A chip that comes or goes moves by its view's opacity and place, and keeps its picture
//!   (ADR 0299).
//! - A chip is the app's RGBA, premultiplied, in sRGB, at the window's pixels; its corners are
//!   cut by its layer.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSResponder, NSView, NSWindowOrderingMode};
use objc2_core_foundation::{CFData, CFRetained, CGFloat};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSPoint, NSRect, NSSize};

/// A chip over a child view: `width` x `height` pixels of RGBA, premultiplied, in sRGB, row
/// by row from the top, its top left `x` and `y` pixels from the child view's, its corners
/// rounded by `radius` pixels.
pub struct OverlayChip<'a> {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub radius: u32,
    pub rgba: &'a [u8],
}

define_class!(
    // SAFETY:
    // - NSView has no subclassing requirements beyond being used on the main thread.
    // - `OverlayView` has no ivars and does not implement `Drop`.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OsoOverlayView"]
    struct OverlayView;

    // SAFETY: each method overrides NSView's with the signature AppKit declares for it.
    impl OverlayView {
        /// Nothing here takes an event: a click, the wheel, the pointer's moves and the input
        /// method's go to the view beneath.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }

        /// Places count from the top left, as the app's do.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// The overlay of one child view: its view, and a view in it for each place a chip was shown at.
pub(super) struct Overlay {
    view: Retained<OverlayView>,
    chips: Vec<Slot>,
}

/// A chip's view, and its place in points while it does not move.
struct Slot {
    view: Retained<NSView>,
    place: NSPoint,
}

impl Overlay {
    /// A new overlay just above `child` in `parent`, at `child`'s place, showing nothing.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView, child: &NSView) -> Self {
        let frame = child.frame();
        let view: Retained<OverlayView> = {
            let this = OverlayView::alloc(mtm).set_ivars(());
            // SAFETY: NSView's designated initializer, with the type it declares.
            unsafe { msg_send![super(this), initWithFrame: frame] }
        };
        view.setWantsLayer(true);
        view.setHidden(child.isHidden());
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Above, Some(child));
        Self {
            view,
            chips: Vec::new(),
        }
    }

    /// Follows the child view's place, in points.
    pub(super) fn set_frame(&self, frame: NSRect) {
        self.view.setFrame(frame);
    }

    pub(super) fn set_hidden(&self, hidden: bool) {
        self.view.setHidden(hidden);
    }

    /// Shows `chip` at `index`, in place of the one before there, at `scale` pixels per point,
    /// opaque and in its place; nothing for `None`.
    pub(super) fn set_chip(
        &mut self,
        mtm: MainThreadMarker,
        (index, chip): (usize, Option<&OverlayChip<'_>>),
        scale: f64,
    ) {
        while self.chips.len() <= index {
            let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
            view.setWantsLayer(true);
            view.setHidden(true);
            self.view.addSubview(&view);
            let place = NSPoint::ZERO;
            self.chips.push(Slot { view, place });
        }
        let Slot { view, place } = &mut self.chips[index];
        let shown = chip.and_then(|chip| Some((chip, image(chip.width, chip.height, chip.rgba)?)));
        let Some((chip, image)) = shown else {
            view.setHidden(true);
            return;
        };
        let points = |pixels: u32| f64::from(pixels) / scale;
        *place = NSPoint::new(points(chip.x), points(chip.y));
        view.setFrame(NSRect::new(
            *place,
            NSSize::new(points(chip.width), points(chip.height)),
        ));
        view.setAlphaValue(1.0);
        set_contents(view, &image);
        if let Some(layer) = view.layer() {
            layer.setContentsScale(scale);
            layer.setCornerRadius(CGFloat::from(points(chip.radius)));
            layer.setMasksToBounds(true);
        }
        view.setHidden(false);
    }

    /// Shows the chip at `index` at `opacity`, `down` points below its place.
    pub(super) fn lift_chip(&self, index: usize, opacity: f32, down: f32) {
        if let Some(Slot { view, place }) = self.chips.get(index) {
            view.setFrameOrigin(NSPoint::new(place.x, place.y + f64::from(down)));
            view.setAlphaValue(CGFloat::from(opacity));
        }
    }

    /// Takes the overlay out of its window.
    pub(super) fn remove(&self) {
        self.view.removeFromSuperview();
    }
}

/// `rgba`, `width` x `height` pixels of premultiplied sRGB, as an image, if it holds as many.
fn image(width: u32, height: u32, rgba: &[u8]) -> Option<CFRetained<CGImage>> {
    let width = usize::try_from(width).ok()?;
    let height = usize::try_from(height).ok()?;
    let stride = width.checked_mul(4)?;
    if width == 0 || height == 0 || rgba.len() != stride.checked_mul(height)? {
        return None;
    }
    let data = CFData::from_bytes(rgba);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    // SAFETY: an immutable constant CoreGraphics exports.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info =
        CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0);
    // SAFETY: a null decode array, which CoreGraphics takes as none; the provider holds
    // `stride * height` bytes, what `width` x `height` pixels of 8-bit RGBA with `stride` bytes
    // a row read, checked above.
    unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            stride,
            Some(&space),
            info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// Makes `image` the contents of `view`'s layer, stretched over it.
fn set_contents(view: &NSView, image: &CGImage) {
    let Some(layer) = view.layer() else {
        return;
    };
    let image: *const CGImage = image;
    // SAFETY: a CGImage is an Objective-C object, as every CoreFoundation type is bridged
    // (toll-free) to one, and a layer's `contents` takes a CGImage; the layer retains it.
    unsafe { layer.setContents(Some(&*image.cast::<AnyObject>())) };
}
