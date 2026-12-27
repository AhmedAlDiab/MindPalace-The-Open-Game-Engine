//! Release zero-allocation gate for M13.1 grid, search, graph, pulse, and polyomino hot paths.

use std::alloc::{GlobalAlloc, Layout, System};

use mp_runtime::prelude::*;

thread_local! {
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COUNTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn counting() -> bool {
    COUNTING.try_with(|flag| flag.get()).unwrap_or(false)
}

struct CountGuard;

impl Drop for CountGuard {
    fn drop(&mut self) {
        let _ = COUNTING.try_with(|flag| flag.set(false));
    }
}

fn begin() -> (CountGuard, usize) {
    let _ = COUNTING.try_with(|flag| flag.set(true));
    (
        CountGuard,
        ALLOCATIONS.try_with(std::cell::Cell::get).unwrap_or(0),
    )
}

fn end(guard: CountGuard) -> usize {
    drop(guard);
    ALLOCATIONS.try_with(std::cell::Cell::get).unwrap_or(0)
}

struct CountingAllocator;

// SAFETY: all operations delegate to System with unchanged layouts/pointers.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
        }
        // SAFETY: forwarded under the original allocation contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from a matching allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counting() {
            let _ = ALLOCATIONS.try_with(|n| n.set(n.get().wrapping_add(1)));
        }
        // SAFETY: forwarded under the original reallocation contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn grid_search_graph_pulse_and_polyomino_do_not_allocate() {
    let sq = SquareGrid::new(8, 8, [16.0, 16.0], [0.0, 0.0]);
    let mut scratch = GridSearchScratch::<64>::new();
    let mut path = [0usize; 64];
    let mut labels = [0u32; 64];

    let mut graph = FixedGraph::<16, 64>::new();
    for _ in 0..8 {
        graph.add_node().unwrap();
    }
    for i in 0..7 {
        graph.add_edge(i, i + 1, 1, 1).unwrap();
    }
    let mut order = [0usize; 16];
    let mut router = PulseRouter::<32>::new();

    let piece = Polyomino::<8>::from_cells(&[
        GridCoord::new(0, 0),
        GridCoord::new(1, 0),
        GridCoord::new(0, 1),
    ])
    .unwrap();
    let mut board = OccupancyBoard::<64>::new(8, 8).unwrap();
    let regions = [0u16; 64];
    let mut region_counts = [0u16; 4];

    let sockets = [Some(EdgeSockets::new(1, 1, 1, 1)); 9];
    let mut door_graph = FixedGraph::<16, 64>::new();

    // Warm once before measuring.
    let _ = bfs_path(&mut scratch, 0, 63, 64, |_, _| {}, &mut path);
    let _ = graph.topological_sort(&mut order);

    let (guard, before) = begin();
    for iter in 0..100u64 {
        let filled = flood_fill(
            &mut scratch,
            0,
            64,
            |n, emit| {
                for nb in sq
                    .neighbors4(sq.from_index(n).unwrap())
                    .into_iter()
                    .flatten()
                {
                    emit(sq.index(nb).unwrap());
                }
            },
            &mut path,
        );
        std::hint::black_box(filled);
        let comps = connected_components(
            &mut scratch,
            64,
            |n| n != 27,
            |n, emit| {
                for nb in sq
                    .neighbors4(sq.from_index(n).unwrap())
                    .into_iter()
                    .flatten()
                {
                    emit(sq.index(nb).unwrap());
                }
            },
            &mut labels,
        );
        std::hint::black_box(comps);
        let b = bfs_path(
            &mut scratch,
            0,
            63,
            64,
            |n, emit| {
                for nb in sq
                    .neighbors4(sq.from_index(n).unwrap())
                    .into_iter()
                    .flatten()
                {
                    emit(sq.index(nb).unwrap());
                }
            },
            &mut path,
        );
        let a = astar_path(
            &mut scratch,
            0,
            63,
            64,
            |n, emit| {
                for nb in sq
                    .neighbors4(sq.from_index(n).unwrap())
                    .into_iter()
                    .flatten()
                {
                    emit(NeighborEdge::new(sq.index(nb).unwrap(), 1));
                }
            },
            |n| SquareGrid::manhattan(sq.from_index(n).unwrap(), GridCoord::new(7, 7)),
            &mut path,
        );
        std::hint::black_box((b, a));
        std::hint::black_box(graph.has_cycle());
        std::hint::black_box(graph.topological_sort(&mut order));
        router.emit(0, iter, 1);
        router.advance_tick(iter, &graph, |p| (p.node < 2).then_some(p.payload));
        let rotated = piece.rotate_cw().flip_x();
        board.clear();
        let placed = board.place(&rotated, GridCoord::new(1, 1), 1);
        let conflict = board.star_conflicts(GridCoord::new(2, 2), true);
        let mask = board.piece_adjacency_mask(1);
        board.region_counts(&regions, &mut region_counts);
        std::hint::black_box((placed, conflict, mask, region_counts[0]));
        let edges = build_door_graph(3, 3, &sockets, |x, y| x == y, &mut door_graph);
        std::hint::black_box(edges);
    }
    let after = end(guard);
    assert_eq!(before, after, "M13.1 grid hot paths allocated on the heap");
}

#[test]
fn tilemap_emit_and_collision_do_not_allocate() {
    let scene: mp_schema::Scene = serde_json::from_str(
        r#"{
  "version": 1,
  "name": "tm-zero",
  "canvas": { "width": 160, "height": 120 },
  "root_entities": [{
    "id": 1,
    "components": {
      "Transform": { "x": 0, "y": 0 },
      "Tilemap": {
        "tile_size": [16, 16],
        "legend": { "W": { "color": [1, 0, 0, 1], "solid": true, "tag": 1 } },
        "rows": ["WWWW", "W..W", "WWWW"]
      }
    }
  }]
}"#,
    )
    .unwrap();
    let app = GameApp::from_scene(scene, 42).unwrap();
    let mut quads = Vec::with_capacity(64);
    let mut hits = Vec::with_capacity(32);
    let box_q = Aabb2d::new([8.0, 8.0], [40.0, 40.0]);
    let ray = Ray2d::new([24.0, 24.0], [1.0, 0.0], 100.0);

    // Warm once before measuring.
    app.quads_into(&mut quads);
    let _ = app.tilemap_query_aabb(StableId(1), box_q, true, &mut hits);

    let (guard, before) = begin();
    for _ in 0..100 {
        app.quads_into(&mut quads);
        hits.clear();
        std::hint::black_box(app.tilemap_is_solid(StableId(1), [8.0, 8.0]));
        std::hint::black_box(app.tilemap_query_aabb(StableId(1), box_q, true, &mut hits));
        std::hint::black_box(app.tilemap_raycast(StableId(1), ray, 100.0));
        std::hint::black_box(app.tilemap_resolve_aabb_move(
            StableId(1),
            Aabb2d::new([18.0, 18.0], [30.0, 30.0]),
            [4.0, -4.0],
        ));
    }
    let after = end(guard);
    assert_eq!(
        before, after,
        "M13.2 tilemap hot paths allocated on the heap"
    );
}
