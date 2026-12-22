//! CPU workload for `mp bench --physics`. Stdout: bodies, frames, mean step ms.

use std::hint::black_box;
use std::num::NonZeroU64;
use std::time::Instant;

use mp_physics_2d::{
    BodyId, ColliderShape, Material2D, PhysicsConfig, PhysicsWorld2D, RigidBody2D,
};

const DT: f32 = 1.0 / 60.0;
const WARMUP_STEPS: usize = 60;

fn benchmark_world(bodies: usize) -> PhysicsWorld2D {
    let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
    let material = Material2D::default();
    // Count the floor in the total. Each circle has its own resting contact,
    // so even after warm-up the solver has work at every size.
    let floor = RigidBody2D::new_static(
        BodyId(0),
        ColliderShape::Box {
            half_extents: [256.0, 1.0],
        },
        material,
        [0.0, -1.0],
        0.0,
    )
    .expect("valid floor");
    world.add_body(floor).expect("floor fits");
    for i in 1..bodies {
        let x = (2 * i) as f32 - bodies as f32;
        let circle = RigidBody2D::new_dynamic(
            BodyId(0),
            ColliderShape::Circle { radius: 0.5 },
            material,
            [x, 0.5],
            0.0,
        )
        .expect("valid circle");
        world.add_body(circle).expect("circle fits");
    }
    world
}

fn main() -> Result<(), &'static str> {
    let frames = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<NonZeroU64>().ok())
        .ok_or("expected a positive frame count")?
        .get();
    for bodies in [50, 100, 200, 256] {
        let mut world = benchmark_world(bodies);
        for _ in 0..WARMUP_STEPS {
            world.step(DT);
        }
        let start = Instant::now();
        for _ in 0..frames {
            black_box(&mut world).step(DT);
        }
        let elapsed = start.elapsed();
        black_box(&world);
        let avg_step_ms = elapsed.as_secs_f64() * 1000.0 / frames as f64;
        println!("{bodies} {frames} {avg_step_ms}");
    }
    Ok(())
}
