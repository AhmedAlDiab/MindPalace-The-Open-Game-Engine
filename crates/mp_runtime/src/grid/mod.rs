//! Deterministic grid coordinates, topologies, and zero-allocation solvers.

pub mod coords;
pub mod doors;
pub mod graph;
mod heap;
pub mod hex;
pub mod polyomino;
pub mod search;

pub use coords::{GridCoord, IsoGrid, SquareGrid, iso_extruded_pos, iso_sort_key, iso_z_layer};
pub use doors::{CardinalDir, EdgeSockets, build_door_graph, edge_matches};
pub use graph::{FixedGraph, GraphEdge, Pulse, PulseRouter};
pub use hex::{HexCoord, HexGrid, HexOrientation};
pub use polyomino::{OccupancyBoard, Polyomino};
pub(crate) use search::astar_path_mapped;
pub use search::{
    GridSearchScratch, NeighborEdge, astar_path, bfs_path, connected_components, flood_fill,
};
