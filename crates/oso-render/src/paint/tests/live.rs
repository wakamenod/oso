//! The frames of a picture that moves, in the GPU's own buffers (ADR 0357): written, dropped
//! undrawn, of a new size, left with a mapping under way, refused, and on a GPU that is lost.
//!
//! Must not depend on: a window or a font backend.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::gpu;
use crate::live::{BUFFERS, LiveFrames, LiveImage, NotWritten};

/// The buffers of a picture, and how often one was said to be free.
fn frames() -> (LiveFrames, Arc<AtomicUsize>) {
    let freed = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&freed);
    let frames = LiveFrames::new(&gpu().0, 7, move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    (frames, freed)
}

const SIZE: (u32, u32) = (2, 2);

/// Writes a frame of `size`, as its writer does when no buffer is free yet: it tries again. The
/// other tests draw on the same GPU, and a poll of theirs may be about to give one back.
fn soon(frames: &mut LiveFrames, size: (u32, u32)) -> LiveImage {
    let rows = vec![9; size.0 as usize * size.1 as usize * 4];
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match frames.write(size, size.0 * 4, &rows) {
            Err(NotWritten::NoneFree) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(1));
            }
            written => return written.expect("a buffer"),
        }
    }
}

/// Draws `image` into a texture and waits for the GPU, which takes back what it is done with.
fn copy(image: &LiveImage) {
    let (device, queue) = gpu();
    let (width, height) = image.size();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        usage: wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    image.copy_to(&mut encoder, &texture);
    queue.submit([encoder.finish()]);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the GPU is done");
}

#[test]
#[ignore = "needs a GPU"]
fn an_undrawn_frame_frees_its_buffer_at_once_and_a_drawn_one_after_the_gpu() {
    let (mut frames, freed) = frames();
    let mut held: Vec<_> = (0..BUFFERS).map(|_| soon(&mut frames, SIZE)).collect();
    let none = |frames: &mut LiveFrames, why: &str| {
        let written = frames.write(SIZE, 8, &[9; 16]);
        assert_eq!(written.err(), Some(NotWritten::NoneFree), "{why}");
    };
    none(&mut frames, "all are held");
    let before = freed.load(Ordering::Relaxed);
    let waiting = held.pop().expect("the third");
    let clone = waiting.clone();
    drop(waiting);
    none(&mut frames, "a clone holds it");
    drop(clone);
    assert_eq!(freed.load(Ordering::Relaxed), before + 1);
    let next = frames.write(SIZE, 8, &[9; 16]);
    held.push(next.expect("at once, the buffer of the one not drawn"));
    let drawn = held.remove(0);
    copy(&drawn);
    copy(&drawn);
    none(&mut frames, "drawn, and still held");
    drop(drawn);
    let image = soon(&mut frames, SIZE);
    assert_eq!((image.size(), image.version()), (SIZE, 5));
}

#[test]
#[ignore = "needs a GPU"]
fn a_new_size_has_buffers_of_its_own_and_frames_of_the_old_still_draw() {
    let (mut frames, _) = frames();
    let old: Vec<_> = (0..BUFFERS).map(|_| soon(&mut frames, SIZE)).collect();
    let new = soon(&mut frames, (1, 3));
    copy(&old[0]);
    copy(&new);
    drop(old);
    drop(new);
    let again: Vec<_> = (0..BUFFERS).map(|_| soon(&mut frames, (1, 3))).collect();
    assert_eq!(
        frames.write((1, 3), 4, &[3; 12]).err(),
        Some(NotWritten::NoneFree)
    );
    assert!(again.iter().all(|image| image.size() == (1, 3)));
}

#[test]
#[ignore = "needs a GPU"]
fn a_picture_that_goes_takes_nothing_back_with_a_mapping_under_way() {
    let (mut frames, freed) = frames();
    let [drawn, held, undrawn] = [SIZE; 3].map(|size| soon(&mut frames, size));
    copy(&drawn);
    copy(&held);
    // Asked to be mapped, and then nobody is there for the answer.
    drop(drawn);
    let before = freed.load(Ordering::Relaxed);
    drop(frames);
    assert_eq!(Arc::strong_count(&freed), 1, "nothing keeps the picture");
    drop(undrawn);
    copy(&held);
    drop(held);
    assert_eq!(freed.load(Ordering::Relaxed), before);
}

#[test]
#[ignore = "needs a GPU"]
fn sizes_that_lie_and_sizes_the_gpu_does_not_take_are_refused() {
    let (mut frames, _) = frames();
    let longest = gpu().0.limits().max_texture_dimension_2d;
    for (size, stride, length) in [
        ((2, 2), 8, 15),
        ((2, 2), 7, 14),
        ((2, 2), 8, 17),
        ((0, 2), 8, 16),
        ((2, 0), 8, 0),
        ((u32::MAX, 1), u32::MAX, 4),
        (
            (longest + 1, 1),
            (longest + 1) * 4,
            (longest as usize + 1) * 4,
        ),
    ] {
        let written = frames.write(size, stride, &vec![0; length]);
        assert_eq!(
            written.err(),
            Some(NotWritten::Refused),
            "{size:?}, {stride}"
        );
    }
}

// Only here: a second device beside the tests' one crashes some Vulkan loaders (ADR 0038).
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a GPU"]
fn a_gpu_that_is_lost_is_said_and_ends_nothing() {
    let (device, _queue) = super::another_gpu();
    let mut frames = LiveFrames::new(&device, 7, || {});
    let (first, second) = (soon(&mut frames, SIZE), soon(&mut frames, SIZE));
    let mut write = || frames.write(SIZE, 8, &[5; 16]);
    drop(second);
    device.destroy();
    // One may still be free. After it the GPU has none to give.
    let _free = write();
    assert_eq!(write().err(), Some(NotWritten::Gone));
    drop(first);
}
