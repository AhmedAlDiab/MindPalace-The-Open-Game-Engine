//! Shared scene description: cube, camera, light and the 2D HUD layout.

use mp_render_2d::{Font, QuadInstance, layout_text_into};
use mp_render_3d::{
    Camera3D, DirectionalLight, Mesh3D, ObjectUniform, SceneUniform, cube, rotation_y,
};
use mp_schema::TextAlign;

pub const HUD_TITLE: &str = "MIND PALACE";
pub const HUD_SUBTITLE: &str = "M4 HYBRID 3D";
pub const FONT_PATH: &str = "assets/fonts/silkscreen.msdf.json";
pub const CLEAR: mp_core::Color = mp_render_3d::Renderer3D::DEFAULT_CLEAR_COLOR;

/// Procedural unit cube (24 vertices / 36 indices).
pub fn cube_mesh(backend: &mut dyn mp_render::GpuBackend) -> Mesh3D {
    let (vertices, indices) = cube(1.0);
    Mesh3D::from_raw(backend, &vertices, &indices)
}

/// Fixed three-quarter view; far enough back that a portrait frustum never
/// clips the rotating cube.
pub fn camera(_aspect: f32) -> Camera3D {
    Camera3D::new(
        [3.0, 3.2, 7.6],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        45.0_f32.to_radians(),
        0.1,
        50.0,
    )
}

pub fn light() -> DirectionalLight {
    DirectionalLight::new([-0.5, -0.9, -0.6], [1.0, 0.95, 0.88], [0.10, 0.11, 0.16])
}

pub fn scene_uniform(aspect: f32) -> SceneUniform {
    SceneUniform::new(&camera(aspect), aspect, &light())
}

pub fn object_uniform(angle: f32) -> ObjectUniform {
    ObjectUniform::new(rotation_y(angle), [0.95, 0.45, 0.12, 1.0], 48.0, 0.6)
}

/// Append the HUD (one SDF panel + centred MSDF title and subtitle) for a
/// `width` x `height` pixel canvas. `font_slot` is the registered font texture.
pub fn build_hud(
    font: &Font,
    font_slot: u32,
    width: u32,
    height: u32,
    out: &mut Vec<QuadInstance>,
) {
    let w = width as f32;
    let h = height as f32;
    let title_size = (w * 0.075).clamp(28.0, 96.0);
    let sub_size = (w * 0.042).clamp(18.0, 56.0);
    let panel_size = [w * 0.88, title_size * 2.4];
    let center = [w * 0.5, h * 0.10];

    out.push(QuadInstance::sdf_with_layer(
        center,
        [panel_size[0] * 0.5, panel_size[1] * 0.5],
        0.0,
        title_size * 0.35,
        [0.04, 0.06, 0.14, 0.82],
        [0.35, 0.65, 1.0, 1.0],
        (title_size * 0.06).max(2.0),
        0.0,
    ));

    // Glyph origins are baselines; ~0.35 em centres cap-height text.
    let title_y = center[1] - title_size * 0.30 + title_size * 0.35;
    let sub_y = center[1] + title_size * 0.62 + sub_size * 0.35;
    layout_text_into(
        &font.meta,
        font_slot,
        HUD_TITLE,
        [center[0], title_y],
        title_size,
        [1.0, 1.0, 1.0, 1.0],
        1.0,
        Some(panel_size[0]),
        TextAlign::Center,
        out,
    );
    layout_text_into(
        &font.meta,
        font_slot,
        HUD_SUBTITLE,
        [center[0], sub_y],
        sub_size,
        [0.55, 0.80, 1.0, 1.0],
        1.0,
        Some(panel_size[0]),
        TextAlign::Center,
        out,
    );
}
