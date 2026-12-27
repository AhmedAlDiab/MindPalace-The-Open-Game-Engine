//! Circles, circle/box overlap and minimum translation vectors.

use crate::aabb::Aabb2d;

/// A circle in canvas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Circle2d {
    /// Center.
    pub center: [f32; 2],
    /// Radius.
    pub radius: f32,
}

impl Circle2d {
    /// Create a new instance.
    pub fn new(center: [f32; 2], radius: f32) -> Self {
        Self { center, radius }
    }

    /// True when the circles share interior area.
    pub fn overlaps(&self, other: &Circle2d) -> bool {
        let distance = distance_squared(self.center, other.center);
        let radius = self.radius + other.radius;
        distance < radius * radius
    }

    /// Smallest push that separates `self` from `other`.
    ///
    /// Concentric circles push along `+x`, so the result never depends on
    /// floating-point noise.
    pub fn mtv(&self, other: &Circle2d) -> Option<[f32; 2]> {
        if !self.overlaps(other) {
            return None;
        }
        let delta = [
            self.center[0] - other.center[0],
            self.center[1] - other.center[1],
        ];
        let distance = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        let depth = (self.radius + other.radius) - distance;
        if distance <= f32::EPSILON {
            return Some([depth, 0.0]);
        }
        Some([delta[0] / distance * depth, delta[1] / distance * depth])
    }
}

/// True when a box and a circle share interior area.
pub fn aabb_circle_overlaps(aabb: &Aabb2d, circle: &Circle2d) -> bool {
    if !aabb.is_valid() || !circle.radius.is_finite() || circle.radius <= 0.0 {
        return false;
    }
    let closest = closest_point(aabb, circle.center);
    let distance = distance_squared(closest, circle.center);
    distance < circle.radius * circle.radius
}

/// Smallest push that separates `circle` from `aabb`.
///
/// A circle whose centre sits inside the box is pushed out through the nearest
/// face, so a fast-moving object never gets stuck in the middle.
pub fn aabb_circle_mtv(aabb: &Aabb2d, circle: &Circle2d) -> Option<[f32; 2]> {
    if !aabb_circle_overlaps(aabb, circle) {
        return None;
    }
    let closest = closest_point(aabb, circle.center);
    let delta = [circle.center[0] - closest[0], circle.center[1] - closest[1]];
    let distance = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    if distance > f32::EPSILON {
        let depth = circle.radius - distance;
        return Some([delta[0] / distance * depth, delta[1] / distance * depth]);
    }

    // Centre inside the box: leave through the nearest face.
    let left = circle.center[0] - aabb.min[0];
    let right = aabb.max[0] - circle.center[0];
    let top = circle.center[1] - aabb.min[1];
    let bottom = aabb.max[1] - circle.center[1];
    let mut best = f32::MAX;
    let mut push = [0.0, 0.0];
    if left < best {
        best = left;
        push = [-(left + circle.radius), 0.0];
    }
    if right < best {
        best = right;
        push = [right + circle.radius, 0.0];
    }
    if top < best {
        best = top;
        push = [0.0, -(top + circle.radius)];
    }
    if bottom < best {
        push = [0.0, bottom + circle.radius];
    }
    Some(push)
}

fn closest_point(aabb: &Aabb2d, point: [f32; 2]) -> [f32; 2] {
    [
        point[0].clamp(aabb.min[0], aabb.max[0]),
        point[1].clamp(aabb.min[1], aabb.max[1]),
    ]
}

fn distance_squared(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_overlap_is_strict() {
        assert!(Circle2d::new([0.0, 0.0], 1.0).overlaps(&Circle2d::new([1.5, 0.0], 1.0)));
        assert!(!Circle2d::new([0.0, 0.0], 1.0).overlaps(&Circle2d::new([2.0, 0.0], 1.0)));
    }

    #[test]
    fn concentric_circles_push_along_x() {
        let push = Circle2d::new([0.0, 0.0], 1.0)
            .mtv(&Circle2d::new([0.0, 0.0], 1.0))
            .expect("concentric overlap");
        assert_eq!(push, [2.0, 0.0]);
    }

    #[test]
    fn circle_mtv_separates() {
        let a = Circle2d::new([0.0, 0.0], 2.0);
        let b = Circle2d::new([3.0, 0.0], 2.0);
        let push = a.mtv(&b).expect("overlapping");
        let moved = Circle2d::new([a.center[0] + push[0], a.center[1] + push[1]], a.radius);
        assert!(!moved.overlaps(&b));
    }

    #[test]
    fn box_and_circle_overlap_at_the_corner() {
        let aabb = Aabb2d::new([0.0, 0.0], [1.0, 1.0]);
        assert!(aabb_circle_overlaps(&aabb, &Circle2d::new([1.2, 1.2], 0.5)));
        assert!(!aabb_circle_overlaps(
            &aabb,
            &Circle2d::new([2.0, 2.0], 0.5)
        ));
    }

    #[test]
    fn box_and_circle_mtv_leaves_the_box() {
        let aabb = Aabb2d::new([0.0, 0.0], [2.0, 2.0]);
        let circle = Circle2d::new([1.0, 1.0], 0.5);
        let push = aabb_circle_mtv(&aabb, &circle).expect("centre inside");
        let moved = Circle2d::new(
            [circle.center[0] + push[0], circle.center[1] + push[1]],
            circle.radius,
        );
        assert!(!aabb_circle_overlaps(&aabb, &moved), "push {push:?}");
    }

    #[test]
    fn overlap_and_mtv_agree() {
        let aabb = Aabb2d::new([-1.0, -1.0], [1.0, 1.0]);
        for step in 0..40 {
            let x = -3.0 + step as f32 * 0.15;
            let circle = Circle2d::new([x, 0.4], 0.7);
            assert_eq!(
                aabb_circle_overlaps(&aabb, &circle),
                aabb_circle_mtv(&aabb, &circle).is_some(),
                "x={x}"
            );
        }
    }
}
