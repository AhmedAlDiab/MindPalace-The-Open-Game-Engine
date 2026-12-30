//! CPU-writable RGBA8 2D texture buffer with dirty tracking.
//!
//! Pure CPU storage with zero `wgpu::` dependencies so games can draw masks,
//! brush strokes, fog-of-war, or decals deterministically and upload only when
//! [`DrawableTexture2D::is_dirty`] is `true`.

/// Maximum supported width or height in pixels.
pub const MAX_DRAWABLE_TEXTURE_DIM: u32 = 4096;

/// Bounds-safe, CPU-writable RGBA8 texture buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawableTexture2D {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    dirty: bool,
}

impl DrawableTexture2D {
    /// Allocate a zero-initialized `width × height` RGBA8 texture.
    ///
    /// Returns `None` when either dimension is `0` or exceeds
    /// [`MAX_DRAWABLE_TEXTURE_DIM`].
    pub fn new(width: u32, height: u32) -> Option<Self> {
        if width == 0
            || height == 0
            || width > MAX_DRAWABLE_TEXTURE_DIM
            || height > MAX_DRAWABLE_TEXTURE_DIM
        {
            return None;
        }
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        Some(Self {
            width,
            height,
            pixels: vec![0; len],
            dirty: true,
        })
    }

    /// Texture width in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Texture height in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Whether the CPU buffer has been modified since the last [`Self::mark_clean`].
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Clear the dirty flag after uploading to the GPU.
    pub fn mark_clean(&mut self) {
        self.dirty = false;
    }

    /// Raw tightly-packed RGBA8 pixel bytes (`width * height * 4`).
    pub fn as_rgba(&self) -> &[u8] {
        &self.pixels
    }

    /// Fill the entire texture with `rgba`.
    pub fn clear(&mut self, rgba: [u8; 4]) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            *px = rgba;
        }
        self.dirty = true;
    }

    /// Write a single pixel if `(x, y)` is inside bounds.
    pub fn set_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if let Some(idx) = self.pixel_index(x, y) {
            self.pixels[idx..idx + 4].copy_from_slice(&rgba);
            self.dirty = true;
        }
    }

    /// Read a single pixel if `(x, y)` is inside bounds.
    pub fn get_pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let idx = self.pixel_index(x, y)?;
        Some([
            self.pixels[idx],
            self.pixels[idx + 1],
            self.pixels[idx + 2],
            self.pixels[idx + 3],
        ])
    }

    /// Fill an axis-aligned rectangle clipped to texture bounds.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, rgba: [u8; 4]) {
        if w == 0 || h == 0 {
            return;
        }
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let x1 = x.saturating_add(w.min(i32::MAX as u32) as i32).max(0) as u32;
        let y1 = y.saturating_add(h.min(i32::MAX as u32) as i32).max(0) as u32;
        let x1 = x1.min(self.width);
        let y1 = y1.min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for py in y0..y1 {
            for px in x0..x1 {
                let idx = ((py as usize) * (self.width as usize) + (px as usize)) * 4;
                self.pixels[idx..idx + 4].copy_from_slice(&rgba);
            }
        }
        self.dirty = true;
    }

    /// Fill a disk centered at `(cx, cy)` with integer `radius`, clipped to bounds.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, radius: u32, rgba: [u8; 4]) {
        let r = radius.min(MAX_DRAWABLE_TEXTURE_DIM) as i64;
        let r_sq = r * r;
        let min_x = (i64::from(cx) - r).max(0) as u32;
        let max_x = (i64::from(cx) + r).min(i64::from(self.width) - 1) as u32;
        let min_y = (i64::from(cy) - r).max(0) as u32;
        let max_y = (i64::from(cy) + r).min(i64::from(self.height) - 1) as u32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let mut wrote = false;
        for py in min_y..=max_y {
            let dy = i64::from(py) - i64::from(cy);
            let dy_sq = dy * dy;
            for px in min_x..=max_x {
                let dx = i64::from(px) - i64::from(cx);
                if dx * dx + dy_sq <= r_sq {
                    let idx = ((py as usize) * (self.width as usize) + (px as usize)) * 4;
                    self.pixels[idx..idx + 4].copy_from_slice(&rgba);
                    wrote = true;
                }
            }
        }
        if wrote {
            self.dirty = true;
        }
    }

    /// Alpha-over blit an RGBA8 source slice onto this texture at `(dst_x, dst_y)`.
    ///
    /// Safely clips out-of-bounds pixels and no-ops when `src` is shorter than
    /// `src_w * src_h * 4`.
    pub fn blit_rgba(&mut self, dst_x: i32, dst_y: i32, src_w: u32, src_h: u32, src: &[u8]) {
        let Some(needed) = (src_w as usize)
            .checked_mul(src_h as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if src.len() < needed {
            return;
        }
        let mut wrote = false;
        for sy in 0..src_h {
            let ty = i64::from(dst_y) + i64::from(sy);
            if ty < 0 || ty >= i64::from(self.height) {
                continue;
            }
            for sx in 0..src_w {
                let tx = i64::from(dst_x) + i64::from(sx);
                if tx < 0 || tx >= i64::from(self.width) {
                    continue;
                }
                let s_idx = ((sy as usize) * (src_w as usize) + (sx as usize)) * 4;
                let sa = src[s_idx + 3];
                if sa == 0 {
                    continue;
                }
                let d_idx = ((ty as usize) * (self.width as usize) + (tx as usize)) * 4;
                let blended = alpha_over(
                    [src[s_idx], src[s_idx + 1], src[s_idx + 2], src[s_idx + 3]],
                    [
                        self.pixels[d_idx],
                        self.pixels[d_idx + 1],
                        self.pixels[d_idx + 2],
                        self.pixels[d_idx + 3],
                    ],
                );
                self.pixels[d_idx..d_idx + 4].copy_from_slice(&blended);
                wrote = true;
            }
        }
        if wrote {
            self.dirty = true;
        }
    }

    fn pixel_index(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(((y as usize) * (self.width as usize) + (x as usize)) * 4)
    }
}

fn alpha_over(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let sa = u32::from(src[3]);
    if sa == 255 {
        return src;
    }
    let da = u32::from(dst[3]);
    let inv_sa = 255 - sa;
    let out_a = sa + (da * inv_sa + 127) / 255;
    if out_a == 0 {
        return [0; 4];
    }
    let blend_c = |sc: u8, dc: u8| -> u8 {
        let num = u32::from(sc) * sa * 255 + u32::from(dc) * da * inv_sa;
        ((num + (out_a * 255) / 2) / (out_a * 255)).min(255) as u8
    };
    [
        blend_c(src[0], dst[0]),
        blend_c(src[1], dst[1]),
        blend_c(src[2], dst[2]),
        out_a.min(255) as u8,
    ]
}

#[cfg(test)]
#[path = "drawable_texture_tests.rs"]
mod drawable_texture_tests;
