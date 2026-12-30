//! Fixed-capacity particle pool.
//!
//! Particles live in one array of [`MAX_PARTICLES`] entries and are drawn
//! through [`QuadBatch`], so emission and rendering never allocate.

use mp_core::{Aabb2d, DeterministicRng};
use mp_render_2d::{QuadBatch, QuadInstance};

/// Maximum live particles.
pub const MAX_PARTICLES: usize = 1024;

/// How an emitter spawns particles.
#[derive(Clone, Copy, Debug)]
pub struct EmitterSpec {
    /// Seconds a particle stays alive.
    pub lifetime: f32,
    /// Minimum and maximum initial speed along a random direction.
    pub speed: [f32; 2],
    /// Constant acceleration in pixels per second squared.
    pub gravity: [f32; 2],
    /// Start size.
    pub start_size: f32,
    /// End size.
    pub end_size: f32,
    /// Start color.
    pub start_color: [f32; 4],
    /// End color.
    pub end_color: [f32; 4],
    /// Particles emitted per second; `0.0` disables automatic emission.
    pub rate: f32,
    /// Optional normalized atlas UV rectangle `[u0, v0, u1, v1]` for textured particles.
    pub uv_rect: Option<[f32; 4]>,
    /// Optional texture slot bound to `uv_rect` when emitting sprite particles.
    pub texture_slot: Option<u32>,
}

impl EmitterSpec {
    /// Attach an atlas UV rectangle and texture slot so particles render as textured sprites.
    pub const fn with_atlas_frame(mut self, uv_rect: [f32; 4], texture_slot: u32) -> Self {
        self.uv_rect = Some(uv_rect);
        self.texture_slot = Some(texture_slot);
        self
    }
}

