//! Offscreen 2D renderer used by `mp snap` and screenshot tests.
//!
//! Owns a [`mp_render::WgpuBackend`], a primary offscreen [`mp_render::RenderTargetInfo`], a
//! [`Renderer2D`], and a reusable [`mp_render::CommandList`]. `RenderTargetRef::Surface`
//! resolves internally to the primary offscreen target.

use mp_core::Color;
use mp_render::{
    CommandList, GpuBackend, GpuContext, RenderError, RenderTargetDesc, RenderTargetInfo,
    RenderTargetRef, TextureFormat, TextureId, WgpuBackend,
};

use crate::batch::QuadBatch;
use crate::pipeline::{CameraView, ViewportRect};
use crate::quad::QuadInstance;
use crate::renderer::Renderer2D;

/// Offscreen target plus a [`Renderer2D`].
pub struct HeadlessRenderer {
    pub(crate) backend: WgpuBackend,
    pub(crate) target: RenderTargetInfo,
    pub(crate) renderer: Renderer2D,
    pub(crate) batch: QuadBatch,
    pub(crate) cmd: CommandList,
    pub(crate) width: u32,
    pub(crate) height: u32,
    last_draw_calls: u64,
    last_batch_count: u64,
}

impl HeadlessRenderer {
    /// Create a new instance.
    pub fn new(width: u32, height: u32) -> Result<Self, RenderError> {
        let width = width.max(1);
        let height = height.max(1);
        let mut backend = WgpuBackend::new_headless()?;
        let format = TextureFormat::Rgba8UnormSrgb;
        let target = backend.create_render_target(&RenderTargetDesc {
            label: "mp-headless-target",
            width,
            height,
            color_format: format,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: true,
            copy_src: true,
        })?;
        backend.set_surface_target(Some(target.id));
        let renderer = match Renderer2D::new(&mut backend, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                backend.set_surface_target(None);
                backend.destroy_render_target(target.id);
                return Err(RenderError::Shader(error));
            }
        };
        log::info!(
            "headless 2d renderer: {} ({:?}) {}x{}",
            backend.gpu().adapter.get_info().name,
            backend.gpu().adapter.get_info().backend,
            width,
            height
        );
        Ok(Self {
            backend,
            target,
            renderer,
            batch: QuadBatch::new(),
            cmd: CommandList::with_capacity(64 * 1024, 32, 8, 128),
            width,
            height,
            last_draw_calls: 0,
            last_batch_count: 0,
        })
    }

    /// Size.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// GPU.
    pub fn gpu(&self) -> &GpuContext {
        self.backend.gpu()
    }

    /// Backend.
    pub fn backend(&self) -> &WgpuBackend {
        &self.backend
    }

    /// Backend mut.
    pub fn backend_mut(&mut self) -> &mut WgpuBackend {
        &mut self.backend
    }

    /// Target info.
    pub fn target_info(&self) -> RenderTargetInfo {
        self.target
    }

    /// Renderer.
    pub fn renderer(&self) -> &Renderer2D {
        &self.renderer
    }

    /// Renderer mut.
    pub fn renderer_mut(&mut self) -> &mut Renderer2D {
        &mut self.renderer
    }

    /// Number of instanced draw ranges emitted in the most recent non-empty render.
    pub fn last_draw_calls(&self) -> u64 {
        self.last_draw_calls
    }

    /// Number of non-empty quad batches in the most recent non-empty render.
    pub fn last_batch_count(&self) -> u64 {
        self.last_batch_count
    }

    /// Borrow both the backend and 2D renderer mutably for texture slot updates.
    pub fn split_backend_and_renderer(&mut self) -> (&mut WgpuBackend, &mut Renderer2D) {
        (&mut self.backend, &mut self.renderer)
    }

    /// Render one frame using an sRGB clear colour.
    pub fn render(
        &mut self,
        clear: Color,
        instances: &[QuadInstance],
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
    ) {
        self.render_pass(Some(clear), instances, canvas, camera, viewport, None);
        if !instances.is_empty() {
            let draws = self.batch.draw_ranges().len() as u64;
            self.last_draw_calls = draws.max(1);
            self.last_batch_count = 1;
        }
    }

    /// Register a texture handle with the owned 2D renderer (slot 0 is white).
    pub fn register_texture(&mut self, texture: TextureId) -> Result<u32, String> {
        self.renderer.register_texture(&mut self.backend, texture)
    }

    /// Register or replace a texture handle at a specific slot (`slot > 0`).
    pub fn register_texture_at(
        &mut self,
        slot: u32,
        texture: TextureId,
    ) -> Result<Option<TextureId>, String> {
        self.renderer
            .register_texture_at(&mut self.backend, slot, texture)
    }

    /// Clear the target once, let `record` add passes into the same command list, then submit.
    pub fn render_with<F>(&mut self, clear: Color, record: F)
    where
        F: FnOnce(
            &mut WgpuBackend,
            &mut CommandList,
            RenderTargetRef,
            &mut Renderer2D,
            &mut QuadBatch,
        ),
    {
        self.render_with_clear(Some(clear), record);
    }

    /// Optionally clear the target, let `record` add passes into the same command list, then submit.
    pub fn render_with_clear<F>(&mut self, clear: Option<Color>, record: F)
    where
        F: FnOnce(
            &mut WgpuBackend,
            &mut CommandList,
            RenderTargetRef,
            &mut Renderer2D,
            &mut QuadBatch,
        ),
    {
        self.renderer.begin_frame();
        self.cmd.reset();
        let target_ref = RenderTargetRef::Offscreen(self.target.id);
        if let Some(clear) = clear {
            self.cmd
                .clear_target("mp-headless-clear", target_ref, clear);
        }
        record(
            &mut self.backend,
            &mut self.cmd,
            target_ref,
            &mut self.renderer,
            &mut self.batch,
        );
        if let Err(error) = self.backend.submit(&self.cmd) {
            log::error!("headless submit failed: {error}");
        }
    }

    /// Copy the last rendered frame into tightly packed RGBA8 bytes.
    pub fn read_rgba(&self) -> Result<Vec<u8>, RenderError> {
        self.backend.read_render_target_rgba(self.target.id)
    }

    /// Compile and submit a [`mp_render::RenderGraph`] on the headless backend.
    pub fn render_graph(&mut self, graph: &mut mp_render::RenderGraph) -> Result<(), RenderError> {
        self.backend.submit_graph(graph)
    }

    /// Change the WGSL source, keeping the old pipeline if validation fails.
    pub fn set_sdf_shader(&mut self, source: &str) -> bool {
        self.renderer.set_shader(&mut self.backend, source)
    }

    /// Adapter info.
    pub fn adapter_info(&self) -> mp_render::AdapterInfo {
        self.backend.adapter_info()
    }
}

#[test]
fn headless_target_rejects_oversized_dimensions() {
    assert!(HeadlessRenderer::new(u32::MAX, 1).is_err());
}

#[test]
fn rgba_texture_validation_error_returns_asset_error() {
    let mut h = HeadlessRenderer::new(8, 8).unwrap();
    let w = h.backend().limits().max_texture_dimension_2d + 1;
    if w <= 16384 {
        assert!(matches!(
            crate::Texture2D::from_rgba8(
                h.backend_mut(),
                w,
                1,
                &vec![0; w as usize * 4],
                false,
                "limit"
            ),
            Err(crate::AssetError::Texture(_))
        ));
    }
}
