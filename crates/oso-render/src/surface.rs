//! The surface's side of a frame (ADR 0258): its drawable is acquired first, and the frame is
//! built and presented into it after, so that a frame the surface cannot take is not built. A
//! surface that gives none is recovered as wgpu documents, with a limit on retries.
//!
//! Must not depend on: the window or its event loop; the caller asks for frames, and passes
//! the window's size as a function to call only when the surface is configured again.

#[cfg(feature = "dev")]
use crate::FrameTimes;
use crate::atlas::RasterBudget;
use crate::{
    GLYPH_FLOOR, GLYPH_TIME, MAX_RETRIES, Origins, Pane, Redraw, RenderError, RenderState,
};

/// What to do after asking the surface for the next texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceAction {
    /// Draw and present the frame.
    Draw,
    /// Draw and present the frame, then configure the surface again.
    DrawThenReconfigure,
    /// Configure the surface again and retry the frame.
    Reconfigure,
    /// Create the surface again, configure it and retry the frame.
    Recreate,
    /// Skip this frame and retry it.
    Retry,
    /// Skip this frame. A later event requests the next one.
    Skip,
    /// Skip this frame and report an error.
    Fail,
}

/// Counts one more frame that failed to draw. Returns the new count and
/// whether to request another redraw at once.
///
/// Under `ControlFlow::Wait` a retry that never succeeds would redraw as fast
/// as the event loop runs, so retries stop after `MAX_RETRIES`. The next
/// event (input, resize, visibility) starts a new attempt.
pub(crate) fn count_failed_frame(failed_frames: u8) -> (u8, bool) {
    let failed_frames = failed_frames.saturating_add(1);
    (failed_frames, failed_frames <= MAX_RETRIES)
}

/// Maps the result of `Surface::get_current_texture` to the recovery that
/// wgpu documents for it. `None` means there is no surface, because creating
/// it again failed, so it is created again.
pub(crate) fn surface_action(status: Option<&wgpu::CurrentSurfaceTexture>) -> SurfaceAction {
    use wgpu::CurrentSurfaceTexture as S;
    let Some(status) = status else {
        return SurfaceAction::Recreate;
    };
    match status {
        S::Success(_) => SurfaceAction::Draw,
        S::Suboptimal(_) => SurfaceAction::DrawThenReconfigure,
        S::Outdated => SurfaceAction::Reconfigure,
        S::Lost => SurfaceAction::Recreate,
        S::Timeout => SurfaceAction::Retry,
        // The caller is told the frame is owed once the window is visible again.
        S::Occluded => SurfaceAction::Skip,
        S::Validation => SurfaceAction::Fail,
    }
}

/// What [`RenderState::acquire`] got from the surface.
#[must_use = "a drawable must be drawn, and a frame not drawn may be owed"]
#[derive(Debug)]
pub enum Acquired {
    /// The next frame's drawable: build the frame, then draw it with [`RenderState::draw`].
    Ready(Drawable),
    /// The surface gave none; build nothing. What to ask the window for, as for any frame.
    NotNow(Redraw),
}

/// The drawable one frame draws into, from [`RenderState::acquire`]. Dropping it discards it.
#[derive(Debug)]
pub struct Drawable {
    output: wgpu::SurfaceTexture,
    action: SurfaceAction,
    /// How long the surface took to give it.
    waited: std::time::Duration,
}

impl RenderState {
    /// Recovers from a surface that gave no texture, and asks for a redraw
    /// to retry the frame unless retries are exhausted. `window_size` is as
    /// in [`Self::render`].
    fn recover(
        &mut self,
        action: SurfaceAction,
        window_size: &dyn Fn() -> (u32, u32),
    ) -> Result<Redraw, RenderError> {
        match action {
            SurfaceAction::Reconfigure => {
                let (width, height) = window_size();
                self.configure(width, height);
            }
            SurfaceAction::Recreate => {
                // Drop the old surface first. DXGI allows one swapchain per
                // window and Vulkan fails with NATIVE_WINDOW_IN_USE, and the
                // failed configure would panic in wgpu's default error handler.
                self.surface = None;
                let surface = self
                    .instance
                    .create_surface(self.target.clone())
                    .map_err(|e| RenderError::RecreateSurface(e.to_string()))?;
                surface.configure(&self.device, &self.config);
                self.surface = Some(surface);
            }
            SurfaceAction::Retry => {}
            SurfaceAction::Fail => return Err(RenderError::SurfaceValidation),
            SurfaceAction::Skip => return Ok(Redraw::WhenVisible),
            SurfaceAction::Draw | SurfaceAction::DrawThenReconfigure => {
                return Ok(Redraw::NotNeeded);
            }
        }
        let retry;
        (self.failed_frames, retry) = count_failed_frame(self.failed_frames);
        if retry {
            Ok(Redraw::Needed)
        } else if self.failed_frames == MAX_RETRIES + 1 {
            Err(RenderError::RetriesExhausted)
        } else {
            Ok(Redraw::NotNeeded)
        }
    }

