//! Integration tests for M13.1 deterministic grids, graphs/DAGs, and polyominoes.

use mp_runtime::prelude::*;

#[test]
fn square_iso_and_hex_round_trips_and_guards() {
    let sq = SquareGrid::new(5, 4, [32.0, 24.0], [10.0, 20.0]);
    for row in 0..4 {
        for col in 0..5 {
            let c = GridCoord::new(col, row);
            assert_eq!(sq.pick_cell(sq.cell_center(c)), Some(c));
            assert_eq!(sq.from_index(sq.index(c).unwrap()), Some(c));
        }
    }
    assert_eq!(
        sq.neighbors4(GridCoord::new(0, 0)).iter().flatten().count(),
        2
    );
    assert_eq!(
        sq.neighbors8(GridCoord::new(2, 2)).iter().flatten().count(),
        8
    );
    assert_eq!(
        SquareGrid::manhattan(GridCoord::new(1, 2), GridCoord::new(4, 0)),
        5
    );
    assert_eq!(
        SquareGrid::chebyshev(GridCoord::new(1, 2), GridCoord::new(4, 0)),
        3
    );

    // Non-finite and non-positive guards.
    assert_eq!(sq.pick_cell([f32::NAN, 30.0]), None);
    assert_eq!(sq.pick_cell([f32::INFINITY, 30.0]), None);
    assert_eq!(
        SquareGrid::new(4, 4, [0.0, 16.0], [0.0, 0.0]).pick_cell([1.0, 1.0]),
        None
    );
    assert_eq!(
        SquareGrid::new(4, 4, [-16.0, 16.0], [0.0, 0.0]).pick_cell([1.0, 1.0]),
        None
    );

    let iso = IsoGrid::new(4, 4, [64.0, 32.0], [200.0, 40.0]);
    for row in 0..4 {
        for col in 0..4 {
            let c = GridCoord::new(col, row);
            assert_eq!(iso.pick_cell(iso.cell_center(c)), Some(c));
        }
    }
    assert_eq!(iso.pick_cell([f32::NAN, 40.0]), None);
    assert_eq!(
        IsoGrid::new(4, 4, [64.0, 0.0], [0.0, 0.0]).pick_cell([0.0, 0.0]),
        None
    );
    assert!(iso_z_layer(2, 3, 1.0, 0.1, 0.0) > iso_z_layer(2, 2, 1.0, 0.1, 0.0));
    assert_eq!(iso_extruded_pos([100.0, 200.0], 2.0, 16.0), [100.0, 168.0]);
    assert!(iso_sort_key(1, 2, 0) < iso_sort_key(1, 2, 1));

    for orientation in [HexOrientation::PointyTop, HexOrientation::FlatTop] {
        let hex = HexGrid::new(3, 24.0, [100.0, 100.0], orientation);
        let mut spiral = [HexCoord::new(0, 0); 37];
        assert_eq!(HexCoord::new(0, 0).spiral(3, &mut spiral), 37);
        for &h in &spiral {
            assert_eq!(hex.pixel_to_hex(hex.hex_to_pixel(h)), Some(h));
        }
        assert_eq!(hex.pixel_to_hex([f32::NEG_INFINITY, 0.0]), None);
        assert_eq!(
            HexGrid::new(2, 0.0, [0.0, 0.0], orientation).pixel_to_hex([0.0, 0.0]),
            None
        );
    }
    let mut ring = [HexCoord::new(0, 0); 12];
    assert_eq!(HexCoord::new(0, 0).ring(2, &mut ring), 12);
    assert!(ring.iter().all(|&h| h.distance(HexCoord::new(0, 0)) == 2));
}

