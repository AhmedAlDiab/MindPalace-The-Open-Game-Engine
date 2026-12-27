//! Cardinal edge-matching sockets and deterministic door-graph topology builder.

use super::graph::FixedGraph;

/// Cardinal edge direction for edge-matching tiles and door graphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CardinalDir {
    /// North variant.
    North,
    /// East variant.
    East,
    /// South variant.
    South,
    /// West variant.
    West,
}

impl CardinalDir {
    /// All constant.
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    /// Opposite.
    pub const fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::East => Self::West,
            Self::South => Self::North,
            Self::West => Self::East,
        }
    }

    /// Delta.
    pub const fn delta(self) -> (i32, i32) {
        match self {
            Self::North => (0, -1),
            Self::East => (1, 0),
            Self::South => (0, 1),
            Self::West => (-1, 0),
        }
    }
}

/// Four directional edge sockets for a square tile or room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct EdgeSockets {
    /// North.
    pub north: u16,
    /// East.
    pub east: u16,
    /// South.
    pub south: u16,
    /// West.
    pub west: u16,
}

impl EdgeSockets {
    /// Create a new instance.
    pub const fn new(north: u16, east: u16, south: u16, west: u16) -> Self {
        Self {
            north,
            east,
            south,
            west,
        }
    }

    /// Socket.
    pub const fn socket(self, dir: CardinalDir) -> u16 {
        match dir {
            CardinalDir::North => self.north,
            CardinalDir::East => self.east,
            CardinalDir::South => self.south,
            CardinalDir::West => self.west,
        }
    }

    /// Rotate cw.
    pub const fn rotate_cw(self, turns: u8) -> Self {
        match turns % 4 {
            0 => self,
            1 => Self::new(self.west, self.north, self.east, self.south),
            2 => Self::new(self.south, self.west, self.north, self.east),
            _ => Self::new(self.east, self.south, self.west, self.north),
        }
    }
}

/// Check whether side `dir` of tile `a` matches the opposite side of tile `b`.
pub fn edge_matches(
    a: EdgeSockets,
    dir: CardinalDir,
    b: EdgeSockets,
    mut match_fn: impl FnMut(u16, u16) -> bool,
) -> bool {
    match_fn(a.socket(dir), b.socket(dir.opposite()))
}

/// Populate `graph` with directed doorway edges between adjacent matching tiles.
/// Returns the number of edges added.
pub fn build_door_graph<const MN: usize, const ME: usize>(
    width: usize,
    height: usize,
    sockets: &[Option<EdgeSockets>],
    mut match_fn: impl FnMut(u16, u16) -> bool,
    graph: &mut FixedGraph<MN, ME>,
) -> usize {
    graph.clear();
    let total = width.saturating_mul(height).min(sockets.len()).min(MN);
    for _ in 0..total {
        let _ = graph.add_node();
    }
    let mut edges_added = 0usize;
    for row in 0..height {
        for col in 0..width {
            let idx = row * width + col;
            if idx >= total {
                continue;
            }
            let Some(tile_a) = sockets[idx] else {
                continue;
            };
            for dir in CardinalDir::ALL {
                let (dc, dr) = dir.delta();
                let (nc, nr) = (col as i32 + dc, row as i32 + dr);
                if nc < 0 || nr < 0 || nc as usize >= width || nr as usize >= height {
                    continue;
                }
                let nidx = nr as usize * width + nc as usize;
                if nidx >= total {
                    continue;
                }
                if let Some(tile_b) = sockets[nidx]
                    && edge_matches(tile_a, dir, tile_b, &mut match_fn)
                    && graph.add_edge(idx, nidx, 1, 0).is_some()
                {
                    edges_added += 1;
                }
            }
        }
    }
    edges_added
}
