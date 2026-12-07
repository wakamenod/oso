//! Checking a helper's reply against the request it answers (ADR 0231): what the protocol
//! allows comes back as an [`Answer`], anything else is the helper's fault. Pixels and lists
//! are copied out of the mapping here, before the next request.
//!
//! Must not depend on: the worker's loop or the viewer's state; it reads one reply and the
//! mapping.

use super::{Answer, Ended, Helper};
use crate::limits;
use crate::message::{self, Format, Reply, Request};

/// The answer `reply` gives to `request`, or [`Ended::Wrong`] if the protocol does not allow
/// it.
pub(super) fn checked(helper: &Helper, request: &Request, reply: Reply) -> Result<Answer, Ended> {
    if reply.id() != request.id() {
        return Err(Ended::Wrong);
    }
    match (*request, reply) {
        (_, Reply::Refused { refusal, .. }) => Ok(Answer::Refused(refusal)),
        (_, Reply::Failed { .. }) => Ok(Answer::Failed),
        (Request::Probe { .. }, reply) => info(reply),
        (
            Request::Decode {
                max_width,
                max_height,
                frame,
                ..
            },
            Reply::Pixels {
                width,
                height,
                frame: got,
                delay_ms,
                ..
            },
        ) if got == frame && width <= max_width.max(1) && height <= max_height.max(1) => {
            let len = limits::rgba_len(width, height).ok_or(Ended::Wrong)?;
            let mut rgba = Vec::new();
            helper.map.copy_out(0, len, &mut rgba).ok_or(Ended::Wrong)?;
            premultiply(&mut rgba);
            Ok(Answer::Pixels {
                width,
                height,
                frame,
                delay_ms,
                rgba: rgba.into(),
            })
        }
        (
            Request::Page { page, .. },
            Reply::Page {
                page: got,
                width,
                height,
                turns,
                ..
            },
        ) if got == page => Ok(Answer::Page {
            page,
            width,
            height,
            turns,
        }),
        (Request::Outline { .. }, Reply::Listed { len, count, .. }) => {
            let bytes = listed(helper, len)?;
            let entries = message::read_outline(&bytes, count).map_err(|_| Ended::Wrong)?;
            Ok(Answer::Outline(entries))
        }
        (Request::Labels { .. }, Reply::Listed { len, count, .. }) => {
            let bytes = listed(helper, len)?;
            let labels = message::read_labels(&bytes, count).map_err(|_| Ended::Wrong)?;
            Ok(Answer::Labels(labels))
        }
        (Request::Text { .. }, Reply::Listed { len, count, .. }) => {
            let bytes = listed(helper, len)?;
            let text = message::read_text(&bytes, count).map_err(|_| Ended::Wrong)?;
            Ok(Answer::Text(text))
        }
        _ => Err(Ended::Wrong),
    }
}

/// The answer to a probe: a picture within the limits, or a PDF, whose size is its first
/// page's in points, which no pixel limit bounds, of at most [`limits::MAX_PAGES`] pages.
fn info(reply: Reply) -> Result<Answer, Ended> {
    let Reply::Info {
        format,
        width,
        height,
        frames,
        orientation,
        ..
    } = reply
    else {
        return Err(Ended::Wrong);
    };
    let fits = if format == Format::Pdf {
        width > 0 && height > 0 && orientation == 1 && (1..=limits::MAX_PAGES).contains(&frames)
    } else {
        limits::allowed(width, height) && (1..=limits::MAX_FRAMES).contains(&frames)
    };
    if !fits {
        return Err(Ended::Wrong);
    }
    Ok(Answer::Info {
        format,
        width,
        height,
        frames,
        orientation,
    })
}

/// The `len` bytes of a list at the start of the mapping, copied out.
fn listed(helper: &Helper, len: u32) -> Result<Vec<u8>, Ended> {
    let len = usize::try_from(len).map_err(|_| Ended::Wrong)?;
    let mut bytes = Vec::new();
    helper
        .map
        .copy_out(0, len, &mut bytes)
        .ok_or(Ended::Wrong)?;
    Ok(bytes)
}

/// Multiplies each pixel's colour by its alpha, rounding to the nearest.
pub(super) fn premultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let product = u16::from(*channel) * alpha + 127;
            // At most 255 × 255 + 127, whose quotient by 255 fits a byte.
            *channel = u8::try_from(product / 255).unwrap_or(u8::MAX);
        }
    }
}
