//! Regression tests for `X1` (indexed min-heap A* under dense relaxations)
//! and `X6` (`PulseRouter` 0-delay cycle termination without starving future ticks).

use mp_runtime::grid::{FixedGraph, GridSearchScratch, NeighborEdge, PulseRouter, astar_path};

#[test]
fn astar_finds_optimal_path_under_heavy_cost_relaxations() {
    // Complete-ish directed weighted graph of 16 nodes with decreasing shortcuts:
    // raw duplicate-push heaps overflow N=16 here and falsely return None.
    let mut adj: Vec<Vec<NeighborEdge>> = vec![Vec::new(); 16];
    for (i, edges) in adj.iter_mut().enumerate() {
        for j in (i + 1)..16 {
            let cost = 100 - (j - i) as u32 * 5 + (i as u32);
            edges.push(NeighborEdge::new(j, cost.max(1)));
        }
    }
    // Optimal shortcut chain: 0 -> 1 -> 2 -> ... -> 15 via direct vs cheaper 2-step.
    adj[0].push(NeighborEdge::new(14, 1));
    adj[14].push(NeighborEdge::new(15, 1));

    let mut scratch = GridSearchScratch::<16>::new();
    let mut path = [0usize; 16];
    let (len, cost) = astar_path(
        &mut scratch,
        0,
        15,
        16,
        |node, emit| {
            for &e in &adj[node] {
                emit(e);
            }
        },
        |_| 0,
        &mut path,
    )
    .expect("optimal path must not be dropped by heap overflow");
    assert_eq!(cost, 2);
    assert_eq!(&path[..len], &[0, 14, 15]);

    // Ensure repeated calls & generation wraparound leave no stale heap positions.
    let (len2, cost2) = astar_path(
        &mut scratch,
        0,
        15,
        16,
        |node, emit| {
            for &e in &adj[node] {
                emit(e);
            }
        },
        |_| 0,
        &mut path,
    )
    .expect("second A* run");
    assert_eq!((len2, cost2), (len, cost));
}

#[test]
fn pulse_router_terminates_zero_delay_cycle_and_preserves_future_pulses() {
    let mut graph = FixedGraph::<4, 8>::new();
    let n0 = graph.add_node().unwrap();
    let n1 = graph.add_node().unwrap();
    let n2 = graph.add_node().unwrap();
    graph.add_edge(n0, n1, 1, 0).unwrap();
    graph.add_edge(n1, n0, 1, 0).unwrap();

    let mut router = PulseRouter::<8>::new();
    assert!(router.emit(n0 as u16, 0, 1));
    assert!(router.emit(n2 as u16, 5, 99));

    let delivered_t0 = router.advance_tick(0, &graph, |p| Some(p.payload + 1));
    assert_eq!(delivered_t0, 8, "should cap deliveries at MAX_PULSES");
    assert!(
        router.dropped_pulses() > 0,
        "stuck 0-delay cycle pulses must be drained and counted"
    );

    for t in 1..5 {
        let count = router.advance_tick(t, &graph, |p| Some(p.payload));
        assert_eq!(count, 0, "0-delay cycle must not recur on tick {t}");
    }

    let mut saw_future = None;
    let delivered_t5 = router.advance_tick(5, &graph, |p| {
        saw_future = Some((p.node, p.payload));
        None
    });
    assert_eq!(delivered_t5, 1);
    assert_eq!(saw_future, Some((n2 as u16, 99)));
}
