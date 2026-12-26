//! Baseline 3D capability validation for browser hosts.

use mp_render::{FormatFeatures, GpuBackend, TextureFormat};

use crate::pipeline::DEPTH_FORMAT;
use crate::textured::Pipeline3DConfig;

/// Baseline texture format used by the textured 3D pipeline.
pub const BASELINE_3D_TEXTURE_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

#[derive(Clone, Copy)]
struct BaselineFeatures {
    color: FormatFeatures,
    depth: FormatFeatures,
    texture: FormatFeatures,
}

/// Validate the baseline 3D color, depth, blend, sample-count, and texture features.
pub fn validate_baseline_3d(
    backend: &dyn GpuBackend,
    color_format: TextureFormat,
    config: Pipeline3DConfig,
) -> Result<(), String> {
    let features = BaselineFeatures {
        color: backend.format_features(color_format),
        depth: backend.format_features(DEPTH_FORMAT),
        texture: backend.format_features(BASELINE_3D_TEXTURE_FORMAT),
    };
    validate_features(color_format, features, config)
}

fn validate_features(
    color_format: TextureFormat,
    features: BaselineFeatures,
    config: Pipeline3DConfig,
) -> Result<(), String> {
    if config.sample_count != 1 && config.sample_count != 4 {
        return Err(format!(
            "unsupported 3D sample_count {} (only 1 and 4 are supported)",
            config.sample_count
        ));
    }
    if !features.color.render_attachment {
        return Err(format!(
            "3D color format {color_format:?} does not support RENDER_ATTACHMENT"
        ));
    }
    let color_samples_ok = if config.sample_count == 4 {
        features.color.sample_count_4
    } else {
        features.color.sample_count_1
    };
    if !color_samples_ok {
        return Err(format!(
            "3D color format {color_format:?} does not support sample_count {}",
            config.sample_count
        ));
    }
    if config.alpha_blend && !features.color.blendable {
        return Err(format!(
            "3D color format {color_format:?} does not support alpha blending"
        ));
    }
    if !features.depth.render_attachment {
        return Err(format!(
            "3D depth format {DEPTH_FORMAT:?} does not support RENDER_ATTACHMENT"
        ));
    }
    let depth_samples_ok = if config.sample_count == 4 {
        features.depth.sample_count_4
    } else {
        features.depth.sample_count_1
    };
    if !depth_samples_ok {
        return Err(format!(
            "3D depth format {DEPTH_FORMAT:?} does not support sample_count {}",
            config.sample_count
        ));
    }
    if config.textured {
        if !features.texture.texture_binding {
            return Err(format!(
                "3D texture format {BASELINE_3D_TEXTURE_FORMAT:?} does not support TEXTURE_BINDING"
            ));
        }
        if !features.texture.filterable {
            return Err(format!(
                "3D texture format {BASELINE_3D_TEXTURE_FORMAT:?} is not filterable"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOR: TextureFormat = TextureFormat::Rgba8UnormSrgb;

    fn baseline() -> BaselineFeatures {
        BaselineFeatures {
            color: FormatFeatures {
                render_attachment: true,
                texture_binding: true,
                blendable: true,
                filterable: true,
                sample_count_1: true,
                sample_count_4: true,
            },
            depth: FormatFeatures {
                render_attachment: true,
                texture_binding: false,
                blendable: false,
                filterable: false,
                sample_count_1: true,
                sample_count_4: true,
            },
            texture: FormatFeatures {
                render_attachment: false,
                texture_binding: true,
                blendable: false,
                filterable: true,
                sample_count_1: true,
                sample_count_4: true,
            },
        }
    }

    #[test]
    fn baseline_capabilities_accept_default_and_textured_configs() {
        let config = Pipeline3DConfig::default();
        assert!(validate_features(COLOR, baseline(), config).is_ok());
        let textured = Pipeline3DConfig {
            textured: true,
            ..config
        };
        assert!(validate_features(COLOR, baseline(), textured).is_ok());
    }

    #[test]
    fn baseline_capabilities_reject_unsupported_sample_counts() {
        for count in [2, 8] {
            let config = Pipeline3DConfig {
                sample_count: count,
                ..Pipeline3DConfig::default()
            };
            let error = validate_features(COLOR, baseline(), config).unwrap_err();
            assert!(error.contains(&format!("sample_count {count}")), "{error}");
            assert!(error.contains("only 1 and 4 are supported"), "{error}");
        }
        let msaa4 = Pipeline3DConfig {
            sample_count: 4,
            ..Pipeline3DConfig::default()
        };
        assert!(validate_features(COLOR, baseline(), msaa4).is_ok());
        let mut no_msaa = baseline();
        no_msaa.color.sample_count_4 = false;
        assert!(validate_features(COLOR, no_msaa, msaa4).is_err());
    }

    #[test]
    fn baseline_capabilities_reject_missing_color_attachment() {
        let mut f = baseline();
        f.color.render_attachment = false;
        let error = validate_features(COLOR, f, Pipeline3DConfig::default()).unwrap_err();
        assert!(error.contains("color format"), "{error}");
    }

    #[test]
    fn baseline_capabilities_reject_unblendable_color() {
        let mut f = baseline();
        f.color.blendable = false;
        let config = Pipeline3DConfig {
            alpha_blend: true,
            ..Pipeline3DConfig::default()
        };
        let error = validate_features(COLOR, f, config).unwrap_err();
        assert!(error.contains("alpha blending"), "{error}");
    }

    #[test]
    fn baseline_capabilities_reject_missing_depth_attachment() {
        let mut f = baseline();
        f.depth.render_attachment = false;
        let error = validate_features(COLOR, f, Pipeline3DConfig::default()).unwrap_err();
        assert!(error.contains("depth format"), "{error}");
    }

    #[test]
    fn baseline_capabilities_reject_missing_texture_binding_and_filtering() {
        let textured = Pipeline3DConfig {
            textured: true,
            ..Pipeline3DConfig::default()
        };
        let mut f = baseline();
        f.texture.texture_binding = false;
        let error = validate_features(COLOR, f, textured).unwrap_err();
        assert!(error.contains("TEXTURE_BINDING"), "{error}");

        let mut f = baseline();
        f.texture.filterable = false;
        let error = validate_features(COLOR, f, textured).unwrap_err();
        assert!(error.contains("not filterable"), "{error}");
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn headless_adapter_meets_baseline_3d_capabilities() {
        let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let format = TextureFormat::Rgba8UnormSrgb;
        assert!(validate_baseline_3d(h.backend(), format, Pipeline3DConfig::default()).is_ok());
        let textured = Pipeline3DConfig {
            textured: true,
            ..Default::default()
        };
        assert!(validate_baseline_3d(h.backend(), format, textured).is_ok());
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn renderer_construction_rejects_invalid_sample_count() {
        use crate::renderer::Renderer3D;
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let config = Pipeline3DConfig {
            sample_count: 2,
            ..Default::default()
        };
        let error = Renderer3D::with_config(h.backend_mut(), TextureFormat::Rgba8UnormSrgb, config)
            .err()
            .expect("sample_count 2 must be rejected");
        assert!(error.contains("sample_count 2"), "{error}");
        assert!(error.contains("only 1 and 4 are supported"), "{error}");
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn async_renderer_construction_and_format_rebuild_work() {
        use crate::renderer::Renderer3D;
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let mut backend = h.backend().clone();
        let format = TextureFormat::Rgba8UnormSrgb;
        let mut renderer = pollster::block_on(Renderer3D::new_async(&mut backend, format)).unwrap();
        assert_eq!(renderer.format(), format);
        let next = TextureFormat::Rgba8Unorm;
        pollster::block_on(renderer.rebuild_for_format_async(&mut backend, next)).unwrap();
        assert_eq!(renderer.format(), next);
        assert_eq!(renderer.failed_format(), None);
        let bad = TextureFormat::Depth24Plus;
        assert!(pollster::block_on(renderer.rebuild_for_format_async(&mut backend, bad)).is_err());
        assert_eq!(renderer.format(), next);
        assert_eq!(renderer.failed_format(), Some(bad));
        renderer.destroy(&mut backend);
        let _ = h.backend_mut();
    }
}
