//! Deterministic grid coordinates, topologies, and zero-allocation solvers.

pub mod coords;
pub mod doors;
pub mod drop_shadow;
pub mod graph;
mod heap;
pub mod hex;
pub mod iso;
pub mod polyomino;
pub mod procgen;
pub mod search;

pub use coords::{GridCoord, SquareGrid, iso_extruded_pos, iso_sort_key, iso_z_layer};
pub use doors::{CardinalDir, EdgeSockets, build_door_graph, edge_matches};
pub use drop_shadow::{DropShadow, drop_shadow_for_height};
pub use graph::{FixedGraph, GraphEdge, Pulse, PulseRouter};
pub use hex::{HexCoord, HexGrid, HexOrientation};
pub use iso::{IsoGrid, IsoProjection, for_each_in_radius, for_each_in_square, iso_depth_key};
pub use polyomino::{OccupancyBoard, Polyomino};
pub use procgen::{
    BLOB47_COUNT, blob47_mask, blob47_tile_index, fbm_2d, hash_grid_2d, value_noise_2d,
};
pub(crate) use search::astar_path_mapped;
pub use search::{
    GridSearchScratch, NeighborEdge, astar_path, bfs_path, connected_components, flood_fill,
};
