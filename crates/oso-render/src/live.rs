//! The frames of a picture that moves (ADR 0357, step 2), written into buffers of the GPU's away
//! from the UI thread: that thread only records the copy from a buffer into the texture, and
//! copies no pixel itself.
//!
//! Must not depend on: `scene`, `paint` or `text`; it knows buffers, and no texture.
//!
//! - A buffer is free (mapped), then written (still mapped), then drawn (unmapped, as the GPU
//!   copies it), then asked to be mapped, and so free again. [`Held`] keeps count.
//! - A frame that a newer one replaced before it was drawn is still mapped: its buffer is free
//!   at once, with no wait for the GPU.
//! - What a mapping reports runs on whichever thread polls or submits, the UI thread too. It
//!   only hands the buffer back and says so, and no lock of ours is held while pixels are
//!   copied or a buffer is made.
//! - A submit polls by itself. The writing thread polls only when no buffer is free, as a poll
//!   holds a lock that a submit waits for. Its polls never wait for the GPU.
//! - A buffer is made mapped, as wgpu fills a new one with zeros when it is first mapped: in a
//!   poll that would be done under that lock.
//! - A buffer's bytes are written only after its mapping succeeded, as wgpu panics otherwise.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// The frames there is memory for: one drawn, one waiting and one being written.
pub(crate) const BUFFERS: usize = 3;

/// The width and height of a frame, in pixels.
type Size = (u32, u32);

/// Why a frame was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotWritten {
    /// No buffer is free yet: each holds a frame drawn or waiting, or is on its way back or being
    /// made on another thread. Write again once one is said to be free, or after a short while;
    /// see [`RenderState::live_frames`](crate::RenderState::live_frames).
    NoneFree,
    /// The sizes and the bytes do not agree, or the GPU takes no such size.
    Refused,
    /// The GPU gave no buffer: it has no memory left, or is lost.
    Gone,
}

/// The buffers of one picture that moves, for the one thread that writes its frames. From
/// [`RenderState::live_frames`](crate::RenderState::live_frames).
pub struct LiveFrames {
    device: wgpu::Device,
    id: u64,
    version: u64,
    longest: u32,
    largest: u64,
    shared: Arc<Shared>,
}

/// One whole frame of a picture that moves: BGRA, opaque. Its buffer is written again once the
/// last clone is gone and the GPU has copied it.
#[derive(Clone)]
pub struct LiveImage(Arc<Frame>);

struct Frame {
    id: u64,
    version: u64,
    size: Size,
    buffer: wgpu::Buffer,
    round: u64,
    /// Whether the GPU was told to copy it, so that it is no longer mapped.
    drawn: AtomicBool,
    /// Where the buffer goes back to, unless the picture is gone.
    shared: Weak<Shared>,
}

struct Shared {
    held: Mutex<Held<wgpu::Buffer>>,
    /// Called when a buffer is free again.
    freed: Box<dyn Fn() + Send + Sync>,
}

/// Who holds which of the [`BUFFERS`], with no GPU in it. A buffer is of the round it was made
/// in: a new size starts a new round, and what comes back from an earlier one is not kept.
struct Held<B> {
    size: Size,
    round: u64,
    /// How many of this round there are, free or not.
    made: usize,
    free: Vec<B>,
    /// One could not be made or mapped, not said yet.
    failed: bool,
}

impl<B> Held<B> {
    fn new() -> Self {
        Self {
            size: (0, 0),
            round: 0,
            made: 0,
            free: Vec::new(),
            failed: false,
        }
    }

    /// Starts a round if `size` is new, and gives the free buffers of the last to be dropped.
    fn resize(&mut self, size: Size) -> Vec<B> {
        if size == self.size {
            return Vec::new();
        }
        self.size = size;
        self.round += 1;
        self.made = 0;
        self.failed = false;
        std::mem::take(&mut self.free)
    }

    /// Whether one more may be made: it counts from now on.
    fn may_make(&mut self) -> bool {
        let may = self.made < BUFFERS;
        self.made += usize::from(may);
        may
    }

    /// A buffer of `round` is mapped and nobody's: kept, or given back to be dropped.
    fn back(&mut self, round: u64, buffer: B) -> Option<B> {
        if round != self.round {
            return Some(buffer);
        }
        self.free.push(buffer);
        None
    }

    /// A buffer of `round` could not be mapped: another may be made in its place.
    fn lost(&mut self, round: u64) {
        if round == self.round {
            self.made = self.made.saturating_sub(1);
            self.failed = true;
        }
    }
}

impl Shared {
    fn held(&self) -> MutexGuard<'_, Held<wgpu::Buffer>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn back(&self, round: u64, buffer: wgpu::Buffer) {
        // Dropped with no lock held.
        let old = self.held().back(round, buffer);
        if old.is_none() {
            (self.freed)();
        }
    }
}

/// Asks for `buffer`'s mapping, which comes once the GPU is done with it. It then goes back to
/// `shared`, or goes if the picture is gone.
fn ask_for_mapping(shared: Weak<Shared>, round: u64, buffer: &wgpu::Buffer) {
    let mapped = buffer.clone();
    buffer.map_async(wgpu::MapMode::Write, .., move |result| {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        match result {
            Ok(()) => shared.back(round, mapped),
            Err(_) => shared.held().lost(round),
        }
    });
}

