//! Pixel-format row unpacking helpers for offscreen RGBA8 readback.

use crate::RenderError;
use crate::types::TextureFormat;

/// Convert an IEEE-754 binary16 half-float to `f32`.
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from((bits >> 15) & 1) << 31;
    let exp = (bits >> 10) & 0x1F;
    let mant = bits & 0x03FF;
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = u32::from(mant);
            let mut e = -14i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (u32::try_from(e + 127).unwrap_or(0) << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (u32::from(mant) << 13)
    } else {
        sign | ((u32::from(exp) + 112) << 23) | (u32::from(mant) << 13)
    };
    f32::from_bits(f_bits)
}

fn unorm_f32_to_u8(v: f32) -> u8 {
    if v.is_nan() {
        return 0;
    }
    if v == f32::INFINITY {
        return 255;
    }
    if v == f32::NEG_INFINITY {
        return 0;
    }
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn unpack_rgb10a2_pixel(raw: u32) -> [u8; 4] {
    let r = (raw & 0x03FF) as f32 / 1023.0;
    let g = ((raw >> 10) & 0x03FF) as f32 / 1023.0;
    let b = ((raw >> 20) & 0x03FF) as f32 / 1023.0;
    let a = ((raw >> 30) & 0x03) as f32 / 3.0;
    [
        unorm_f32_to_u8(r),
        unorm_f32_to_u8(g),
        unorm_f32_to_u8(b),
        unorm_f32_to_u8(a),
    ]
}

/// Convert padded mapped texture rows in `format` into tightly packed RGBA8.
pub(crate) fn unpack_rows_to_rgba8(
    mapped: &[u8],
    width: u32,
    height: u32,
    padded_bpr: u32,
    format: TextureFormat,
) -> Result<Vec<u8>, RenderError> {
    let bpp = format.bytes_per_pixel().ok_or_else(|| {
        RenderError::Readback(format!(
            "format {format:?} is not supported for RGBA8 readback"
        ))
    })?;
    let unpadded = width
        .checked_mul(bpp)
        .ok_or_else(|| RenderError::Readback("readback row size overflow".into()))?;
    let out_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| RenderError::Readback("readback pixel count overflow".into()))?;
    let mut pixels = Vec::with_capacity(out_len);
    for row in 0..height {
        let start = (row as usize) * (padded_bpr as usize);
        let end = start + (unpadded as usize);
        let src = mapped
            .get(start..end)
            .ok_or_else(|| RenderError::Readback("readback buffer shorter than expected".into()))?;
        match format {
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {
                pixels.extend_from_slice(src);
            }
            TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => {
                let base = pixels.len();
                pixels.extend_from_slice(src);
                crate::capture::swizzle_bgra_to_rgba(&mut pixels[base..]);
            }
            TextureFormat::Rgba16Float => {
                for px in src.as_chunks::<8>().0 {
                    for ch in px.as_chunks::<2>().0 {
                        let v = f16_to_f32(u16::from_le_bytes(*ch));
                        pixels.push(unorm_f32_to_u8(v));
                    }
                }
            }
            TextureFormat::Rgb10a2Unorm => {
                for px in src.as_chunks::<4>().0 {
                    let raw = u32::from_le_bytes(*px);
                    pixels.extend_from_slice(&unpack_rgb10a2_pixel(raw));
                }
            }
            other => {
                return Err(RenderError::Readback(format!(
                    "format {other:?} is not supported for RGBA8 readback"
                )));
            }
        }
    }
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_conversion_handles_zero_one_half_and_non_finite() {
        assert_eq!(f16_to_f32(0x0000), 0.0);
        assert_eq!(f16_to_f32(0x3C00), 1.0);
        assert!((f16_to_f32(0x3800) - 0.5).abs() < 1e-6);
        assert_eq!(unorm_f32_to_u8(f32::INFINITY), 255);
        assert_eq!(unorm_f32_to_u8(f32::NEG_INFINITY), 0);
        assert_eq!(unorm_f32_to_u8(f32::NAN), 0);
        assert_eq!(unorm_f32_to_u8(f16_to_f32(0x7E00)), 0);
    }

    #[test]
    fn unpack_bgra_and_rgba16f_produce_rgba8() {
        let mut bgra = vec![0u8; 256];
        bgra[..4].copy_from_slice(&[10, 20, 30, 255]);
        let rgba = unpack_rows_to_rgba8(&bgra, 1, 1, 256, TextureFormat::Bgra8Unorm).unwrap();
        assert_eq!(rgba, vec![30, 20, 10, 255]);

        let mut f16 = vec![0u8; 256];
        let vals: [u16; 4] = [0x3C00, 0x3800, 0x0000, 0x3C00];
        for (i, v) in vals.iter().enumerate() {
            f16[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
        let rgba = unpack_rows_to_rgba8(&f16, 1, 1, 256, TextureFormat::Rgba16Float).unwrap();
        assert_eq!(rgba, vec![255, 128, 0, 255]);
    }
}
