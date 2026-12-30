//! Frame and view types for the browser hybrid 3D render host.

use mp_render_3d::{MaterialId, MeshSlice3D};

/// Per-frame callback view of the hybrid renderer.
pub struct Hybrid3DView<'a> {
    /// Loaded MSDF font used for the 2D HUD overlay.
    pub font: &'a mp_render_2d::Font,
    /// Texture slot bound to [`Self::font`].
    pub font_slot: u32,
    /// Default unit cube mesh slice owned by the active [`mp_render_3d::Renderer3D`].
    pub default_mesh: MeshSlice3D,
    /// Default material identifier owned by the active [`mp_render_3d::Renderer3D`].
    pub default_material: MaterialId,
    /// Current backing-store canvas width in pixels.
    pub width: u32,
    /// Current backing-store canvas height in pixels.
    pub height: u32,
    /// Clamped frame delta time in seconds.
    pub delta_seconds: f32,
    /// Read-only runtime state carrying browser-routed keyboard, touch, cursor,
    /// wheel, pointer-lock, and gamepad input for this frame.
    pub app: &'a mp_runtime::GameApp,
}

/// Uniforms, optional multi-object draw list, lighting rig, and clear colour
/// returned by a hybrid 3D frame callback.
pub struct Hybrid3DFrame {
    /// Camera and lighting uniform block for the 3D stage.
    pub scene: mp_render_3d::SceneUniform,
    /// Per-object transform uniform block for the single-object 3D mesh path.
    pub object: mp_render_3d::ObjectUniform,
    /// Optional 3D camera used when rendering [`Self::draw_list`] (defaults to
    /// [`mp_render_3d::Camera3D::default`]).
    pub camera: Option<mp_render_3d::Camera3D>,
    /// Optional directional light used when rendering [`Self::draw_list`]
    /// (defaults to [`mp_render_3d::DirectionalLight::default`]).
    pub light: Option<mp_render_3d::DirectionalLight>,
    /// Optional directional light with cascaded shadow map (CSM) configuration
    /// used when rendering via `Renderer3D::draw_list_lit`.
    pub directional_light_3d: Option<mp_render_3d::DirectionalLight3D>,
    /// Optional local light rig (point/spot lights) used when rendering via
    /// `Renderer3D::draw_list_lit`.
    pub light_rig: Option<mp_render_3d::LightRig3D>,
    /// Optional multi-object draw list rendered via `Renderer3D::draw_list` or
    /// `Renderer3D::draw_list_lit`.
    pub draw_list: Option<mp_render_3d::DrawList3D>,
    /// Background clear colour for the colour attachment.
    pub clear_color: mp_render::Color,
}

impl Hybrid3DFrame {
    /// Construct a single-object hybrid frame from pre-built uniforms.
    pub fn single(
        scene: mp_render_3d::SceneUniform,
        object: mp_render_3d::ObjectUniform,
        clear_color: mp_render::Color,
    ) -> Self {
        Self {
            scene,
            object,
            camera: None,
            light: None,
            directional_light_3d: None,
            light_rig: None,
            draw_list: None,
            clear_color,
        }
    }

    /// Construct a multi-object hybrid frame backed by a [`mp_render_3d::DrawList3D`].
    ///
    /// The active viewport aspect ratio is applied when submitting the frame in
    /// the hybrid render host.
    pub fn from_draw_list(
        camera: mp_render_3d::Camera3D,
        light: mp_render_3d::DirectionalLight,
        draw_list: mp_render_3d::DrawList3D,
        clear_color: mp_render::Color,
    ) -> Self {
        let scene = mp_render_3d::SceneUniform::new(&camera, 1.0, &light);
        Self {
            scene,
            object: mp_render_3d::ObjectUniform::new(
                mp_render_3d::camera::IDENTITY,
                [1.0, 1.0, 1.0, 1.0],
                32.0,
                0.5,
            ),
            camera: Some(camera),
            light: Some(light),
            directional_light_3d: None,
            light_rig: None,
            draw_list: Some(draw_list),
            clear_color,
        }
    }

    /// Construct a lit multi-object hybrid frame rendered via
    /// `Renderer3D::draw_list_lit` with point/spot lights and optional CSM shadows.
    pub fn from_draw_list_lit(
        camera: mp_render_3d::Camera3D,
        light: mp_render_3d::DirectionalLight3D,
        light_rig: mp_render_3d::LightRig3D,
        draw_list: mp_render_3d::DrawList3D,
        clear_color: mp_render::Color,
    ) -> Self {
        let legacy = light.to_legacy();
        let scene = mp_render_3d::SceneUniform::new(&camera, 1.0, &legacy);
        Self {
            scene,
            object: mp_render_3d::ObjectUniform::new(
                mp_render_3d::camera::IDENTITY,
                [1.0, 1.0, 1.0, 1.0],
                32.0,
                0.5,
            ),
            camera: Some(camera),
            light: Some(legacy),
            directional_light_3d: Some(light),
            light_rig: Some(light_rig),
            draw_list: Some(draw_list),
            clear_color,
        }
    }

    /// Attach a [`mp_render_3d::LightRig3D`] so the frame renders through
    /// `Renderer3D::draw_list_lit`.
    pub fn with_light_rig(mut self, light_rig: mp_render_3d::LightRig3D) -> Self {
        self.light_rig = Some(light_rig);
        self
    }

    /// Attach a [`mp_render_3d::DirectionalLight3D`] with CSM shadow settings
    /// so the frame renders through `Renderer3D::draw_list_lit`.
    pub fn with_directional_light_3d(mut self, light: mp_render_3d::DirectionalLight3D) -> Self {
        self.directional_light_3d = Some(light);
        self.light = Some(light.to_legacy());
        self
    }
}
