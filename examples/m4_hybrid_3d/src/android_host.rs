//! Android presentation host: 3D cube pass followed by the 2D HUD pass.

use std::sync::Arc;

use mp_android::{AndroidApp, AndroidAssetSource, AndroidPlatform, Game};
use mp_platform::{AssetSource, EngineShim, LifecycleEvent, PlatformEvent, UiCommand};
use mp_render::{FrameStatus, RenderManager, RenderPipeline};
use mp_render_2d::{CameraView, Font, QuadBatch, QuadInstance, RenderPipeline2D, Renderer2D};
use mp_render_3d::Renderer3D;

use crate::scene;

pub struct Hybrid3DHost {
    source: Arc<AndroidAssetSource>,
    renderer3d: Option<Renderer3D>,
    renderer2d: Option<Renderer2D>,
    font: Option<Font>,
    font_slot: u32,
    hud: QuadBatch,
    quads: Vec<QuadInstance>,
    angle: f32,
    hud_size: (u32, u32),
    /// Platform seam; only Back handling needs it in this base-only demo.
    shim: EngineShim<AndroidPlatform>,
    storage_probed: bool,
}

impl Hybrid3DHost {
    pub fn new(app: &AndroidApp) -> Self {
        Self {
            source: Arc::new(AndroidAssetSource::new(app.asset_manager())),
            renderer3d: None,
            renderer2d: None,
            font: None,
            font_slot: 0,
            hud: QuadBatch::new(),
            quads: Vec::with_capacity(64),
            angle: 0.0,
            hud_size: (0, 0),
            shim: EngineShim::new(AndroidPlatform::new(app.clone())),
            storage_probed: false,
        }
    }

    /// Create or rebuild the renderers whenever the surface format changes.
    fn ensure_renderers(&mut self, renderer: &mut RenderManager) -> bool {
        let Some(format) = renderer.surface_texture_format() else {
            return false;
        };
        let Some(mut backend) = renderer.backend() else {
            return false;
        };
        if let (Some(r2), Some(r3)) = (&mut self.renderer2d, &mut self.renderer3d) {
            return r2
                .rebuild_for_format(&mut backend, format)
                .and_then(|()| r3.rebuild_for_format(&mut backend, format))
                .inspect_err(|e| log::error!("format rebuild failed: {e}"))
                .is_ok();
        }
        let renderer3d = match Renderer3D::new(&mut backend, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                log::error!("3d renderer init failed: {error}");
                return false;
            }
        };
        let mut renderer2d = match Renderer2D::new(&mut backend, format) {
            Ok(renderer) => renderer,
            Err(error) => {
                log::error!("2d renderer init failed: {error}");
                renderer3d.destroy(&mut backend);
                return false;
            }
        };
        let source: &dyn AssetSource = &*self.source;
        let font = match Font::load_from_source(&mut backend, source, scene::FONT_PATH) {
            Ok(font) => font,
            Err(error) => {
                log::error!("font load failed: {error}");
                renderer2d.destroy(&mut backend);
                renderer3d.destroy(&mut backend);
                return false;
            }
        };
        self.font_slot = match renderer2d.register_texture(&mut backend, font.texture.id) {
            Ok(slot) => slot,
            Err(error) => {
                log::error!("font bind group failed: {error}");
                font.texture.destroy(&mut backend);
                renderer2d.destroy(&mut backend);
                renderer3d.destroy(&mut backend);
                return false;
            }
        };
        self.font = Some(font);
        self.renderer3d = Some(renderer3d);
        self.renderer2d = Some(renderer2d);
        self.hud_size = (0, 0);
        log::info!("hybrid 3d renderers ready format={format:?}");
        true
    }

    /// Rebuild the HUD only when the surface size changes.
    fn build_hud(&mut self, width: u32, height: u32) {
        if (width, height) == self.hud_size {
            return;
        }
        let Some(font) = self.font.as_ref() else {
            return;
        };
        self.quads.clear();
        scene::build_hud(font, self.font_slot, width, height, &mut self.quads);
        self.hud.clear();
        self.hud.extend(self.quads.iter().copied());
        self.hud_size = (width, height);
    }
}

impl Game for Hybrid3DHost {
    fn on_device_lost(&mut self) {
        self.renderer3d = None;
        self.renderer2d = None;
        self.font = None;
    }

    fn update(&mut self, delta_seconds: f32) {
        if delta_seconds.is_finite() && delta_seconds > 0.0 {
            self.angle = (self.angle + delta_seconds * 0.9).rem_euclid(std::f32::consts::TAU);
        }
    }

    fn on_lifecycle(&mut self, event: LifecycleEvent) {
        if matches!(event, LifecycleEvent::Resume) && !self.storage_probed {
            self.storage_probed = true;
            log::info!("storage probe: dispatching save+read on first resume");
            self.shim.storage_save("mp.launch.probe", b"1");
            self.shim.storage_read("mp.launch.probe");
        }
    }

    fn on_platform_event(&mut self, event: PlatformEvent) {
        match event {
            PlatformEvent::BackPress => {
                log::info!("back press: exiting to home");
                self.shim.dispatch(UiCommand::ExitToHome);
            }
            PlatformEvent::StorageEvent(payload) => {
                match mp_platform::decode_reply(&payload) {
                    mp_platform::StorageReply::Value { ref key, ref value }
                        if key == "mp.launch.probe" && value == b"1" =>
                    {
                        log::info!("storage probe ok");
                    }
                    reply if reply.key() == Some("mp.launch.probe") => {
                        // Never swallow a probe failure silently.
                        if matches!(reply, mp_platform::StorageReply::Written { .. }) {
                            log::info!("storage probe: write acknowledged ({reply:?})");
                        } else {
                            log::error!(
                                "storage probe FAILED: unexpected reply {reply:?} raw={}",
                                String::from_utf8_lossy(&payload)
                            );
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn render(&mut self, _renderer: &mut RenderManager) {}

    fn present(&mut self, renderer: &mut RenderManager) -> Option<FrameStatus> {
        if !self.ensure_renderers(renderer) {
            return None;
        }
        let (width, height) = renderer.size()?;
        self.build_hud(width, height);
        let aspect = width as f32 / height.max(1) as f32;

        let Self {
            renderer3d,
            renderer2d,
            hud,
            angle,
            ..
        } = self;
        let (Some(r3), Some(r2)) = (renderer3d.as_mut(), renderer2d.as_mut()) else {
            return None;
        };
        r3.set_scene_uniform(scene::scene_uniform(aspect));
        r3.set_object_uniform(scene::object_uniform(*angle));
        renderer.set_clear_color(scene::CLEAR);
        let camera = CameraView {
            x: width as f32 * 0.5,
            y: height as f32 * 0.5,
            zoom: 1.0,
            rotation_rad: 0.0,
        };
        let mut hud_pipeline = RenderPipeline2D::new(r2, hud, camera, None);
        let mut pipelines: [&mut dyn RenderPipeline; 2] = [r3, &mut hud_pipeline];
        Some(renderer.render_frame_with_pipelines(&mut pipelines))
    }
}