    /// Asks the surface for the drawable of the next frame, before the frame is built, so that
    /// it is built from the newest state and a frame the surface cannot take is not built at
    /// all (ADR 0258).
    ///
    /// `window_size` returns the window's current size in physical pixels.
    /// It is called only when the surface must be configured again, since
    /// asking the window can be a blocking round trip (for example to the X
    /// server).
    ///
    /// # Errors
    ///
    /// The surface failed in a way that retrying does not fix, as [`RenderError`] says.
    pub fn acquire(
        &mut self,
        window_size: &dyn Fn() -> (u32, u32),
    ) -> Result<Acquired, RenderError> {
        let started = std::time::Instant::now();
        let current = self
            .surface
            .as_ref()
            .map(wgpu::Surface::get_current_texture);
        let action = surface_action(current.as_ref());
        match current {
            Some(
                wgpu::CurrentSurfaceTexture::Success(output)
                | wgpu::CurrentSurfaceTexture::Suboptimal(output),
            ) => Ok(Acquired::Ready(Drawable {
                output,
                action,
                waited: started.elapsed(),
            })),
            other => {
                log::debug!("no surface texture: {other:?}");
                self.recover(action, window_size).map(Acquired::NotNow)
            }
        }
    }

    /// Draws `panes` into `drawable`, from [`Self::acquire`], and presents it. Under cards
    /// ([`Self::set_cards`]) they are placed at `origins` (ADR 0298); without, those are not
    /// read.
    ///
    /// `window_size` is as in [`Self::acquire`].
    ///
    /// Returns [`Redraw::Needed`] when glyphs were left for the next frame
    /// to rasterize.
    pub fn draw(
        &mut self,
        drawable: Drawable,
        (panes, origins): (&[Pane<'_>], Origins<'_>),
        window_size: &dyn Fn() -> (u32, u32),
    ) -> Redraw {
        let started = std::time::Instant::now();
        let mut budget = RasterBudget::until(GLYPH_FLOOR, started + GLYPH_TIME);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let alpha = self.background_alpha;
        let work = self.prepare_frame(&mut encoder, (panes, origins), &mut budget, alpha);
        let prepared = started.elapsed();
        log::trace!("frame prepared in {prepared:?}");

        let Drawable {
            output,
            action,
            waited,
        } = drawable;
        let target = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.painter.encode(&mut encoder, &target);

        self.queue.submit(std::iter::once(encoder.finish()));
        self.painter.recall();
        output.present();
        let presented = started.elapsed();
        log::trace!("frame presented {presented:?} after it started");
        #[cfg(feature = "dev")]
        {
            self.last_frame = FrameTimes {
                acquired: waited,
                prepared,
                presented,
                scene: work.scene,
                rows_shaped: work.rows.shaped,
                rows_reused: work.rows.reused,
                rows_restored: work.rows.restored,
                glyphs_rasterized: work.glyphs,
                bytes_uploaded: work.bytes,
            };
        }
        #[cfg(not(feature = "dev"))]
        let _ = work;
        self.acquire_waited = waited;
        self.failed_frames = 0;
        self.presented += 1;

        // Configure only after presenting: no surface texture may be alive.
        // Only a size change is fixed here; reconfiguring with the same size
        // would cost a GPU wait on every frame without clearing the status.
        if action == SurfaceAction::DrawThenReconfigure {
            let (width, height) = window_size();
            if width != self.config.width || height != self.config.height {
                self.configure(width, height);
            }
        }

        if budget.exhausted {
            Redraw::Needed
        } else {
            Redraw::NotNeeded
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SurfaceAction, count_failed_frame, surface_action};
    use crate::MAX_RETRIES;
    use wgpu::CurrentSurfaceTexture as S;

    // --- Surface status mapping ---
    // `Success` and `Suboptimal` carry a texture and need a GPU to construct.

    #[test]
    fn outdated_reconfigures() {
        assert_eq!(
            surface_action(Some(&S::Outdated)),
            SurfaceAction::Reconfigure
        );
    }

    #[test]
    fn missing_surface_is_created_again() {
        assert_eq!(surface_action(None), SurfaceAction::Recreate);
    }

    #[test]
    fn lost_recreates_the_surface() {
        assert_eq!(surface_action(Some(&S::Lost)), SurfaceAction::Recreate);
    }

    #[test]
    fn timeout_retries_the_frame() {
        assert_eq!(surface_action(Some(&S::Timeout)), SurfaceAction::Retry);
    }

    #[test]
    fn occluded_skips_the_frame() {
        assert_eq!(surface_action(Some(&S::Occluded)), SurfaceAction::Skip);
    }

    #[test]
    fn validation_fails_the_frame() {
        assert_eq!(surface_action(Some(&S::Validation)), SurfaceAction::Fail);
    }

    // --- Retry limit ---

    #[test]
    fn retries_stop_after_the_limit() {
        let mut failed = 0;
        let mut retries = 0;
        for _ in 0..100 {
            let retry;
            (failed, retry) = count_failed_frame(failed);
            retries += u32::from(retry);
        }
        assert_eq!(retries, u32::from(MAX_RETRIES));
    }

    #[test]
    fn failed_frame_count_saturates() {
        assert_eq!(count_failed_frame(u8::MAX), (u8::MAX, false));
    }
}
