//! Tiny software rasterizer for baking the 1024x512 procedural harbor atlas.

pub const ATLAS_W: u32 = 1024;
pub const ATLAS_H: u32 = 512;

pub struct AtlasCanvas {
    pub pixels: Vec<u8>,
}

impl AtlasCanvas {
    pub fn new() -> Self {
        Self {
            pixels: vec![0u8; (ATLAS_W * ATLAS_H * 4) as usize],
        }
    }

    pub fn blend(&mut self, x: i32, y: i32, col: [f32; 4]) {
        if x < 0 || y < 0 || x >= ATLAS_W as i32 || y >= ATLAS_H as i32 || col[3] <= 0.0 {
            return;
        }
        let i = ((y as u32 * ATLAS_W + x as u32) * 4) as usize;
        let a = col[3].clamp(0.0, 1.0);
        let inv = 1.0 - a;
        self.pixels[i] =
            ((col[0].clamp(0.0, 1.0) * a + self.pixels[i] as f32 / 255.0 * inv) * 255.0) as u8;
        self.pixels[i + 1] =
            ((col[1].clamp(0.0, 1.0) * a + self.pixels[i + 1] as f32 / 255.0 * inv) * 255.0) as u8;
        self.pixels[i + 2] =
            ((col[2].clamp(0.0, 1.0) * a + self.pixels[i + 2] as f32 / 255.0 * inv) * 255.0) as u8;
        self.pixels[i + 3] =
            ((a + self.pixels[i + 3] as f32 / 255.0 * inv).clamp(0.0, 1.0) * 255.0) as u8;
    }

    pub fn set(&mut self, x: i32, y: i32, col: [u8; 4]) {
        if x < 0 || y < 0 || x >= ATLAS_W as i32 || y >= ATLAS_H as i32 {
            return;
        }
        let i = ((y as u32 * ATLAS_W + x as u32) * 4) as usize;
        self.pixels[i..i + 4].copy_from_slice(&col);
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: [f32; 4]) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                self.blend(px, py, col);
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, col: [f32; 4]) {
        let x0 = (cx - r - 1.0).floor() as i32;
        let x1 = (cx + r + 1.0).ceil() as i32;
        let y0 = (cy - r - 1.0).floor() as i32;
        let y1 = (cy + r + 1.0).ceil() as i32;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                if d <= r {
                    let edge = (r - d).clamp(0.0, 1.0);
                    self.blend(px, py, [col[0], col[1], col[2], col[3] * edge]);
                }
            }
        }
    }

    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, col: [f32; 4]) {
        let (x0, x1) = ((cx - rx - 1.0) as i32, (cx + rx + 1.0) as i32);
        let (y0, y1) = ((cy - ry - 1.0) as i32, (cy + ry + 1.0) as i32);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let nx = (px as f32 - cx) / rx.max(0.5);
                let ny = (py as f32 - cy) / ry.max(0.5);
                let d = (nx * nx + ny * ny).sqrt();
                if d <= 1.0 {
                    let edge = ((1.0 - d) * rx.min(ry)).clamp(0.0, 1.0);
                    self.blend(px, py, [col[0], col[1], col[2], col[3] * edge]);
                }
            }
        }
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], thick: f32, col: [f32; 4]) {
        let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) * 1.5).max(1.0) as i32;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let x = a[0] + (b[0] - a[0]) * t;
            let y = a[1] + (b[1] - a[1]) * t;
            self.circle(x, y, thick * 0.5, col);
        }
    }
}

pub fn uv(x: u32, y: u32, w: u32, h: u32) -> [f32; 4] {
    [
        (x as f32 + 0.5) / ATLAS_W as f32,
        (y as f32 + 0.5) / ATLAS_H as f32,
        (x as f32 + w as f32 - 0.5) / ATLAS_W as f32,
        (y as f32 + h as f32 - 0.5) / ATLAS_H as f32,
    ]
}

pub fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

pub fn rgba_u8(r: f32, g: f32, b: f32, a: f32) -> [u8; 4] {
    [
        (r.clamp(0.0, 1.0) * 255.0) as u8,
        (g.clamp(0.0, 1.0) * 255.0) as u8,
        (b.clamp(0.0, 1.0) * 255.0) as u8,
        (a.clamp(0.0, 1.0) * 255.0) as u8,
    ]
}
