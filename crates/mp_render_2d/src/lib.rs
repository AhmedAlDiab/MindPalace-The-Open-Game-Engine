//! Four-mode instanced 2D rendering, atlases, MSDF text and taffy UI.
//!
//! This crate is the drawing layer that sits on top of [`mp_render`]'s device
//! and surface lifecycle. It is deliberately independent of `winit`, `clap`,
//! `png`, `fdsm` and `schemars`, so the Android build never links host-only
//! tooling.
//!
//! * [`QuadInstance`] is a 176-byte, 16-byte-aligned instanced vertex record.
//! * [`QuadBatch`] is a reusable, deterministically sorted instance list.
//! * One WGSL module implements sprite, SDF, 9-slice and MSDF modes.
//! * [`Atlas`] and [`Font`] load only raw `.rgba` data plus JSON metadata.
//! * [`compute_layout`] lays out a [`UINode`] tree with `taffy`, inset by the
//!   platform's safe area.
//! * [`Renderer2D`] records the actual draws on native and browser targets.
//!
//! Primary types: [`Renderer2D`], [`HeadlessRenderer`], [`QuadBatch`],
//! [`QuadInstance`], [`CameraView`], and [`Atlas`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod atlas;
pub mod batch;
pub mod blend;
mod camera_view;
mod capsule;
pub mod drawable_texture;
pub mod error;
pub mod font;
mod font_emit;
pub mod font_layout;
mod font_wrap;
/// Native offscreen rendering and blocking readback.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod headless;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
mod headless_layered;
pub mod mask;
pub mod material;
pub mod material_cache;
pub mod pipeline;
/// Pipeline trait module.
pub mod pipeline_trait;
pub mod plotter;
pub mod polygon;
pub mod polygon_pipeline;
pub mod quad;
pub mod renderer;
pub mod reveal;
pub mod ribbon;
pub mod scissor;
mod sdf_ext;
pub mod shader;
pub mod tilemap;
pub mod ui;

pub use atlas::{Atlas, Texture2D, frame_uv, nine_slice_insets};
pub use batch::{DrawRange, QuadBatch};
pub use blend::BlendMode2D;
pub use drawable_texture::{DrawableTexture2D, MAX_DRAWABLE_TEXTURE_DIM};
pub use error::AssetError;
pub use font::{
    Font, glyph_for, glyph_uv, layout_text, layout_text_into, measure_text, measure_text_bounds,
};
pub use font_emit::layout_text_opts_into;
pub use font_layout::{TextLayoutMetrics, TextLayoutOptions};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use headless::HeadlessRenderer;
pub use mask::{MaskMode, STENCIL_FORMAT, StencilMaskTarget};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use material::validate_material_wgsl;
pub use material::{
    MATERIAL_WGSL_HEADER, MAX_MATERIAL_SHADER_BYTES, MaterialUniform, check_material_source,
    validate_material_wgsl_async, wrap_material_wgsl,
};
pub use material_cache::{Material2dCache, Material2dPipeline, MaterialQuadUniform};
pub use pipeline::{
    CameraView, DEFAULT_SHADER, QuadPipeline, ViewportRect, ViewportUniform, fit_viewport,
    phone_viewport,
};
pub use pipeline_trait::RenderPipeline2D;
pub use plotter::{PlotStyle, plot_radar, plot_sparkline, plot_waveform};
pub use polygon::{PolygonBatch, PolygonVertex};
pub use polygon_pipeline::{POLYGON_SHADER, PolygonPipeline};
pub use quad::{
    QUAD_FLAG_MSDF_TEXT, QUAD_FLAG_SDF, QUAD_FLAG_SPRITE, QUAD_MODE_MSDF, QUAD_MODE_NINE_SLICE,
    QUAD_MODE_SDF, QUAD_MODE_SPRITE, QUAD_SDF_SHAPE_ARC, QUAD_SDF_SHAPE_BOX,
    QUAD_SDF_SHAPE_CAPSULE, QUAD_SDF_SHAPE_ELLIPSE, QUAD_SDF_SHAPE_HEXAGON, QUAD_SDF_SHAPE_RING,
    QuadInstance,
};
pub use renderer::{Renderer2D, batch_from_slice};
pub use reveal::RevealMaskPass;
pub use ribbon::{
    ArrowStyle, RibbonStyle, push_dashed_arc, push_polyline, push_telegraph_arrow, push_trail,
};
pub use scissor::ScissorRect;
pub use shader::DEFAULT_QUAD_SHADER;
pub use tilemap::emit_tilemap_quads;
pub use ui::{
    Align, FlexAxis, Justify, LayoutEngine, UILayout, UINode, UIRect, UIStyle, compute_layout,
};

/// Backwards-compatible alias for the old `mp_render` shader name.
pub const DEFAULT_SDF_SHADER: &str = DEFAULT_QUAD_SHADER;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_api_is_wired() {
        let quad = QuadInstance::circle([0.0, 0.0], 10.0, [1.0; 4]);
        assert_eq!(quad.mode(), QUAD_MODE_SDF);
        let mut batch = QuadBatch::new();
        batch.push(quad);
        assert_eq!(batch.draw_ranges().len(), 1);
        let rect = fit_viewport(100, 200, 1.0);
        assert!(rect.height <= 200.0);
    }

    #[test]
    fn legacy_shader_alias_matches_default() {
        assert_eq!(DEFAULT_SDF_SHADER, DEFAULT_QUAD_SHADER);
    }
}
