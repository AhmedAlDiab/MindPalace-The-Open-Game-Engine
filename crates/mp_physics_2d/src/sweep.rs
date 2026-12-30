//! Zero-allocation axis-separated AABB sweep (`move_and_slide`).

/// Re-exported axis-aligned bounding box used by [`move_and_slide`].
pub type Aabb2 = mp_core::Aabb2d;

/// Result of resolving a swept AABB move against axis-aligned solid obstacles.
///
/// Uses Y-up physics coordinates (matching [`crate::PhysicsConfig::default`]
/// gravity `[0.0, -9.81]`): moving with `delta[1] < 0.0` sets `hit_bottom`,
/// and moving with `delta[1] > 0.0` sets `hit_top`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlideResult {
    /// Final resolved box center position.
    pub pos: [f32; 2],
    /// True when movement along `-X` was stopped by a solid wall.
    pub hit_left: bool,
    /// True when movement along `+X` was stopped by a solid wall.
    pub hit_right: bool,
    /// True when movement along `+Y` was stopped by a ceiling.
    pub hit_top: bool,
    /// True when movement along `-Y` was stopped by a floor.
    pub hit_bottom: bool,
}

const EPS: f32 = 1e-4;

/// Sweep an AABB centered at `origin` with `half_extents` by `delta` against `solids`.
///
/// Resolves X then Y using swept interval checks so large single-tick deltas
/// cannot tunnel through thin walls or corners. Performs zero heap allocations
/// and returns safely on non-finite or non-positive inputs.
pub fn move_and_slide(
    origin: [f32; 2],
    half_extents: [f32; 2],
    delta: [f32; 2],
    solids: &[Aabb2],
) -> SlideResult {
    if !origin[0].is_finite() || !origin[1].is_finite() {
        return SlideResult::default();
    }
    if !half_extents[0].is_finite()
        || !half_extents[1].is_finite()
        || half_extents[0] <= 0.0
        || half_extents[1] <= 0.0
        || !delta[0].is_finite()
        || !delta[1].is_finite()
    {
        return SlideResult {
            pos: origin,
            ..SlideResult::default()
        };
    }

    let hx = half_extents[0];
    let hy = half_extents[1];
    let mut pos = origin;
    let mut hit_left = false;
    let mut hit_right = false;
    let mut hit_top = false;
    let mut hit_bottom = false;

    // 1. Resolve X axis (swept from old X span to target X span).
    let target_x = origin[0] + delta[0];
    let mut resolved_x = target_x;
    if delta[0] > 0.0 {
        let old_max_x = origin[0] + hx;
        let new_max_x = target_x + hx;
        for solid in solids {
            if !solid.is_valid() {
                continue;
            }
            if pos[1] + hy <= solid.min[1] + EPS || pos[1] - hy >= solid.max[1] - EPS {
                continue;
            }
            if solid.min[0] >= old_max_x - EPS && solid.min[0] < new_max_x {
                let stop_x = solid.min[0] - hx;
                if stop_x < resolved_x {
                    resolved_x = stop_x;
                    hit_right = true;
                }
            }
        }
    } else if delta[0] < 0.0 {
        let old_min_x = origin[0] - hx;
        let new_min_x = target_x - hx;
        for solid in solids {
            if !solid.is_valid() {
                continue;
            }
            if pos[1] + hy <= solid.min[1] + EPS || pos[1] - hy >= solid.max[1] - EPS {
                continue;
            }
            if solid.max[0] <= old_min_x + EPS && solid.max[0] > new_min_x {
                let stop_x = solid.max[0] + hx;
                if stop_x > resolved_x {
                    resolved_x = stop_x;
                    hit_left = true;
                }
            }
        }
    }
    pos[0] = resolved_x;

    // 2. Resolve Y axis using the resolved X coordinate.
    let target_y = origin[1] + delta[1];
    let mut resolved_y = target_y;
    if delta[1] > 0.0 {
        let old_max_y = origin[1] + hy;
        let new_max_y = target_y + hy;
        for solid in solids {
            if !solid.is_valid() {
                continue;
            }
            if pos[0] + hx <= solid.min[0] + EPS || pos[0] - hx >= solid.max[0] - EPS {
                continue;
            }
            if solid.min[1] >= old_max_y - EPS && solid.min[1] < new_max_y {
                let stop_y = solid.min[1] - hy;
                if stop_y < resolved_y {
                    resolved_y = stop_y;
                    hit_top = true;
                }
            }
        }
    } else if delta[1] < 0.0 {
        let old_min_y = origin[1] - hy;
        let new_min_y = target_y - hy;
        for solid in solids {
            if !solid.is_valid() {
                continue;
            }
            if pos[0] + hx <= solid.min[0] + EPS || pos[0] - hx >= solid.max[0] - EPS {
                continue;
            }
            if solid.max[1] <= old_min_y + EPS && solid.max[1] > new_min_y {
                let stop_y = solid.max[1] + hy;
                if stop_y > resolved_y {
                    resolved_y = stop_y;
                    hit_bottom = true;
                }
            }
        }
    }
    pos[1] = resolved_y;

    SlideResult {
        pos,
        hit_left,
        hit_right,
        hit_top,
        hit_bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_landing_and_ceiling_bonk() {
        let floor = Aabb2::new([-10.0, -2.0], [10.0, 0.0]);
        let res = move_and_slide([0.0, 2.0], [0.5, 1.0], [1.0, -5.0], &[floor]);
        assert!((res.pos[0] - 1.0).abs() < 1e-5);
        assert!((res.pos[1] - 1.0).abs() < 1e-5);
        assert!(res.hit_bottom);
        assert!(!res.hit_top && !res.hit_left && !res.hit_right);

        let ceil = Aabb2::new([-10.0, 5.0], [10.0, 6.0]);
        let res = move_and_slide([0.0, 2.0], [0.5, 1.0], [0.0, 10.0], &[ceil]);
        assert!((res.pos[1] - 4.0).abs() < 1e-5);
        assert!(res.hit_top);
    }

    #[test]
    fn wall_slide_prevents_tunneling_and_slides_vertically() {
        let wall = Aabb2::new([3.0, -10.0], [3.5, 10.0]);
        let res = move_and_slide([0.0, 0.0], [1.0, 1.0], [20.0, 4.0], &[wall]);
        assert!((res.pos[0] - 2.0).abs() < 1e-5);
        assert!((res.pos[1] - 4.0).abs() < 1e-5);
        assert!(res.hit_right);
        assert!(!res.hit_top && !res.hit_bottom && !res.hit_left);

        let left_wall = Aabb2::new([-3.5, -10.0], [-3.0, 10.0]);
        let res = move_and_slide([0.0, 0.0], [1.0, 1.0], [-20.0, -2.0], &[left_wall]);
        assert!((res.pos[0] - -2.0).abs() < 1e-5);
        assert!((res.pos[1] - -2.0).abs() < 1e-5);
        assert!(res.hit_left);
    }

    #[test]
    fn corner_step_zero_delta_and_nan_guards() {
        let floor = Aabb2::new([-10.0, -1.0], [10.0, 0.0]);
        let wall = Aabb2::new([2.0, 0.0], [3.0, 10.0]);
        let res = move_and_slide([0.0, 2.0], [1.0, 1.0], [5.0, -5.0], &[floor, wall]);
        assert!((res.pos[0] - 1.0).abs() < 1e-5);
        assert!((res.pos[1] - 1.0).abs() < 1e-5);
        assert!(res.hit_right && res.hit_bottom);

        let zero = move_and_slide([1.0, 2.0], [0.5, 0.5], [0.0, 0.0], &[floor, wall]);
        assert_eq!(zero.pos, [1.0, 2.0]);
        assert!(!zero.hit_left && !zero.hit_right && !zero.hit_top && !zero.hit_bottom);

        let nan_delta = move_and_slide([1.0, 2.0], [0.5, 0.5], [f32::NAN, 1.0], &[floor]);
        assert_eq!(nan_delta.pos, [1.0, 2.0]);

        let nan_origin = move_and_slide([f32::INFINITY, 2.0], [0.5, 0.5], [1.0, 1.0], &[floor]);
        assert_eq!(nan_origin.pos, [0.0, 0.0]);
    }
}