impl Default for EmitterSpec {
    fn default() -> Self {
        Self {
            lifetime: 1.0,
            speed: [40.0, 120.0],
            gravity: [0.0, 120.0],
            start_size: 24.0,
            end_size: 0.0,
            start_color: [1.0, 1.0, 1.0, 1.0],
            end_color: [1.0, 1.0, 1.0, 0.0],
            rate: 0.0,
            uv_rect: None,
            texture_slot: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    active: bool,
    position: [f32; 2],
    velocity: [f32; 2],
    age: f32,
    life: f32,
    start_size: f32,
    end_size: f32,
    start_color: [f32; 4],
    end_color: [f32; 4],
    gravity: [f32; 2],
    atlas: Option<([f32; 4], u32)>,
}

impl Particle {
    const EMPTY: Self = Self {
        active: false,
        position: [0.0; 2],
        velocity: [0.0; 2],
        age: 0.0,
        life: 1.0,
        start_size: 0.0,
        end_size: 0.0,
        start_color: [0.0; 4],
        end_color: [0.0; 4],
        gravity: [0.0; 2],
        atlas: None,
    };

    fn alpha(&self) -> f32 {
        let t = (self.age / self.life.max(f32::EPSILON)).clamp(0.0, 1.0);
        1.0 - t
    }
}

/// Array-backed particle pool. Heap-boxed array: a by-value pool is
/// ~200 KB and overflows main-thread stacks when nested inside `FxState`.
#[derive(Clone, Debug)]
pub struct ParticlePool {
    particles: Box<[Particle]>,
    rng: DeterministicRng,
    carry: f32,
    cursor: usize,
    /// Cached live count, kept exact by `emit`, `update` and `clear`.
    alive: usize,
}

impl ParticlePool {
    /// Create a pool with a seeded generator, so runs stay reproducible.
    pub fn new(seed: u64) -> Self {
        Self {
            particles: vec![Particle::EMPTY; MAX_PARTICLES].into_boxed_slice(),
            rng: DeterministicRng::new(seed),
            carry: 0.0,
            cursor: 0,
            alive: 0,
        }
    }

    /// Number of live particles.
    pub fn alive(&self) -> usize {
        self.alive
    }

    /// Advance every particle and the automatic emitter.
    pub fn update(&mut self, dt: f32) {
        let dt = dt.max(0.0);
        for particle in self.particles.iter_mut() {
            if !particle.active {
                continue;
            }
            particle.age += dt;
            particle.velocity[0] += particle.gravity[0] * dt;
            particle.velocity[1] += particle.gravity[1] * dt;
            particle.position[0] += particle.velocity[0] * dt;
            particle.position[1] += particle.velocity[1] * dt;
            if particle.age >= particle.life {
                particle.active = false;
                self.alive = self.alive.saturating_sub(1);
            }
        }
    }

    /// Emit `count` particles from `origin`. Returns how many were created.
    pub fn emit(&mut self, spec: &EmitterSpec, origin: [f32; 2], count: u16) -> usize {
        let mut created = 0;
        for _ in 0..count {
            let mut found = None;
            for offset in 0..MAX_PARTICLES {
                let index = (self.cursor + offset) % MAX_PARTICLES;
                if !self.particles[index].active {
                    found = Some(index);
                    self.cursor = (index + 1) % MAX_PARTICLES;
                    break;
                }
            }
            let Some(index) = found else {
                break;
            };
            let angle = self.rng.next_f32() * core::f32::consts::TAU;
            let low = spec.speed[0].min(spec.speed[1]);
            let high = spec.speed[0].max(spec.speed[1]);
            let speed = low + self.rng.next_f32() * (high - low);
            let (sin, cos) = mp_core::sin_cos_rad(angle);
            self.particles[index] = Particle {
                active: true,
                position: origin,
                velocity: [cos * speed, sin * speed],
                age: 0.0,
                life: spec.lifetime.max(0.001),
                start_size: spec.start_size,
                end_size: spec.end_size,
                start_color: spec.start_color,
                end_color: spec.end_color,
                gravity: spec.gravity,
                atlas: spec.uv_rect.zip(spec.texture_slot),
            };
            self.alive += 1;
            created += 1;
        }
        created
    }

    /// Emit by time: `rate` particles per second, with carry-over.
    pub fn emit_timed(&mut self, spec: &EmitterSpec, origin: [f32; 2], dt: f32) {
        if !spec.rate.is_finite() || spec.rate <= 0.0 {
            return;
        }
        let step = spec.rate * dt.max(0.0);
        if !step.is_finite() {
            // A non-finite step would poison `carry` forever.
            return;
        }
        self.carry += step;
        if !self.carry.is_finite() {
            self.carry = 0.0;
        }
        let whole = self.carry.floor();
        if whole >= 1.0 {
            self.carry -= whole;
            self.emit(spec, origin, whole.min(f32::from(u16::MAX)) as u16);
        }
    }

    /// Drop every live particle and reset the emission carry.
    pub fn clear(&mut self) {
        for particle in self.particles.iter_mut() {
            *particle = Particle::EMPTY;
        }
        self.alive = 0;
        self.carry = 0.0;
        self.cursor = 0;
    }

    /// Append one quad per live particle into a batch (legacy shim).
    pub fn quads_into(&mut self, batch: &mut QuadBatch) {
        self.emit_into(batch.instances_vec_mut());
    }

    /// Append one quad per live particle. Dead particles add nothing.
    pub fn emit_into(&self, out: &mut Vec<QuadInstance>) {
        self.emit_into_layer(out, 0.0);
    }

    /// Append live particles at an explicit draw-order layer.
    pub fn emit_into_layer(&self, out: &mut Vec<QuadInstance>, z_layer: f32) {
        for particle in self.particles.iter() {
            if !particle.active {
                continue;
            }
            let t = (particle.age / particle.life.max(f32::EPSILON)).clamp(0.0, 1.0);
            let size = particle.start_size + (particle.end_size - particle.start_size) * t;
            if size <= 0.0 {
                continue;
            }
            let (s, e) = (particle.start_color, particle.end_color);
            let mut color = [
                s[0] + (e[0] - s[0]) * t,
                s[1] + (e[1] - s[1]) * t,
                s[2] + (e[2] - s[2]) * t,
                s[3] + (e[3] - s[3]) * t,
            ];
            color[3] *= particle.alpha();
            let (rgba, half, p) = (crate::linear_rgba(color), size * 0.5, particle.position);
            out.push(match particle.atlas {
                Some((uv, slot)) => {
                    QuadInstance::sprite(p, [size, size], 0.0, uv, rgba, slot, z_layer)
                }
                None => QuadInstance::sdf_with_layer(
                    p,
                    [half, half],
                    0.0,
                    half,
                    rgba,
                    [0.0; 4],
                    0.0,
                    z_layer,
                ),
            });
        }
    }

    /// Emit into one area, useful for explosions and impact sparks.
    pub fn emit_in_aabb(&mut self, spec: &EmitterSpec, area: &Aabb2d, count: u16) -> usize {
        let mut created = 0;
        for _ in 0..count {
            let origin = [
                area.min[0] + self.rng.next_f32() * (area.max[0] - area.min[0]),
                area.min[1] + self.rng.next_f32() * (area.max[1] - area.min[1]),
            ];
            if self.emit(spec, origin, 1) == 0 {
                break;
            }
            created += 1;
        }
        created
    }

    /// True when two particles are close enough to look like one blob.
    pub fn crowded(&self, a: usize, b: usize) -> bool {
        match (self.particles.get(a), self.particles.get(b)) {
            (Some(first), Some(second)) if first.active && second.active => {
                let dx = first.position[0] - second.position[0];
                let dy = first.position[1] - second.position[1];
                dx * dx + dy * dy < 4.0
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[path = "particles_tests.rs"]
mod tests;
