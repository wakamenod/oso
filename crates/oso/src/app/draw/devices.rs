//! A device's window in a frame (ADR 0357): where a tiled window shows a device, its text pane
//! shows the device in its frame, with its picture or with words on its empty screen.
//!
//! Must not depend on: `simctl`, its thread or the view helper; a frame only reads what the host
//! gives it.

use oso_render::{DeviceFrame, DeviceView, Face, Pane, PaneContent, Picture, Span};

use super::images::{ImageDrawn, ImageShows};
use super::tiled::{Part, pane_id};

/// What the window of a device shows.
pub(in crate::app) struct DeviceDrawn {
    pub(in crate::app) frame: DeviceFrame,
    /// A phone's corners are almost square.
    pub(in crate::app) near_square: bool,
    pub(in crate::app) image: Option<Picture>,
    /// Where the button holds a finger on it.
    pub(in crate::app) finger: Option<[u32; 2]>,
    /// What is typed goes to it.
    pub(in crate::app) ring: bool,
    /// The rows over the screen, from the window's first: each its pieces, and whether each is a
    /// key.
    pub(in crate::app) rows: Vec<Vec<(String, bool)>>,
    /// The hint letters over the picture, and where each begins, in pixels from the pane's top left.
    pub(in crate::app) letters: Vec<([u32; 2], String)>,
    /// What an agent acted on just now: its left, top, width and height, in the same pixels.
    pub(in crate::app) agent: Option<[u32; 4]>,
}

impl DeviceDrawn {
    /// The bytes of its picture.
    pub(super) fn bytes(&self) -> u64 {
        (self.image.as_ref()).map_or(0, |image| match image {
            Picture::Still(image) => image.pixels.len() as u64,
            Picture::Live(image) => {
                let (width, height) = image.size();
                u64::from(width) * u64::from(height) * 4
            }
        })
    }
}

fn devices(images: &[ImageDrawn]) -> impl Iterator<Item = (&ImageDrawn, &DeviceDrawn)> {
    images.iter().filter_map(|image| match &image.shows {
        ImageShows::Device(device) => Some((image, device)),
        _ => None,
    })
}

/// The spans of each device's rows, in the devices' order.
pub(super) fn spans(images: &[ImageDrawn]) -> Vec<Vec<Vec<Span<'_>>>> {
    devices(images)
        .map(|(_, device)| {
            (device.rows.iter())
                .map(|row| {
                    row.iter()
                        .map(|(text, key)| Span {
                            text,
                            face: if *key { Face::Key } else { Face::Text },
                        })
                        .collect()
                })
                .collect()
        })
        .collect()
}

/// Each of [`spans`]' rows as a line.
pub(super) fn lines<'a>(spans: &'a [Vec<Vec<Span<'a>>>]) -> Vec<Vec<&'a [Span<'a>]>> {
    (spans.iter())
        .map(|rows| rows.iter().map(Vec::as_slice).collect())
        .collect()
}

/// Puts each device of `images` in place of its window's text, its rows from `lines`, in order.
pub(super) fn show<'a>(
    images: &'a [ImageDrawn],
    lines: &'a [Vec<&'a [Span<'a>]>],
    list: &mut [Pane<'a>],
) {
    for ((image, device), words) in devices(images).zip(lines) {
        let id = pane_id(image.window, Part::Text);
        if let Some(pane) = list.iter_mut().find(|pane| pane.id == id) {
            pane.content = PaneContent::Device(DeviceView {
                frame: device.frame,
                near_square: device.near_square,
                image: device.image.as_ref(),
                finger: device.finger,
                ring: device.ring,
                words,
                letters: &device.letters,
                agent: device.agent,
            });
        }
    }
}
