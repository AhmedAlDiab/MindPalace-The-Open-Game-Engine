//! Optional custom render stage hosted ahead of the 2D/UI passes.
//!
//! This trait lives in `mp_runtime` so games can plug in 3D or custom GPU
//! passes without `mp_runtime`, `mp_player_host`, or `mp_runner` depending on
//! `mp_render_3d`. Pure 2D games leave [`crate::GamePlugin::render_stage`] at
//! its default `None` implementation and pay zero code-size overhead.

use mp_render::FrameContext;

use crate::GameApp;

/// Boxed future returned by [`crate::GamePlugin::render_stage_async`].
pub type RenderStageFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Option<Box<dyn RenderStage>>> + 'a>>;

/// A custom GPU pass executed before the 2D sprite and UI passes.
pub trait RenderStage: Send {
    /// Human-readable stage identifier for diagnostics.
    fn name(&self) -> &'static str;

    /// Whether this stage clears the colour attachment itself.
    ///
    /// When `true` (the default), the host skips the initial clear pass and
    /// subsequent 2D/UI passes composite directly over this stage's output
    /// using `LoadOp::Load`.
    fn clears_color(&self) -> bool {
        true
    }

    /// Update CPU-side uniforms or dynamic geometry from the simulation state
    /// before the frame command encoder starts.
    ///
    /// Use `app.unscaled_dt()`, `app.world_dt()`, or `app.tick()` for timing
    /// instead of `std::time::Instant::now()`, which panics on
    /// `wasm32-unknown-unknown`.
    fn prepare(&mut self, app: &GameApp, width: u32, height: u32);

    /// Record draw commands into the shared frame command encoder.
    fn draw(&mut self, frame: &mut FrameContext<'_>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GameApp, GamePlugin};
    use mp_render::{
        AsyncBackend, AsyncGpuBackend, GpuBackend, HeadlessRecorderBackend, TextureFormat,
    };
    use std::future::Future;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    fn noop_block_on<F: Future>(fut: F) -> F::Output {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn noop(_: *const ()) {}
        const VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        // SAFETY: The vtable methods never dereference the null pointer.
        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
        let mut cx = Context::from_waker(&waker);
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => out,
            Poll::Pending => panic!("test future unexpectedly returned Pending"),
        }
    }

    struct DummyStage(&'static str);

    impl RenderStage for DummyStage {
        fn name(&self) -> &'static str {
            self.0
        }

        fn prepare(&mut self, _app: &GameApp, _width: u32, _height: u32) {}

        fn draw(&mut self, _frame: &mut FrameContext<'_>) {}
    }

    struct SyncOnlyPlugin;

    impl GamePlugin for SyncOnlyPlugin {
        fn register(&self, _app: &mut GameApp) {}

        fn render_stage(
            &self,
            _backend: &mut dyn GpuBackend,
            _format: TextureFormat,
        ) -> Option<Box<dyn RenderStage>> {
            Some(Box::new(DummyStage("sync-stage")))
        }
    }

    struct AsyncStagePlugin;

    impl GamePlugin for AsyncStagePlugin {
        fn register(&self, _app: &mut GameApp) {}

        fn render_stage_async<'a>(
            &'a self,
            backend: AsyncBackend<'a>,
            _format: TextureFormat,
        ) -> RenderStageFuture<'a> {
            Box::pin(async move {
                backend
                    .validate_wgsl_async("stage-wgsl", "@vertex fn vs_main() {}")
                    .await
                    .ok()?;
                Some(Box::new(DummyStage("async-stage")) as Box<dyn RenderStage>)
            })
        }
    }

    #[test]
    fn default_render_stage_async_delegates_to_sync_render_stage() {
        let mut inner = HeadlessRecorderBackend::new();
        let plugin: &dyn GamePlugin = &SyncOnlyPlugin;
        let stage = noop_block_on(plugin.render_stage_async(
            AsyncBackend::Headless(&mut inner),
            TextureFormat::Rgba8UnormSrgb,
        ));
        assert_eq!(stage.unwrap().name(), "sync-stage");
    }

    #[test]
    fn custom_render_stage_async_is_object_safe_and_uses_async_backend() {
        let mut inner = HeadlessRecorderBackend::new();
        let plugin: &dyn GamePlugin = &AsyncStagePlugin;
        let stage = noop_block_on(plugin.render_stage_async(
            AsyncBackend::Headless(&mut inner),
            TextureFormat::Rgba8UnormSrgb,
        ));
        assert_eq!(stage.unwrap().name(), "async-stage");
    }
}
