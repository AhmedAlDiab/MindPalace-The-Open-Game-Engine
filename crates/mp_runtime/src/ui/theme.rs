//! Built-in UI theme: smart dark/light defaults, sparse JSON overrides.
//!
//! Colours are sRGB `[f32; 4]` (matching scene schema colours) and converted
//! to linear at emission time. `{}` (no theme in the document) renders the
//! polished stock dark look — see `UiThemeDef` in `mp_schema`.

use mp_core::Color;
use mp_schema::UiThemeDef;

/// Stock UI palette and metrics. Copy-cheap; store one per screen/host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTheme {
    /// Background.
    pub bg: [f32; 4],
    /// Surface.
    pub surface: [f32; 4],
    /// Surface pressed.
    pub surface_pressed: [f32; 4],
    /// Surface disabled.
    pub surface_disabled: [f32; 4],
    /// Text.
    pub text: [f32; 4],
    /// Text disabled.
    pub text_disabled: [f32; 4],
    /// Accent.
    pub accent: [f32; 4],
    /// Border.
    pub border: [f32; 4],
    /// Scrim.
    pub scrim: [f32; 4],
    /// Corner radius.
    pub corner_radius: f32,
    /// Border width.
    pub border_width: f32,
    /// Spacing.
    pub spacing: f32,
    /// Font size.
    pub font_size: f32,
    /// Font scale.
    pub font_scale: f32,
    /// Shadow feather.
    pub shadow_feather: f32,
}

impl UiTheme {
    /// Dark constant.
    pub const DARK: Self = Self {
        bg: [0.05, 0.05, 0.08, 1.0],
        surface: [0.13, 0.14, 0.20, 1.0],
        surface_pressed: [0.20, 0.22, 0.32, 1.0],
        surface_disabled: [0.10, 0.10, 0.12, 1.0],
        text: [0.95, 0.95, 0.97, 1.0],
        text_disabled: [0.45, 0.45, 0.50, 1.0],
        accent: [0.25, 0.55, 1.0, 1.0],
        border: [0.35, 0.38, 0.48, 1.0],
        scrim: [0.0, 0.0, 0.0, 0.55],
        corner_radius: 14.0,
        border_width: 2.0,
        spacing: 12.0,
        font_size: 28.0,
        font_scale: 1.0,
        shadow_feather: 8.0,
    };

    /// Light constant.
    pub const LIGHT: Self = Self {
        bg: [0.96, 0.96, 0.98, 1.0],
        surface: [1.0, 1.0, 1.0, 1.0],
        surface_pressed: [0.85, 0.87, 0.92, 1.0],
        surface_disabled: [0.90, 0.90, 0.92, 1.0],
        text: [0.10, 0.10, 0.14, 1.0],
        text_disabled: [0.55, 0.55, 0.60, 1.0],
        accent: [0.20, 0.50, 0.95, 1.0],
        border: [0.70, 0.72, 0.78, 1.0],
        scrim: [0.0, 0.0, 0.0, 0.35],
        corner_radius: 14.0,
        border_width: 2.0,
        spacing: 12.0,
        font_size: 28.0,
        font_scale: 1.0,
        shadow_feather: 8.0,
    };

    /// Dark stock theme (the zero-config default).
    pub fn dark() -> Self {
        Self::DARK
    }

    /// Light stock theme.
    pub fn light() -> Self {
        Self::LIGHT
    }

    /// Dark defaults with any sparse JSON overrides applied.
    pub fn from_def(def: &UiThemeDef) -> Self {
        let mut theme = Self::DARK;
        if let Some(v) = def.bg {
            theme.bg = v;
        }
        if let Some(v) = def.surface {
            theme.surface = v;
        }
        if let Some(v) = def.surface_pressed {
            theme.surface_pressed = v;
        }
        if let Some(v) = def.surface_disabled {
            theme.surface_disabled = v;
        }
        if let Some(v) = def.text {
            theme.text = v;
        }
        if let Some(v) = def.text_disabled {
            theme.text_disabled = v;
        }
        if let Some(v) = def.accent {
            theme.accent = v;
        }
        if let Some(v) = def.border {
            theme.border = v;
        }
        if let Some(v) = def.scrim {
            theme.scrim = v;
        }
        if let Some(v) = def.corner_radius {
            theme.corner_radius = v;
        }
        if let Some(v) = def.border_width {
            theme.border_width = v;
        }
        if let Some(v) = def.spacing {
            theme.spacing = v;
        }
        if let Some(v) = def.font_size {
            theme.font_size = v;
        }
        if let Some(v) = def.font_scale {
            theme.font_scale = v;
        }
        if let Some(v) = def.shadow_feather {
            theme.shadow_feather = v;
        }
        theme
    }

    /// Convert a theme sRGB colour to straight-alpha linear RGBA.
    pub fn lin(&self, srgb: [f32; 4]) -> [f32; 4] {
        Color::new(srgb[0], srgb[1], srgb[2], srgb[3]).to_linear()
    }
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::DARK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_def_overrides_only_named_fields() {
        let def: UiThemeDef =
            serde_json::from_str(r#"{"accent":[1,0,0,1],"corner_radius":4}"#).unwrap();
        let theme = UiTheme::from_def(&def);
        assert_eq!(theme.accent, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(theme.corner_radius, 4.0);
        assert_eq!(theme.surface, UiTheme::DARK.surface);
        assert_eq!(theme.font_size, UiTheme::DARK.font_size);
    }
}
