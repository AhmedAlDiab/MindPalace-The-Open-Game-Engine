//! Zero-allocation axis-separated 3D AABB slide/sweep helper.

use crate::aabb3::{Aabb3, finite3};

/// Result of calling [`move_and_slide_3d`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlideResult3 {
    /// Final resolved center position.
    pub pos: [f32; 3],
    /// Contact direction along X (`+1` moving positive, `-1` moving negative, `0` none).
    pub hit_x: i8,
    /// Contact direction along Y (`+1` ceiling, `-1` floor, `0` none).
    pub hit_y: i8,
    /// Contact direction along Z (`+1` moving positive, `-1` moving negative, `0` none).
    pub hit_z: i8,
    /// `true` when resting on or hitting a solid surface below (`hit_y < 0`).
    pub grounded: bool,
}

/// Move an axis-aligned box `(origin, half_extents)` by `delta` against `solids`
/// using deterministic axis-separated resolution (`X -> Z -> Y`).
///
/// Non-finite inputs or negative `half_extents` return `origin` unchanged with zero hits.
/// Performs zero heap allocations.
pub fn move_and_slide_3d(
    origin: [f32; 3],
    half_extents: [f32; 3],
    delta: [f32; 3],
    solids: &[Aabb3],
) -> SlideResult3 {
    let mut res = SlideResult3 {
        pos: origin,
        hit_x: 0,
        hit_y: 0,
        hit_z: 0,
        grounded: false,
    };
    if !finite3(origin) || !finite3(half_extents) || !finite3(delta) {
        return res;
    }
    if half_extents[0] < 0.0 || half_extents[1] < 0.0 || half_extents[2] < 0.0 {
        return res;
    }

    // X -> Z -> Y axis-separated resolution prevents wall/pillar corner snagging.
    res.hit_x = resolve_axis(&mut res.pos, half_extents, delta[0], 0, solids);
    res.hit_z = resolve_axis(&mut res.pos, half_extents, delta[2], 2, solids);
    res.hit_y = resolve_axis(&mut res.pos, half_extents, delta[1], 1, solids);
    res.grounded = res.hit_y < 0;
    res
}

fn resolve_axis(
    pos: &mut [f32; 3],
    half: [f32; 3],
    move_amt: f32,
    axis: usize,
    solids: &[Aabb3],
) -> i8 {
    if move_amt == 0.0 {
        return 0;
    }
    pos[axis] += move_amt;
    let mut hit = 0i8;
    for solid in solids {
        if !solid.is_valid() {
            continue;
        }
        let mover = Aabb3::new(
            [pos[0] - half[0], pos[1] - half[1], pos[2] - half[2]],
            [pos[0] + half[0], pos[1] + half[1], pos[2] + half[2]],
        );
        if !mover.intersects(solid) {
            continue;
        }
        // Strict overlap on the two orthogonal axes to avoid snagging on flush seams.
        let (a1, a2) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        if mover.max[a1] <= solid.min[a1]
            || mover.min[a1] >= solid.max[a1]
            || mover.max[a2] <= solid.min[a2]
            || mover.min[a2] >= solid.max[a2]
        {
            continue;
        }
        if move_amt > 0.0 {
            let clamped = solid.min[axis] - half[axis];
            if clamped < pos[axis] {
                pos[axis] = clamped;
                hit = 1;
            }
        } else {
            let clamped = solid.max[axis] + half[axis];
            if clamped > pos[axis] {
                pos[axis] = clamped;
                hit = -1;
            }
        }
    }
    hit
}

#[cfg(test)]
#[path = "sweep3_tests.rs"]
mod tests;
