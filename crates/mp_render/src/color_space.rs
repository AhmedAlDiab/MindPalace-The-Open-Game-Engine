//! Deterministic zero-allocation sRGB <-> linear color-space conversion helpers.
//!
//! Hardware sRGB targets (`*Srgb`) convert linear shader/clear outputs to sRGB
//! automatically. Non-sRGB 8-bit unorm targets (such as WebGL2 `Rgba8Unorm` or
//! linear `Bgra8Unorm` swapchains without `SURFACE_VIEW_FORMATS`) write raw
//! bytes directly while the display compositor interprets them as sRGB.

use mp_core::Color;

use crate::types::TextureFormat;

/// Convert a single sRGB channel in `[0, 1]` to linear light.
pub fn srgb_to_linear_channel(channel: f32) -> f32 {
    mp_core::color::srgb_to_linear(channel)
}

/// Convert a single linear channel in `[0, 1]` to sRGB using IEC 61966-2-1.
pub fn linear_to_srgb_channel(channel: f32) -> f32 {
    mp_core::color::linear_to_srgb(channel)
}

/// Convert straight-alpha sRGB RGBA to linear light RGBA, preserving alpha.
pub fn srgb_to_linear_rgba(srgb: [f32; 4]) -> [f32; 4] {
    [
        srgb_to_linear_channel(srgb[0]),
        srgb_to_linear_channel(srgb[1]),
        srgb_to_linear_channel(srgb[2]),
        srgb[3],
    ]
}

/// Convert straight-alpha linear RGBA to sRGB RGBA, preserving alpha.
pub fn linear_to_srgb_rgba(linear: [f32; 4]) -> [f32; 4] {
    [
        linear_to_srgb_channel(linear[0]),
        linear_to_srgb_channel(linear[1]),
        linear_to_srgb_channel(linear[2]),
        linear[3],
    ]
}

/// Construct an authored sRGB [`Color`] from 8-bit sRGB channels.
pub fn color_from_srgb_u8(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::new(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    )
}

/// Construct an authored sRGB [`Color`] from straight-alpha linear RGBA.
pub fn color_from_linear_rgba(linear: [f32; 4]) -> Color {
    let srgb = linear_to_srgb_rgba(linear);
    Color::new(srgb[0], srgb[1], srgb[2], srgb[3])
}

/// Resolve the attachment clear value for an authored sRGB [`Color`] targeting `format`.
///
/// For non-sRGB 8-bit unorm targets ([`TextureFormat::needs_srgb_encode`]),
/// returns the clamped authored sRGB channels directly so the compositor shows
/// exact authored bytes without double-gamma darkening. For sRGB and float
/// targets, converts RGB to linear light via [`Color::to_linear`].
pub fn clear_color_for_format(color: Color, format: TextureFormat) -> [f32; 4] {
    if format.needs_srgb_encode() {
        [
            color.r.clamp(0.0, 1.0),
            color.g.clamp(0.0, 1.0),
            color.b.clamp(0.0, 1.0),
            color.a.clamp(0.0, 1.0),
        ]
    } else {
        color.to_linear()
    }
}

/// Convert an authored sRGB clear [`Color`] to a `wgpu::Color` matching `format`.
pub fn to_wgpu_color_for_format(color: Color, format: TextureFormat) -> wgpu::Color {
    let [r, g, b, a] = clear_color_for_format(color, format);
    wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: f64::from(a),
    }
}

/// Convert straight-alpha linear RGBA into 8-bit display sRGB bytes.
pub fn display_srgb8_from_linear(linear: [f32; 4]) -> [u8; 4] {
    let srgb = linear_to_srgb_rgba(linear);
    [
        (srgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (srgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (srgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (srgb[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

#[cfg(test)]
#[path = "color_space_tests.rs"]
mod tests;
