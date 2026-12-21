//! Deterministic, zero-allocation 2D computational geometry helpers.

pub mod ccd;
pub mod polygon;
pub mod spline;
pub mod triangulate;

pub use ccd::{CircleSweepHit, sweep_circle_aabb, sweep_circle_circle, sweep_circle_segment};
pub use polygon::{
    SegmentHit, clip_polygon_sutherland_hodgman, density_weighted_centroid, point_in_polygon,
    polygon_centroid, polygons_overlap, rect_polygon_overlaps, segment_intersection, signed_area,
    slice_polygon_halfplane,
};
pub use spline::{ArcLengthTable, catmull_rom_eval, cubic_bezier_eval};
pub use triangulate::triangulate_ear_clip;
