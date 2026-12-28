//! Custom `Material2d` draw dispatch for the desktop preview and screenshots.

use std::path::Path;

use mp_core::Color;
use mp_render::{CommandList, GpuBackend, RenderTargetRef};
use mp_render_2d::{
    CameraView, Material2dCache, MaterialQuadUniform, MaterialUniform, ViewportRect,
};
use mp_runtime::GameApp;
use mp_schema::{Material2d, NineSlice, ShapeSdf, SpriteRenderer};

fn normalize_slashes(raw: &str) -> String {
    let text = raw.replace('\\', "/");
    text.trim_start_matches("./").to_owned()
}

/// Resolve a hot-reloaded shader path to the longest matching `Material2d.shader` key.
pub(crate) fn resolve_material_key(app_refs: &[String], path: &Path) -> String {
    let path_norm = normalize_slashes(&path.to_string_lossy());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    app_refs
        .iter()
        .filter(|r| {
            let r_norm = normalize_slashes(r);
            path_norm == r_norm || path_norm.ends_with(&format!("/{r_norm}"))
        })
        .max_by_key(|r| r.len())
        .cloned()
        .or_else(|| {
            app_refs
                .iter()
                .find(|r| {
                    let r_norm = normalize_slashes(r);
                    r_norm == file_name || r_norm.ends_with(&format!("/{file_name}"))
                })
                .cloned()
        })
        .unwrap_or(file_name)
}

fn linear_rgba(srgb: [f32; 4]) -> [f32; 4] {
    Color::new(srgb[0], srgb[1], srgb[2], srgb[3]).to_linear()
}

