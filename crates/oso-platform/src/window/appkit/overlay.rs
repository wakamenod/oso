//! What the app draws over a child view (ADR 0313, sections 1 and 2): a dim toward a colour,
//! and chips, pictures the app made, each at its place. A child view's native contents draw
//! over oso's own view, so these cannot be in oso's frame: they are layers in a view of their
//! own, a sibling just above the child view, which follows its place and whether it shows.
//!
//! Must not depend on: the run loop's hooks, the delegates or the handler; it holds layers and
//! nothing else.
//!
//! - The view takes no click, no wheel and no keyboard: its `hitTest:` answers nil, so AppKit
//!   gives each event to the child view beneath, and it never becomes the first responder.
//! - Its layers are AppKit's backing layers of plain views, which change at once, with no
//!   implicit animation.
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

/// The overlay of one child view: its view, the dim's view in it, and a view a chip.
pub(super) struct Overlay {
    view: Retained<OverlayView>,
    dim: Retained<NSView>,
    chips: Vec<Retained<NSView>>,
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
        let dim = NSView::initWithFrame(NSView::alloc(mtm), bounds(frame.size));
        dim.setWantsLayer(true);
        dim.setHidden(true);
        view.addSubview(&dim);
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Above, Some(child));
        Self {
            view,
            dim,
            chips: Vec::new(),
        }
    }

    /// Follows the child view's place, in points.
    pub(super) fn set_frame(&self, frame: NSRect) {
        self.view.setFrame(frame);
        self.dim.setFrame(bounds(frame.size));
    }

    pub(super) fn set_hidden(&self, hidden: bool) {
        self.view.setHidden(hidden);
    }

    /// Dims the child view toward `rgb` by `opacity`, from 0, none, to 1, all `rgb`.
    pub(super) fn set_dim(&self, rgb: [u8; 3], opacity: f32) {
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity == 0.0 {
            self.dim.setHidden(true);
            return;
        }
        let [red, green, blue] = rgb;
        let Some(image) = image(1, 1, &[red, green, blue, 255]) else {
            return;
        };
        let Some(layer) = self.dim.layer() else {
            return;
        };
        set_contents(&self.dim, &image);
        layer.setOpacity(opacity);
        self.dim.setHidden(false);
    }

    /// Shows `chips`, in place of those before, at `scale` pixels per point.
    pub(super) fn set_chips(
        &mut self,
        mtm: MainThreadMarker,
        chips: &[OverlayChip<'_>],
        scale: f64,
    ) {
        while self.chips.len() < chips.len() {
            let chip = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
            chip.setWantsLayer(true);
            self.view.addSubview(&chip);
            self.chips.push(chip);
        }
        for (at, view) in self.chips.iter().enumerate() {
            let Some(chip) = chips.get(at) else {
                view.setHidden(true);
                continue;
            };
            let Some(image) = image(chip.width, chip.height, chip.rgba) else {
                view.setHidden(true);
                continue;
            };
            let points = |pixels: u32| f64::from(pixels) / scale;
            view.setFrame(NSRect::new(
                NSPoint::new(points(chip.x), points(chip.y)),
                NSSize::new(points(chip.width), points(chip.height)),
            ));
            set_contents(view, &image);
            if let Some(layer) = view.layer() {
                layer.setContentsScale(scale);
                layer.setCornerRadius(CGFloat::from(points(chip.radius)));
                layer.setMasksToBounds(true);
            }
            view.setHidden(false);
        }
    }

    /// Takes the overlay out of its window.
    pub(super) fn remove(&self) {
        self.view.removeFromSuperview();
    }
}

/// A rectangle of `size` at the origin.
fn bounds(size: NSSize) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), size)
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