/// A frame's bytes a row in its buffer, which the GPU wants at a multiple of 256.
fn padded_row(width: u32) -> u64 {
    (u64::from(width) * 4).next_multiple_of(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT))
}

impl LiveFrames {
    pub(crate) fn new(
        device: &wgpu::Device,
        id: u64,
        freed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let limits = device.limits();
        Self {
            device: device.clone(),
            id,
            version: 0,
            longest: limits.max_texture_dimension_2d,
            largest: limits.max_buffer_size,
            shared: Arc::new(Shared {
                held: Mutex::new(Held::new()),
                freed: Box::new(freed),
            }),
        }
    }

    /// Copies a frame of `size` pixels, whose `rows` are `stride` bytes each, into a free buffer.
    /// Never waits for the GPU or the UI thread.
    pub fn write(
        &mut self,
        size: (u32, u32),
        stride: u32,
        rows: &[u8],
    ) -> Result<LiveImage, NotWritten> {
        let bytes = self.length(size, stride, rows).ok_or(NotWritten::Refused)?;
        let (round, buffer) = self.free(size, bytes)?;
        let (row, padded) = (size.0 as usize * 4, bytes as usize / size.1 as usize);
        let mut view = buffer.get_mapped_range_mut(..);
        for (at, from) in rows.chunks_exact(stride as usize).enumerate() {
            let start = at * padded;
            view.slice(start..start + row).copy_from_slice(&from[..row]);
        }
        drop(view);
        self.version += 1;
        Ok(LiveImage(Arc::new(Frame {
            id: self.id,
            version: self.version,
            size,
            buffer,
            round,
            drawn: AtomicBool::new(false),
            shared: Arc::downgrade(&self.shared),
        })))
    }

    /// The bytes of a frame's buffer, or `None` if its sizes and its `rows` do not agree or the
    /// GPU takes no such size.
    fn length(&self, (width, height): Size, stride: u32, rows: &[u8]) -> Option<u64> {
        let sides = 1..=self.longest;
        let bytes = padded_row(width).checked_mul(u64::from(height))?;
        let agrees = u64::from(stride) >= u64::from(width) * 4
            && u64::try_from(rows.len()).ok()? == u64::from(stride) * u64::from(height);
        let fits = sides.contains(&width) && sides.contains(&height) && bytes <= self.largest;
        (agrees && fits).then_some(bytes)
    }

    /// A free buffer of `bytes`, mapped, and its round.
    fn free(&self, size: Size, bytes: u64) -> Result<(u64, wgpu::Buffer), NotWritten> {
        let (old, free, round, make) = {
            let mut held = self.shared.held();
            let old = held.resize(size);
            let free = held.free.pop();
            let make = free.is_none() && held.may_make();
            (old, free, held.round, make)
        };
        drop(old);
        if let Some(buffer) = free {
            return Ok((round, buffer));
        }
        if make {
            self.make(round, bytes);
        }
        // What was asked for and is ready comes back in here.
        let polled = self.device.poll(wgpu::PollType::Poll);
        let mut held = self.shared.held();
        if let Some(buffer) = held.free.pop() {
            return Ok((round, buffer));
        }
        if std::mem::take(&mut held.failed) || polled.is_err() {
            return Err(NotWritten::Gone);
        }
        Err(NotWritten::NoneFree)
    }

    /// Makes a buffer of `bytes` and asks for its mapping, which says whether it was made.
    fn make(&self, round: u64, bytes: u64) {
        // Errors would otherwise end the process: this thread's go to these scopes, unread, as
        // the mapping's own result tells.
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let invalid = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Live Picture Buffer"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        // Whether it is mapped cannot be asked, so its mapping is asked for as any other's.
        buffer.unmap();
        ask_for_mapping(Arc::downgrade(&self.shared), round, &buffer);
        drop(invalid);
        drop(memory);
    }
}

impl LiveImage {
    /// Its width and height, in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.0.size
    }

    pub(crate) fn id(&self) -> u64 {
        self.0.id
    }

    pub(crate) fn version(&self) -> u64 {
        self.0.version
    }

    /// Records the copy of it into `texture`, which has its size.
    pub(crate) fn copy_to(&self, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) {
        let frame = &self.0;
        if !frame.drawn.swap(true, Ordering::AcqRel) {
            frame.buffer.unmap();
        }
        encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: &frame.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: u32::try_from(padded_row(frame.size.0)).ok(),
                    rows_per_image: Some(frame.size.1),
                },
            },
            texture.as_image_copy(),
            texture.size(),
        );
    }
}

impl std::fmt::Debug for LiveImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (width, height) = self.0.size;
        write!(f, "LiveImage({width} x {height}, {})", self.0.version)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        if *self.drawn.get_mut() {
            ask_for_mapping(self.shared.clone(), self.round, &self.buffer);
        } else {
            shared.back(self.round, self.buffer.clone());
        }
    }
}

#[cfg(test)]
mod tests;
