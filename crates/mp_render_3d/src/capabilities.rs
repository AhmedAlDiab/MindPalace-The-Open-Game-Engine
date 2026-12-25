//! Baseline 3D capability validation for browser hosts.

use crate::pipeline::DEPTH_FORMAT;
use crate::textured::Pipeline3DConfig;

/// Baseline texture format used by the textured 3D pipeline.
pub const BASELINE_3D_TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[derive(Clone, Copy)]
struct BaselineFeatures {
    color: wgpu::TextureFormatFeatures,
    depth: wgpu::TextureFormatFeatures,
    texture: wgpu::TextureFormatFeatures,
}

/// Validate the baseline 3D color, depth, blend, sample-count, and texture features.
pub fn validate_baseline_3d(
    adapter: &wgpu::Adapter,
    color_format: wgpu::TextureFormat,
    config: Pipeline3DConfig,
) -> Result<(), String> {
    let features = BaselineFeatures {
        color: adapter.get_texture_format_features(color_format),
        depth: adapter.get_texture_format_features(DEPTH_FORMAT),
        texture: adapter.get_texture_format_features(BASELINE_3D_TEXTURE_FORMAT),
    };
    validate_features(color_format, features, config)
}

fn validate_features(
    color_format: wgpu::TextureFormat,
    features: BaselineFeatures,
    config: Pipeline3DConfig,
) -> Result<(), String> {
    if config.sample_count != 1 {
        return Err(format!(
            "unsupported 3D sample_count {} (MSAA rendering is not implemented; only 1 is supported)",
            config.sample_count
        ));
    }
    if !features
        .color
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(format!(
            "3D color format {color_format:?} does not support RENDER_ATTACHMENT"
        ));
    }
    if !features
        .color
        .flags
        .sample_count_supported(config.sample_count)
    {
        return Err(format!(
            "3D color format {color_format:?} does not support sample_count {}",
            config.sample_count
        ));
    }
    if config.alpha_blend
        && !features
            .color
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
    {
        return Err(format!(
            "3D color format {color_format:?} does not support alpha blending"
        ));
    }
    if !features
        .depth
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(format!(
            "3D depth format {DEPTH_FORMAT:?} does not support RENDER_ATTACHMENT"
        ));
    }
    if !features
        .depth
        .flags
        .sample_count_supported(config.sample_count)
    {
        return Err(format!(
            "3D depth format {DEPTH_FORMAT:?} does not support sample_count {}",
            config.sample_count
        ));
    }
    if config.textured {
        if !features
            .texture
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(format!(
                "3D texture format {BASELINE_3D_TEXTURE_FORMAT:?} does not support TEXTURE_BINDING"
            ));
        }
        if !features
            .texture
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        {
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
    use wgpu::{TextureFormatFeatureFlags as Flags, TextureUsages as Usages};

    const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    fn features(allowed_usages: Usages, flags: Flags) -> wgpu::TextureFormatFeatures {
        wgpu::TextureFormatFeatures {
            allowed_usages,
            flags,
        }
    }

    fn baseline() -> BaselineFeatures {
        BaselineFeatures {
            color: features(
                Usages::RENDER_ATTACHMENT | Usages::TEXTURE_BINDING,
                Flags::BLENDABLE | Flags::MULTISAMPLE_X4,
            ),
            depth: features(Usages::RENDER_ATTACHMENT, Flags::MULTISAMPLE_X4),
            texture: features(
                Usages::TEXTURE_BINDING | Usages::COPY_DST,
                Flags::FILTERABLE,
            ),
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
        for count in [2, 4] {
            let config = Pipeline3DConfig {
                sample_count: count,
                ..Pipeline3DConfig::default()
            };
            let error = validate_features(COLOR, baseline(), config).unwrap_err();
            assert!(error.contains(&format!("sample_count {count}")), "{error}");
            assert!(error.contains("only 1 is supported"), "{error}");
        }
    }

    #[test]
    fn baseline_capabilities_reject_missing_color_attachment() {
        let mut f = baseline();
        f.color = features(Usages::TEXTURE_BINDING, Flags::BLENDABLE);
        let error = validate_features(COLOR, f, Pipeline3DConfig::default()).unwrap_err();
        assert!(error.contains("color format"), "{error}");
    }

    #[test]
    fn baseline_capabilities_reject_unblendable_color() {
        let mut f = baseline();
        f.color = features(Usages::RENDER_ATTACHMENT, Flags::MULTISAMPLE_X4);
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
        f.depth = features(Usages::empty(), Flags::MULTISAMPLE_X4);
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
        f.texture = features(Usages::COPY_DST, Flags::FILTERABLE);
        let error = validate_features(COLOR, f, textured).unwrap_err();
        assert!(error.contains("TEXTURE_BINDING"), "{error}");

        let mut f = baseline();
        f.texture = features(Usages::TEXTURE_BINDING, Flags::empty());
        let error = validate_features(COLOR, f, textured).unwrap_err();
        assert!(error.contains("not filterable"), "{error}");
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn headless_adapter_meets_baseline_3d_capabilities() {
        let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        assert!(
            validate_baseline_3d(&h.gpu().adapter, format, Pipeline3DConfig::default()).is_ok()
        );
        let textured = Pipeline3DConfig {
            textured: true,
            ..Default::default()
        };
        assert!(validate_baseline_3d(&h.gpu().adapter, format, textured).is_ok());
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn renderer_construction_rejects_multisampled_config() {
        use crate::renderer::Renderer3D;
        let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let config = Pipeline3DConfig {
            sample_count: 4,
            ..Default::default()
        };
        let error = Renderer3D::with_config(
            &h.gpu().device,
            &h.gpu().queue,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            config,
        )
        .err()
        .expect("sample_count 4 must be rejected");
        assert!(error.contains("sample_count 4"), "{error}");
        assert!(error.contains("only 1 is supported"), "{error}");
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[test]
    fn async_renderer_construction_and_format_rebuild_work() {
        use crate::renderer::Renderer3D;
        let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let device = &h.gpu().device;
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut renderer = pollster::block_on(Renderer3D::new_async(device, format)).unwrap();
        assert_eq!(renderer.format(), format);
        let next = wgpu::TextureFormat::Rgba8Unorm;
        pollster::block_on(renderer.rebuild_for_format_async(device, next)).unwrap();
        assert_eq!(renderer.format(), next);
        assert_eq!(renderer.failed_format(), None);
        let bad = wgpu::TextureFormat::Depth24Plus;
        assert!(pollster::block_on(renderer.rebuild_for_format_async(device, bad)).is_err());
        assert_eq!(renderer.format(), next);
        assert_eq!(renderer.failed_format(), Some(bad));
    }
}
