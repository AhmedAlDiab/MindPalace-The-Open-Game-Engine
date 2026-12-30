//! Opt-in swept continuous collision detection and deterministic body sleeping.

use crate::body::{BodyType, RigidBody2D};
use crate::narrowphase::Contact2D;
use crate::queries_geom::ray_aabb;
use crate::warm_start::BodyIndex;
use crate::world::{MAX_BODIES, PhysicsConfig};

/// Integrate positions for all non-static, non-sleeping bodies.
///
/// When `body.ccd` is `true` and per-step displacement exceeds half the body's
/// minimum AABB extent, sweeps its AABB against static non-sensor bodies and
/// clamps motion at the earliest hit to prevent tunneling through thin walls.
pub(crate) fn integrate_with_ccd(bodies: &mut [Option<RigidBody2D>; MAX_BODIES], dt: f32) {
    // Snapshot static non-sensor AABBs without heap allocation.
    let mut statics = [([0.0_f32; 2], [0.0_f32; 2]); MAX_BODIES];
    let mut static_count = 0usize;
    for body in bodies.iter().flatten() {
        if body.body_type == BodyType::Static && !body.is_sensor {
            let aabb = body.shape.aabb(body.pos, body.rot);
            statics[static_count] = (aabb.min, aabb.max);
            static_count += 1;
        }
    }

    for body in bodies.iter_mut().flatten() {
        if body.body_type == BodyType::Static || body.sleeping {
            body.clear_forces();
            continue;
        }
        if body.body_type == BodyType::Dynamic && body.ccd {
            let delta = [body.vel[0] * dt, body.vel[1] * dt];
            let disp = libm::hypotf(delta[0], delta[1]);
            let aabb = body.shape.aabb(body.pos, body.rot);
            let hw = (aabb.max[0] - aabb.min[0]).max(0.0) * 0.5;
            let hh = (aabb.max[1] - aabb.min[1]).max(0.0) * 0.5;
            let min_half = hw.min(hh);
            if disp.is_finite() && disp > min_half && min_half > 0.0 {
                let mut best_toi = 1.0_f32;
                let mut best_normal = [0.0_f32; 2];
                let mut hit = false;
                for &(s_min, s_max) in &statics[..static_count] {
                    let min = [s_min[0] - hw, s_min[1] - hh];
                    let max = [s_max[0] + hw, s_max[1] + hh];
                    if let Some((toi, normal)) = ray_aabb(body.pos, delta, best_toi, min, max)
                        && toi < best_toi
                    {
                        best_toi = toi;
                        best_normal = normal;
                        hit = true;
                    }
                }
                if hit {
                    let clamped_t = (best_toi - 1e-3).max(0.0);
                    body.apply_position_correction(
                        [delta[0] * clamped_t, delta[1] * clamped_t],
                        body.ang_vel * dt * clamped_t,
                    );
                    let vn = body.vel[0] * best_normal[0] + body.vel[1] * best_normal[1];
                    if vn < 0.0 {
                        body.vel[0] -= best_normal[0] * vn;
                        body.vel[1] -= best_normal[1] * vn;
                    }
                    body.clear_forces();
                    continue;
                }
            }
        }
        body.integrate_pose(dt);
        body.clear_forces();
    }
}

/// Wake sleeping dynamic bodies touched by any non-sleeping dynamic or kinematic body.
pub(crate) fn wake_contact_partners(
    bodies: &mut [Option<RigidBody2D>; MAX_BODIES],
    contacts: &[Contact2D],
    body_index: &BodyIndex,
) {
    for c in contacts {
        let (Some(ia), Some(ib)) = (body_index.get(c.a.0), body_index.get(c.b.0)) else {
            continue;
        };
        if ia == ib {
            continue;
        }
        let wake_a = bodies[ib].is_some_and(|b| b.body_type != BodyType::Static && !b.sleeping)
            && bodies[ia].is_some_and(|a| a.body_type == BodyType::Dynamic && a.sleeping);
        let wake_b = bodies[ia].is_some_and(|a| a.body_type != BodyType::Static && !a.sleeping)
            && bodies[ib].is_some_and(|b| b.body_type == BodyType::Dynamic && b.sleeping);
        if wake_a && let Some(a) = bodies[ia].as_mut() {
            a.wake();
        }
        if wake_b && let Some(b) = bodies[ib].as_mut() {
            b.wake();
        }
    }
}

/// Update deterministic sleep counters and transition calm dynamic bodies to sleep.
pub(crate) fn update_sleeping(
    bodies: &mut [Option<RigidBody2D>; MAX_BODIES],
    config: &PhysicsConfig,
) {
    if !config.sleep_enabled {
        return;
    }
    let lin_thresh = if config.sleep_linear_threshold.is_finite() {
        config.sleep_linear_threshold.max(0.0)
    } else {
        0.0
    };
    let ang_thresh = if config.sleep_angular_threshold.is_finite() {
        config.sleep_angular_threshold.max(0.0)
    } else {
        0.0
    };
    for body in bodies.iter_mut().flatten() {
        if body.body_type != BodyType::Dynamic {
            continue;
        }
        let speed = libm::hypotf(body.vel[0], body.vel[1]);
        if speed <= lin_thresh && body.ang_vel.abs() <= ang_thresh {
            body.sleep_ticks = body.sleep_ticks.saturating_add(1);
            if body.sleep_ticks >= config.sleep_ticks_threshold {
                body.sleeping = true;
                body.vel = [0.0, 0.0];
                body.ang_vel = 0.0;
            }
        } else {
            body.wake();
        }
    }
}

#[cfg(test)]
#[path = "ccd_sleep_tests.rs"]
mod tests;
