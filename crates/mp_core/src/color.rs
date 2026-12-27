//! sRGB ↔ linear colour conversion and HSV helpers.
//!
//! `wgpu` clear values and shader inputs are linear; UI/design tools and HSV
//! pickers speak sRGB. Keep the conversion in one place so M0 and later
//! milestones agree on what "50% grey" means.

/// sRGB colour with linear alpha. Convert with `to_linear` at the GPU boundary.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Color {
    /// R.
    pub r: f32,
    /// G.
    pub g: f32,
    /// B.
    pub b: f32,
    /// A.
    pub a: f32,
}

impl Color {
    /// Black constant.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    /// White constant.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    /// Create a new instance.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// RGB.
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::new(r, g, b, 1.0)
    }

    /// Build an sRGB colour from hue `[0, 1)`, saturation `[0, 1]` and value
    /// `[0, 1]`. Values outside the ranges are clamped.
    pub fn hsv(hue: f32, saturation: f32, value: f32) -> Self {
        let h = hue.rem_euclid(1.0) * 6.0;
        let s = saturation.clamp(0.0, 1.0);
        let v = value.clamp(0.0, 1.0);

        let sector = h.floor();
        let fraction = h - sector;
        let p = v * (1.0 - s);
        let q = v * (1.0 - s * fraction);
        let t = v * (1.0 - s * (1.0 - fraction));

        let (r, g, b) = match sector as i32 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };

        Self::rgb(r, g, b)
    }

    /// Convert this sRGB colour to linear-light RGBA, ready for `wgpu`.
    pub fn to_linear(self) -> [f32; 4] {
        [
            srgb_to_linear(self.r),
            srgb_to_linear(self.g),
            srgb_to_linear(self.b),
            self.a,
        ]
    }

    /// Convert this sRGB colour to 8-bit RGBA (e.g. for a readback or a UI
    /// preview).
    pub fn to_srgb8(self) -> [u8; 4] {
        [
            encode_srgb8(self.r),
            encode_srgb8(self.g),
            encode_srgb8(self.b),
            encode_srgb8(self.a),
        ]
    }
}

/// Convert a single sRGB channel in `[0, 1]` to linear light.
pub fn srgb_to_linear(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert a single linear channel in `[0, 1]` back to sRGB.
pub fn linear_to_srgb(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn encode_srgb8(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_and_white_are_stable() {
        assert_eq!(Color::BLACK.to_linear(), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(Color::WHITE.to_linear(), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn srgb_round_trip_is_accurate() {
        for i in 0..=255 {
            let srgb = i as f32 / 255.0;
            let linear = srgb_to_linear(srgb);
            let back = linear_to_srgb(linear);
            assert!((srgb - back).abs() <= 1.0 / 255.0, "{srgb} -> {back}");
        }
    }

    #[test]
    fn hsv_primaries() {
        assert_eq!(Color::hsv(0.0, 1.0, 1.0).to_srgb8(), [255, 0, 0, 255]);
        assert_eq!(Color::hsv(1.0 / 3.0, 1.0, 1.0).to_srgb8(), [0, 255, 0, 255]);
        assert_eq!(Color::hsv(2.0 / 3.0, 1.0, 1.0).to_srgb8(), [0, 0, 255, 255]);
    }
}
