//! Deterministic axial/cube Hex coordinates, rings, spirals, and picking.

use serde::{Deserialize, Serialize};

use super::coords::{to_i32_checked, valid_point_origin_size};

/// Hex cell orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HexOrientation {
    /// Pointy top variant.
    PointyTop,
    /// Flat top variant.
    FlatTop,
}

/// Axial hex coordinate `(q, r)` with implied cube `s = -q - r`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct HexCoord {
    /// Q.
    pub q: i32,
    /// R.
    pub r: i32,
}

const HEX_DIRS: [(i32, i32); 6] = [(1, 0), (1, -1), (0, -1), (-1, 0), (-1, 1), (0, 1)];

impl HexCoord {
    /// Create a new instance.
    pub const fn new(q: i32, r: i32) -> Self {
        Self { q, r }
    }

    /// S.
    pub const fn s(&self) -> i32 {
        -self.q - self.r
    }

    /// Neighbors.
    pub fn neighbors(self) -> [HexCoord; 6] {
        let mut out = [self; 6];
        for (slot, (dq, dr)) in out.iter_mut().zip(HEX_DIRS) {
            *slot = HexCoord::new(self.q.saturating_add(dq), self.r.saturating_add(dr));
        }
        out
    }

    /// Distance.
    pub fn distance(self, other: HexCoord) -> u32 {
        let dq = self.q.abs_diff(other.q);
        let dr = self.r.abs_diff(other.r);
        let ds = self.s().abs_diff(other.s());
        dq.max(dr).max(ds)
    }

    /// Write the hex ring at exact `radius` into `out`; returns count written.
    pub fn ring(self, radius: u32, out: &mut [HexCoord]) -> usize {
        if out.is_empty() {
            return 0;
        }
        if radius == 0 {
            out[0] = self;
            return 1;
        }
        let rad = radius as i32;
        let mut cur = HexCoord::new(
            self.q.saturating_add(HEX_DIRS[4].0 * rad),
            self.r.saturating_add(HEX_DIRS[4].1 * rad),
        );
        let mut written = 0;
        for (dq, dr) in HEX_DIRS {
            for _ in 0..radius {
                if written >= out.len() {
                    return written;
                }
                out[written] = cur;
                written += 1;
                cur = HexCoord::new(cur.q.saturating_add(dq), cur.r.saturating_add(dr));
            }
        }
        written
    }

    /// Write concentric rings `0..=max_radius` into `out`; returns count written.
    pub fn spiral(self, max_radius: u32, out: &mut [HexCoord]) -> usize {
        let mut written = 0;
        for radius in 0..=max_radius {
            if written >= out.len() {
                break;
            }
            written += self.ring(radius, &mut out[written..]);
        }
        written
    }
}

/// Radius-bounded hex grid supporting pointy-top and flat-top picking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HexGrid {
    /// Radius.
    pub radius: i32,
    /// Hex size.
    pub hex_size: f32,
    /// Origin.
    pub origin: [f32; 2],
    /// Orientation.
    pub orientation: HexOrientation,
}

impl HexGrid {
    /// Create a new instance.
    pub const fn new(
        radius: i32,
        hex_size: f32,
        origin: [f32; 2],
        orientation: HexOrientation,
    ) -> Self {
        Self {
            radius,
            hex_size,
            origin,
            orientation,
        }
    }

    /// In bounds.
    pub fn in_bounds(&self, h: HexCoord) -> bool {
        self.radius >= 0 && HexCoord::new(0, 0).distance(h) <= self.radius as u32
    }

    /// Hex to pixel.
    pub fn hex_to_pixel(&self, h: HexCoord) -> [f32; 2] {
        let sqrt3 = 3.0_f32.sqrt();
        let (q, r) = (h.q as f32, h.r as f32);
        let (x, y) = match self.orientation {
            HexOrientation::PointyTop => (sqrt3 * q + (sqrt3 * 0.5) * r, 1.5 * r),
            HexOrientation::FlatTop => (1.5 * q, (sqrt3 * 0.5) * q + sqrt3 * r),
        };
        [
            self.origin[0] + self.hex_size * x,
            self.origin[1] + self.hex_size * y,
        ]
    }

    /// Pixel to hex.
    pub fn pixel_to_hex(&self, point: [f32; 2]) -> Option<HexCoord> {
        if !valid_point_origin_size(point, self.origin, [self.hex_size, self.hex_size])
            || self.radius < 0
        {
            return None;
        }
        let sqrt3 = 3.0_f32.sqrt();
        let (px, py) = (point[0] - self.origin[0], point[1] - self.origin[1]);
        let (fq, fr) = match self.orientation {
            HexOrientation::PointyTop => (
                ((sqrt3 / 3.0) * px - (1.0 / 3.0) * py) / self.hex_size,
                ((2.0 / 3.0) * py) / self.hex_size,
            ),
            HexOrientation::FlatTop => (
                ((2.0 / 3.0) * px) / self.hex_size,
                ((-1.0 / 3.0) * px + (sqrt3 / 3.0) * py) / self.hex_size,
            ),
        };
        let h = cube_round(fq, fr)?;
        self.in_bounds(h).then_some(h)
    }
}

fn cube_round(fq: f32, fr: f32) -> Option<HexCoord> {
    let fs = -fq - fr;
    let (mut rq, mut rr, rs) = (fq.round(), fr.round(), fs.round());
    let (dq, dr, ds) = ((rq - fq).abs(), (rr - fr).abs(), (rs - fs).abs());
    if dq > dr && dq > ds {
        rq = -rr - rs;
    } else if dr > ds {
        rr = -rq - rs;
    }
    Some(HexCoord::new(to_i32_checked(rq)?, to_i32_checked(rr)?))
}
