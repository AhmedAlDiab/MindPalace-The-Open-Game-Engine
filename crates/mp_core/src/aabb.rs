//! Axis-aligned bounding boxes with a minimum translation vector.
//!
//! Overlap is strict: two boxes that only touch along an edge do not overlap.
//! That rule keeps collision responses stable when sprites sit on a floor.

/// An axis-aligned box in canvas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aabb2d {
    /// Minimum.
    pub min: [f32; 2],
    /// Maximum.
    pub max: [f32; 2],
}

impl Aabb2d {
    /// Create a new instance.
    pub fn new(min: [f32; 2], max: [f32; 2]) -> Self {
        Self { min, max }
    }

    /// Box from a centre and a half extent.
    pub fn from_center_half(center: [f32; 2], half: [f32; 2]) -> Self {
        Self {
            min: [center[0] - half[0], center[1] - half[1]],
            max: [center[0] + half[0], center[1] + half[1]],
        }
    }

    /// Center.
    pub fn center(&self) -> [f32; 2] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
        ]
    }

    /// Half.
    pub fn half(&self) -> [f32; 2] {
        [
            (self.max[0] - self.min[0]) * 0.5,
            (self.max[1] - self.min[1]) * 0.5,
        ]
    }

    /// Returns `true` when all corners are finite and `min <= max` per axis.
    pub fn is_valid(&self) -> bool {
        self.min[0].is_finite()
            && self.min[1].is_finite()
            && self.max[0].is_finite()
            && self.max[1].is_finite()
            && self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
    }

    /// Contains point.
    pub fn contains_point(&self, point: [f32; 2]) -> bool {
        self.is_valid()
            && point[0] >= self.min[0]
            && point[0] <= self.max[0]
            && point[1] >= self.min[1]
            && point[1] <= self.max[1]
    }

    /// True when the boxes share interior area (strict touching-edge rule).
    ///
    /// Note: unlike [`crate::Aabb3::intersects`], which is inclusive on touching
    /// faces/edges, two 2D boxes that only touch along an edge return `false`.
    pub fn overlaps(&self, other: &Aabb2d) -> bool {
        self.is_valid()
            && other.is_valid()
            && self.min[0] < other.max[0]
            && self.max[0] > other.min[0]
            && self.min[1] < other.max[1]
            && self.max[1] > other.min[1]
    }

    /// Smallest push that separates `self` from `other`.
    ///
    /// The axis with the smaller overlap wins; an exact tie pushes along `x`.
    pub fn mtv(&self, other: &Aabb2d) -> Option<[f32; 2]> {
        if !self.overlaps(other) {
            return None;
        }
        let delta = [
            self.center()[0] - other.center()[0],
            self.center()[1] - other.center()[1],
        ];
        let overlap = [
            (self.half()[0] + other.half()[0]) - delta[0].abs(),
            (self.half()[1] + other.half()[1]) - delta[1].abs(),
        ];
        if overlap[0] <= overlap[1] {
            Some([
                if delta[0] < 0.0 {
                    -overlap[0]
                } else {
                    overlap[0]
                },
                0.0,
            ])
        } else {
            Some([
                0.0,
                if delta[1] < 0.0 {
                    -overlap[1]
                } else {
                    overlap[1]
                },
            ])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(center: [f32; 2]) -> Aabb2d {
        Aabb2d::from_center_half(center, [1.0, 1.0])
    }

    #[test]
    fn overlap_is_strict_on_edges() {
        assert!(unit([0.0, 0.0]).overlaps(&unit([1.5, 0.0])));
        assert!(!unit([0.0, 0.0]).overlaps(&unit([2.0, 0.0])));
        assert!(!unit([0.0, 0.0]).overlaps(&unit([0.0, 3.0])));
    }

    #[test]
    fn mtv_pushes_along_the_smaller_axis() {
        let a = Aabb2d::from_center_half([0.0, 0.0], [2.0, 2.0]);
        let b = Aabb2d::from_center_half([3.0, 0.0], [2.0, 2.0]);
        // `a` sits to the left of `b`, so it is pushed further left.
        let push = a.mtv(&b).expect("overlapping");
        assert_eq!(push, [-1.0, 0.0]);
        let moved =
            Aabb2d::from_center_half([a.center()[0] + push[0], a.center()[1] + push[1]], a.half());
        assert!(!moved.overlaps(&b));
    }

    #[test]
    fn mtv_is_none_when_separated() {
        assert_eq!(unit([0.0, 0.0]).mtv(&unit([5.0, 0.0])), None);
    }

    #[test]
    fn centre_half_round_trips() {
        let boxed = Aabb2d::from_center_half([10.0, 20.0], [2.0, 3.0]);
        assert_eq!(boxed.center(), [10.0, 20.0]);
        assert_eq!(boxed.half(), [2.0, 3.0]);
        assert!(boxed.contains_point([10.0, 20.0]));
        assert!(!boxed.contains_point([10.0, 24.0]));
    }
}
