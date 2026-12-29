//! Deterministic procedural textures for Obsidian Sanctum (stone & slate).

use mp_render::{
    AddressMode, FilterMode, GpuBackend, SamplerDesc, SamplerId, TextureDesc, TextureFormat,
    TextureId, TextureUsage,
};
use mp_render_2d::Texture2D;

use super::textures_fx::{gen_armor, gen_bronze, gen_crystal, gen_fabric, gen_soft_glow};

pub struct SanctumTextures {
    pub masonry: TextureId,
    pub slate_floor: TextureId,
    pub bronze: TextureId,
    pub crystal: TextureId,
    pub armor: TextureId,
    pub fabric: TextureId,
    pub sampler: SamplerId,
    pub glow_2d: Texture2D,
}

impl SanctumTextures {
    pub fn generate(backend: &mut mp_render::WgpuBackend) -> Result<Self, String> {
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "sanctum-repeat-linear",
                address_u: AddressMode::Repeat,
                address_v: AddressMode::Repeat,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: None,
            })
            .map_err(|e| e.to_string())?;
        let masonry = upload_tex(backend, "sanctum-masonry", 256, &gen_masonry(256))?;
        let slate_floor = upload_tex(backend, "sanctum-slate", 256, &gen_slate_floor(256))?;
        let bronze = upload_tex(backend, "sanctum-bronze", 256, &gen_bronze(256))?;
        let crystal = upload_tex(backend, "sanctum-crystal", 256, &gen_crystal(256))?;
        let armor = upload_tex(backend, "sanctum-armor", 256, &gen_armor(256))?;
        let fabric = upload_tex(backend, "sanctum-fabric", 128, &gen_fabric(128))?;
        let glow_2d =
            Texture2D::from_rgba8(backend, 128, 128, &gen_soft_glow(128), true, "sanctum-glow")
                .map_err(|e| e.to_string())?;
        Ok(Self {
            masonry,
            slate_floor,
            bronze,
            crystal,
            armor,
            fabric,
            sampler,
            glow_2d,
        })
    }

    pub fn destroy(self, backend: &mut mp_render::WgpuBackend) {
        self.glow_2d.destroy(backend);
        backend.destroy_sampler(self.sampler);
        for id in [
            self.masonry,
            self.slate_floor,
            self.bronze,
            self.crystal,
            self.armor,
            self.fabric,
        ] {
            backend.destroy_texture(id);
        }
    }
}

fn upload_tex(
    backend: &mut dyn GpuBackend,
    label: &'static str,
    dim: u32,
    rgba: &[u8],
) -> Result<TextureId, String> {
    let id = backend
        .create_texture(&TextureDesc {
            label,
            width: dim,
            height: dim,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .map_err(|e| e.to_string())?;
    backend
        .write_texture(id, dim, dim, rgba)
        .map_err(|e| e.to_string())?;
    Ok(id)
}

pub fn hash2(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

pub fn fbm(x: f32, y: f32, period: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut freq) = (0.0, 0.5, 1.0);
    for oct in 0..4u32 {
        let p = period.saturating_mul(1 << oct).max(1);
        let (fx, fy) = (x * freq, y * freq);
        let (x0, y0) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let ix0 = x0.rem_euclid(p as i32) as u32;
        let iy0 = y0.rem_euclid(p as i32) as u32;
        let (ix1, iy1) = ((ix0 + 1) % p, (iy0 + 1) % p);
        let s = seed + oct * 17;
        let a = hash2(ix0, iy0, s) + (hash2(ix1, iy0, s) - hash2(ix0, iy0, s)) * sx;
        let b = hash2(ix0, iy1, s) + (hash2(ix1, iy1, s) - hash2(ix0, iy1, s)) * sx;
        sum += (a + (b - a) * sy) * amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum
}

pub fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0) as u8
}

fn gen_masonry(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        let (row, ly) = (y / 32, y % 32);
        let off_x = if row % 2 == 1 { 32 } else { 0 };
        for x in 0..dim {
            let sx = (x + off_x) % dim;
            let (col, lx) = (sx / 64, sx % 64);
            let mortar = ly < 3 || lx < 3;
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 16, 11);
            let fine = fbm(x as f32 / 4.0, y as f32 / 4.0, 64, 37);
            let b = 0.28 + (hash2(col, row, 91) * 0.22 - 0.11) + n * 0.16 + fine * 0.07;
            let base = if mortar {
                0.10 + fine * 0.05
            } else if ly == 3 || lx == 3 {
                b + 0.09
            } else if ly == 31 || lx == 63 {
                b - 0.08
            } else {
                b
            };
            let moss = if mortar && n > 0.52 {
                (n - 0.52) * 0.5
            } else {
                0.0
            };
            let i = ((y * dim + x) * 4) as usize;
            out[i] = to_u8(base * 0.90 - moss * 0.05);
            out[i + 1] = to_u8(base * 0.95 + moss * 0.25);
            out[i + 2] = to_u8(base * 1.12);
            out[i + 3] = 255;
        }
    }
    out
}

fn gen_slate_floor(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        let (ty, ly) = (y / 64, y % 64);
        for x in 0..dim {
            let (tx, lx) = (x / 64, x % 64);
            let edge = lx.min(63 - lx).min(ly.min(63 - ly));
            let cut = (lx as i32 - 32).abs() + (ly as i32 - 32).abs() > 54;
            let n = fbm(x as f32 / 16.0, y as f32 / 16.0, 16, 55);
            let grain = fbm(x as f32 / 4.0, y as f32 / 4.0, 64, 73);
            let i = ((y * dim + x) * 4) as usize;
            if edge < 2 || cut {
                let g = 0.08 + grain * 0.04;
                out[i] = to_u8(g * 0.9);
                out[i + 1] = to_u8(g);
                out[i + 2] = to_u8(g * 1.25);
            } else if edge == 5 || edge == 6 {
                out[i] = to_u8(0.56 + n * 0.18);
                out[i + 1] = to_u8(0.41 + n * 0.12);
                out[i + 2] = to_u8(0.19 + n * 0.06);
            } else {
                let bv = if edge == 2 { 0.09 } else { 0.0 };
                let b = 0.25 + (hash2(tx, ty, 203) * 0.14 - 0.07) + n * 0.14 + grain * 0.06 + bv;
                out[i] = to_u8(b * 0.85);
                out[i + 1] = to_u8(b * 0.96);
                out[i + 2] = to_u8(b * 1.18);
            }
            out[i + 3] = 255;
        }
    }
    out
}