/// Record draw commands for every visible entity carrying a compiled `Material2d`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_material_quads(
    app: &GameApp,
    materials: &mut Material2dCache,
    backend: &mut dyn GpuBackend,
    cmd: &mut CommandList,
    target: RenderTargetRef,
    canvas: (u32, u32),
    camera: CameraView,
    viewport: Option<ViewportRect>,
) {
    if materials.is_empty() {
        return;
    }
    let mut draws: Vec<(f32, String, MaterialQuadUniform, MaterialUniform)> = Vec::new();
    for id in app.world().ids() {
        let Some(entity) = app.world().entity(id) else {
            continue;
        };
        let Ok(mat) = app.world().world().get::<&Material2d>(entity) else {
            continue;
        };
        if materials.get(&mat.shader).is_none() {
            continue;
        }
        let Some(transform) = app.world_transform(id) else {
            continue;
        };
        if !transform.scale_x.is_finite()
            || !transform.scale_y.is_finite()
            || transform.scale_x == 0.0
            || transform.scale_y == 0.0
        {
            continue;
        }
        let (size, color, z_layer) = if let Ok(shape) = app.world().world().get::<&ShapeSdf>(entity)
        {
            (
                [
                    shape.size[0] * transform.scale_x.abs(),
                    shape.size[1] * transform.scale_y.abs(),
                ],
                linear_rgba(shape.fill),
                shape.z_layer,
            )
        } else if let Ok(sprite) = app.world().world().get::<&SpriteRenderer>(entity) {
            let base = app
                .atlas_assets()
                .find(|a| a.reference == sprite.atlas)
                .and_then(|a| a.meta.frames.get(&sprite.frame))
                .map(|f| [f.w as f32, f.h as f32])
                .unwrap_or([1.0, 1.0]);
            (
                [
                    base[0] * transform.scale_x.abs(),
                    base[1] * transform.scale_y.abs(),
                ],
                linear_rgba(sprite.color),
                sprite.z_layer,
            )
        } else if let Ok(nine) = app.world().world().get::<&NineSlice>(entity) {
            let base = app
                .atlas_assets()
                .find(|a| a.reference == nine.atlas)
                .and_then(|a| a.meta.frames.get(&nine.frame))
                .map(|f| [f.w as f32, f.h as f32])
                .unwrap_or([1.0, 1.0]);
            (
                [
                    base[0] * transform.scale_x.abs(),
                    base[1] * transform.scale_y.abs(),
                ],
                linear_rgba(nine.color),
                nine.z_layer,
            )
        } else {
            (
                [transform.scale_x.abs(), transform.scale_y.abs()],
                [1.0; 4],
                0.0,
            )
        };
        let quad = MaterialQuadUniform {
            center_size: [transform.x, transform.y, size[0], size[1]],
            color,
            rot: [transform.rot, 0.0, 0.0, 0.0],
        };
        draws.push((
            z_layer,
            mat.shader.clone(),
            quad,
            MaterialUniform::from_array(mat.params),
        ));
    }
    draws.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, key, quad, params) in draws {
        if let Some(pipe) = materials.get_mut(&key) {
            pipe.record_quad(backend, cmd, target, canvas, camera, viewport, quad, params);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_render::TextureFormat;
    use mp_render_2d::HeadlessRenderer;

    #[test]
    fn resolve_material_key_prefers_longest_suffix_match() {
        let refs = vec![
            "tint.wgsl".to_owned(),
            "shaders/fx/tint.wgsl".to_owned(),
            "shaders/other.wgsl".to_owned(),
        ];
        assert_eq!(
            resolve_material_key(&refs, Path::new("/proj/shaders/fx/tint.wgsl")),
            "shaders/fx/tint.wgsl"
        );
        assert_eq!(
            resolve_material_key(&refs, Path::new("/proj/assets/tint.wgsl")),
            "tint.wgsl"
        );
    }

    #[test]
    fn compiled_material_renders_and_hot_reloads_pixels() {
        let json = r#"{
            "name": "mat-preview",
            "canvas": { "width": 64, "height": 64, "background": [0.0, 0.0, 0.0, 1.0] },
            "root_entities": [{
                "id": 1,
                "components": {
                    "Transform": { "x": 32.0, "y": 32.0 },
                    "ShapeSdf": {
                        "shape": "rounded_rect", "size": [40.0, 40.0],
                        "fill": [1.0, 1.0, 1.0, 1.0], "border": [0.0, 0.0, 0.0, 0.0]
                    },
                    "Material2d": {
                        "shader": "shaders/tint.wgsl",
                        "params": [1.0, 0.0, 0.0, 1.0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
                    }
                }
            }]
        }"#;
        let scene = mp_schema::validate_scene("mat.scene.json", json).unwrap();
        let app = GameApp::from_scene(scene, 1).unwrap();
        let mut h = HeadlessRenderer::new(64, 64).unwrap();
        let mut cache = Material2dCache::new(TextureFormat::Rgba8UnormSrgb);
        let red_wgsl =
            "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return u.p0; }";
        cache
            .load_or_reload(h.backend_mut(), "shaders/tint.wgsl", red_wgsl)
            .unwrap();
        let cam = CameraView {
            x: 32.0,
            y: 32.0,
            zoom: 1.0,
            rotation_rad: 0.0,
        };
        h.render_with(Color::BLACK, |b, cmd, target, _, _| {
            cache.begin_frame();
            record_material_quads(&app, &mut cache, b, cmd, target, (64, 64), cam, None);
        });
        let px1 = h.read_rgba().unwrap();
        let i = (32 * 64 + 32) * 4;
        assert!(
            px1[i] > 200 && px1[i + 2] < 30,
            "expected red: {:?}",
            &px1[i..i + 4]
        );

        let blue_wgsl = "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return vec4<f32>(0.0, 0.0, 1.0, 1.0); }";
        cache
            .load_or_reload(h.backend_mut(), "shaders/tint.wgsl", blue_wgsl)
            .unwrap();
        h.render_with(Color::BLACK, |b, cmd, target, _, _| {
            cache.begin_frame();
            record_material_quads(&app, &mut cache, b, cmd, target, (64, 64), cam, None);
        });
        let px2 = h.read_rgba().unwrap();
        assert!(
            px2[i] < 30 && px2[i + 2] > 200,
            "expected blue: {:?}",
            &px2[i..i + 4]
        );
        cache.destroy(h.backend_mut());
    }
}