#[test]
fn bfs_astar_flood_fill_and_components_are_deterministic() {
    // 5x3 grid with wall at (2,0) and (2,1).
    let sq = SquareGrid::new(5, 3, [1.0, 1.0], [0.0, 0.0]);
    let blocked = |idx: usize| matches!(sq.from_index(idx), Some(GridCoord { col: 2, row: 0 | 1 }));
    let mut scratch = GridSearchScratch::<32>::new();
    let mut path_bfs = [0usize; 32];
    let mut path_astar = [0usize; 32];
    let start = sq.index(GridCoord::new(0, 0)).unwrap();
    let goal = sq.index(GridCoord::new(4, 0)).unwrap();

    let bfs_len = bfs_path(
        &mut scratch,
        start,
        goal,
        15,
        |n, emit| {
            let c = sq.from_index(n).unwrap();
            for nb in sq.neighbors4(c).into_iter().flatten() {
                let ni = sq.index(nb).unwrap();
                if !blocked(ni) {
                    emit(ni);
                }
            }
        },
        &mut path_bfs,
    )
    .unwrap();
    let (astar_len, astar_cost) = astar_path(
        &mut scratch,
        start,
        goal,
        15,
        |n, emit| {
            let c = sq.from_index(n).unwrap();
            for nb in sq.neighbors4(c).into_iter().flatten() {
                let ni = sq.index(nb).unwrap();
                if !blocked(ni) {
                    emit(NeighborEdge::new(ni, 1));
                }
            }
        },
        |n| SquareGrid::manhattan(sq.from_index(n).unwrap(), sq.from_index(goal).unwrap()),
        &mut path_astar,
    )
    .unwrap();

    assert_eq!(bfs_len, astar_len);
    assert_eq!(astar_cost as usize, bfs_len - 1);
    assert_eq!(&path_bfs[..bfs_len], &path_astar[..astar_len]);

    // Split grid into 2 components by blocking full column 2.
    let mut labels = [0u32; 15];
    let comps = connected_components(
        &mut scratch,
        15,
        |n| sq.from_index(n).unwrap().col != 2,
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
    assert_eq!(comps, 2);
    assert_eq!(labels[0], 1);
    assert_eq!(labels[4], 2);
}

#[test]
fn dag_cycles_self_loops_and_pulse_router_determinism() {
    let mut dag = FixedGraph::<8, 16>::new();
    let (a, b, c, d) = (
        dag.add_node().unwrap(),
        dag.add_node().unwrap(),
        dag.add_node().unwrap(),
        dag.add_node().unwrap(),
    );
    dag.add_edge(a, b, 1, 1).unwrap();
    dag.add_edge(a, c, 1, 1).unwrap();
    dag.add_edge(b, d, 1, 2).unwrap();
    dag.add_edge(c, d, 1, 2).unwrap();
    assert!(!dag.has_cycle());
    let mut order = [0usize; 8];
    assert_eq!(dag.topological_sort(&mut order), Some(4));
    assert_eq!(&order[..4], &[a, b, c, d]);

    // Multi-node cycle.
    let mut cyc = FixedGraph::<4, 8>::new();
    let (n0, n1, n2) = (
        cyc.add_node().unwrap(),
        cyc.add_node().unwrap(),
        cyc.add_node().unwrap(),
    );
    cyc.add_edge(n0, n1, 1, 0).unwrap();
    cyc.add_edge(n1, n2, 1, 0).unwrap();
    cyc.add_edge(n2, n0, 1, 0).unwrap();
    assert!(cyc.has_cycle());
    assert_eq!(cyc.topological_sort(&mut order), None);

    // Self-loop.
    let mut self_loop = FixedGraph::<2, 2>::new();
    let s0 = self_loop.add_node().unwrap();
    self_loop.add_edge(s0, s0, 1, 0).unwrap();
    assert!(self_loop.has_cycle());
    assert_eq!(self_loop.topological_sort(&mut order), None);

    // Delayed pulse fan-out and deterministic same-tick order.
    let mut router = PulseRouter::<8>::new();
    assert!(router.emit(a as u16, 1, 10));
    assert!(router.emit(c as u16, 1, 30));
    assert!(router.emit(b as u16, 1, 20));
    assert!(router.emit(d as u16, 1, 40));

    let mut seen = [0u16; 8];
    let mut seen_len = 0usize;
    let delivered = router.advance_tick(1, &dag, |p| {
        seen[seen_len] = p.node;
        seen_len += 1;
        (p.node == a as u16).then_some(p.payload + 1)
    });
    assert_eq!(delivered, 4);
    assert_eq!(&seen[..4], &[0, 1, 2, 3]);
    assert_eq!(router.len(), 2); // propagated a->b and a->c at tick 2

    // Overflow drops safely and increments counter.
    let mut tiny = PulseRouter::<2>::new();
    assert!(tiny.emit(0, 1, 1));
    assert!(tiny.emit(1, 1, 2));
    assert!(!tiny.emit(2, 1, 3));
    assert_eq!(tiny.dropped_pulses(), 1);
}

#[test]
fn polyomino_canonicalization_star_conflicts_and_door_graph() {
    let raw = [
        GridCoord::new(5, 3),
        GridCoord::new(5, 2),
        GridCoord::new(6, 3),
        GridCoord::new(5, 3), // duplicate
    ];
    let l = Polyomino::<8>::from_cells(&raw).unwrap();
    assert_eq!(l.len(), 3);
    assert_eq!(
        l.cells(),
        &[
            GridCoord::new(0, 0),
            GridCoord::new(0, 1),
            GridCoord::new(1, 1)
        ]
    );
    assert_eq!(l.bounds(), (2, 2));
    assert_eq!(l.rotate_cw().rotate_cw().rotate_cw().rotate_cw(), l);
    assert_eq!(l.flip_x().flip_x(), l);

    let mut board = OccupancyBoard::<16>::new(4, 4).unwrap();
    assert!(!board.place(&l, GridCoord::new(0, 0), 0)); // id 0 forbidden
    assert!(board.place(&l, GridCoord::new(0, 0), 1));
    assert!(!board.can_place(&l, GridCoord::new(0, 0)));
    assert!(board.star_conflicts(GridCoord::new(2, 1), false));
    assert!(board.star_conflicts(GridCoord::new(2, 2), true));
    assert!(!board.star_conflicts(GridCoord::new(3, 3), true));
    assert_eq!(board.row_count(1), 2);
    assert_eq!(board.col_count(0), 2);

    let dot = Polyomino::<4>::from_cells(&[GridCoord::new(0, 0)]).unwrap();
    assert!(board.place(&dot, GridCoord::new(2, 1), 2));
    assert_eq!(board.piece_adjacency_mask(1), 1u64 << 1); // touches piece 2

    let mut regions = [0u16; 16];
    regions[1] = 1;
    regions[4] = 1;
    regions[5] = 2;
    let mut counts = [0u16; 3];
    board.region_counts(&regions, &mut counts);
    assert_eq!(counts[2], 1);

    // Door graph: 3 rooms in a row, room 0 <-> 1 <-> 2 via rotated sockets.
    let sockets = [
        Some(EdgeSockets::new(0, 1, 0, 0)),
        Some(EdgeSockets::new(1, 0, 1, 0).rotate_cw(1)), // E=1, W=1
        Some(EdgeSockets::new(0, 0, 0, 1)),
    ];
    let mut doors = FixedGraph::<4, 16>::new();
    let edges = build_door_graph(3, 1, &sockets, |a, b| a == 1 && b == 1, &mut doors);
    assert_eq!(edges, 4);
    let mut scratch = GridSearchScratch::<4>::new();
    let mut path = [0usize; 4];
    let len = bfs_path(
        &mut scratch,
        0,
        2,
        3,
        |n, emit| doors.for_each_edge(n, |e| emit(e.to as usize)),
        &mut path,
    )
    .unwrap();
    assert_eq!(&path[..len], &[0, 1, 2]);
}
