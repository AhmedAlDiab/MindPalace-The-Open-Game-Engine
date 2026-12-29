//! Procedural sci-fi industrial & mech plating textures for Aegis Protocol.

use mp_render::{
    AddressMode, FilterMode, GpuBackend, SamplerDesc, SamplerId, TextureDesc, TextureFormat,
    TextureId, TextureUsage,
};
use mp_render_2d::Texture2D;

pub struct AegisTextures {
    pub concrete: TextureId,
    pub hazard: TextureId,
    pub cobalt: TextureId,
    pub obsidian: TextureId,
    pub crate_tex: TextureId,
    pub holo_tile: TextureId,
    pub sampler: SamplerId,
    pub glow_2d: Texture2D,
}

impl AegisTextures {
    pub fn generate(backend: &mut mp_render::WgpuBackend) -> Result<Self, String> {
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "aegis-repeat-linear",
                address_u: AddressMode::Repeat,
                address_v: AddressMode::Repeat,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: None,
            })
            .map_err(|e| e.to_string())?;
        let glow_2d = Texture2D::from_rgba8(backend, 128, 128, &gen_glow(128), true, "aegis-glow")
            .map_err(|e| e.to_string())?;
        Ok(Self {
            concrete: up(backend, "aegis-concrete", 256, &gen_concrete(256))?,
            hazard: up(backend, "aegis-hazard", 128, &gen_hazard(128))?,
            cobalt: up(
                backend,
                "aegis-cobalt",
                256,
                &gen_armor(256, [0.16, 0.44, 0.88], [0.88, 0.92, 0.98]),
            )?,
            obsidian: up(
                backend,
                "aegis-obsidian",
                256,
                &gen_armor(256, [0.14, 0.16, 0.21], [0.84, 0.16, 0.18]),
            )?,
            crate_tex: up(backend, "aegis-crate", 128, &gen_crate(128))?,
            holo_tile: up(backend, "aegis-holo", 128, &gen_holo_tile(128))?,
            sampler,
            glow_2d,
        })
    }

    pub fn destroy(self, backend: &mut mp_render::WgpuBackend) {
        self.glow_2d.destroy(backend);
        backend.destroy_sampler(self.sampler);
        for id in [
            self.concrete,
            self.hazard,
            self.cobalt,
            self.obsidian,
            self.crate_tex,
            self.holo_tile,
        ] {
            backend.destroy_texture(id);
        }
    }
}

fn up(
    b: &mut dyn GpuBackend,
    label: &'static str,
    dim: u32,
    px: &[u8],
) -> Result<TextureId, String> {
    let id = b
        .create_texture(&TextureDesc {
            label,
            width: dim,
            height: dim,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .map_err(|e| e.to_string())?;
    b.write_texture(id, dim, dim, px)
        .map_err(|e| e.to_string())?;
    Ok(id)
}

fn h2(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn u8c(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0) as u8
}

fn gen_concrete(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        let ly = y % 64;
        for x in 0..dim {
            let lx = x % 64;
            let n = h2(x / 4, y / 4, 17) * 0.08 + h2(x / 2, y / 2, 53) * 0.04;
            let seam = lx < 2 || ly < 2 || lx == 63 || ly == 63;
            let bevel = lx == 2 || ly == 2;
            let corner = (lx == 6 || lx == 57) && (ly == 6 || ly == 57);
            let lum = if seam {
                0.14
            } else if bevel {
                0.56
            } else if corner {
                0.24
            } else {
                0.42 + n
            };
            let i = ((y * dim + x) * 4) as usize;
            out[i] = u8c(lum * 0.94);
            out[i + 1] = u8c(lum * 0.96);
            out[i + 2] = u8c(lum * 1.06);
            out[i + 3] = 255;
        }
    }
    out
}

fn gen_hazard(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let stripe = ((x + y) / 16) % 2 == 0;
            let grit = h2(x / 2, y / 2, 97) * 0.10;
            let i = ((y * dim + x) * 4) as usize;
            if stripe {
                out[i] = u8c(0.92 - grit);
                out[i + 1] = u8c(0.68 - grit * 0.8);
                out[i + 2] = u8c(0.10);
            } else {
                out[i] = u8c(0.11 + grit * 0.4);
                out[i + 1] = u8c(0.12 + grit * 0.4);
                out[i + 2] = u8c(0.15 + grit * 0.4);
            }
            out[i + 3] = 255;
        }
    }
    out
}

fn gen_armor(dim: u32, primary: [f32; 3], accent: [f32; 3]) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let n = h2(x / 4, y / 4, 151) * 0.09;
            let seam = (x % 64 < 2) || (y % 64 < 2);
            let stripe = y > 24 && y < 44;
            let i = ((y * dim + x) * 4) as usize;
            let col = if seam {
                [0.06, 0.07, 0.09]
            } else if stripe {
                accent
            } else {
                primary
            };
            out[i] = u8c(col[0] + n * 0.7);
            out[i + 1] = u8c(col[1] + n * 0.7);
            out[i + 2] = u8c(col[2] + n * 0.7);
            out[i + 3] = 255;
        }
    }
    out
}

fn gen_crate(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let frame = x < 10 || x >= dim - 10 || y < 10 || y >= dim - 10;
            let rib = (x % 16) < 4;
            let n = h2(x / 2, y / 2, 223) * 0.07;
            let k = if frame {
                0.24
            } else if rib {
                0.34
            } else {
                0.46
            } + n;
            let i = ((y * dim + x) * 4) as usize;
            out[i] = u8c(k * 0.96);
            out[i + 1] = u8c(k * 1.02);
            out[i + 2] = u8c(k * 0.72);
            out[i + 3] = 255;
        }
    }
    out
}

fn gen_holo_tile(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    for y in 0..dim {
        for x in 0..dim {
            let e = x.min(dim - 1 - x).min(y.min(dim - 1 - y));
            let scan = if ((x + y) / 6) % 2 == 0 { 0.34 } else { 0.14 };
            let a = if e < 7 {
                0.95
            } else if e < 12 {
                0.55
            } else {
                scan
            };
            let i = ((y * dim + x) * 4) as usize;
            out[i] = 255;
            out[i + 1] = 255;
            out[i + 2] = 255;
            out[i + 3] = u8c(a);
        }
    }
    out
}

fn gen_glow(dim: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dim * dim * 4) as usize];
    let c = (dim as f32 - 1.0) * 0.5;
    for y in 0..dim {
        for x in 0..dim {
            let r = ((x as f32 - c) / c)
                .hypot((y as f32 - c) / c)
                .clamp(0.0, 1.0);
            let i = ((y * dim + x) * 4) as usize;
            out[i] = 255;
            out[i + 1] = 255;
            out[i + 2] = 255;
            out[i + 3] = u8c((1.0 - r).powf(2.5));
        }
    }
    out
}
