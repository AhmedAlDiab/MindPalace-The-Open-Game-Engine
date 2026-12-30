//! Zero-allocation canvas pointer hit-testing over visible scene entities.

use mp_core::StableId;
use mp_schema::{
    Collider2d, ColliderShape2d, ScreenSpace, ShapeKind, ShapeSdf, SpriteRenderer, Transform,
};

use crate::GameApp;

impl GameApp {
    /// Hit-test visible entities at logical canvas coordinates `(canvas_x, canvas_y)`.
    ///
    /// Writes matching [`StableId`]s into `out`, sorted front-to-back by `z_layer`
    /// descending (ties broken by [`StableId`] ascending). Performs zero heap allocations.
    pub fn hit_test_entities_into(
        &self,
        canvas_x: f32,
        canvas_y: f32,
        out: &mut [StableId],
    ) -> usize {
        if out.is_empty() || !canvas_x.is_finite() || !canvas_y.is_finite() {
            return 0;
        }
        let (cw, ch) = self.canvas_size();
        let canvas = [cw.max(1) as f32, ch.max(1) as f32];
        let world_pt = self
            .camera_rig()
            .screen_to_world_unshaken([canvas_x, canvas_y], canvas);
        let screen_pt = [canvas_x, canvas_y];

        let mut keys = [(0.0_f32, StableId(0)); 128];
        let mut count = 0usize;
        let cap = out.len().min(keys.len());

        for id in self.world().ids() {
            let Some(entity) = self.world().entity(id) else {
                continue;
            };
            let Ok(tr) = self.world().world().get::<&Transform>(entity) else {
                continue;
            };
            if !self.is_visible(id) || !tr.x.is_finite() || !tr.y.is_finite() {
                continue;
            }
            let is_screen = self.world().world().get::<&ScreenSpace>(entity).is_ok();
            let pt = if is_screen { screen_pt } else { world_pt };
            let sx = if tr.scale_x.is_finite() {
                tr.scale_x.abs()
            } else {
                continue;
            };
            let sy = if tr.scale_y.is_finite() {
                tr.scale_y.abs()
            } else {
                continue;
            };
            let Some(z_layer) = entity_hit_z(self, entity, pt, [tr.x, tr.y], [sx, sy]) else {
                continue;
            };
            insert_hit(&mut keys[..cap], &mut count, z_layer, id);
        }

        for (i, &(_, id)) in keys[..count].iter().enumerate() {
            out[i] = id;
        }
        count
    }
}

fn entity_hit_z(
    app: &GameApp,
    entity: mp_ecs::Entity,
    pt: [f32; 2],
    pos: [f32; 2],
    scale: [f32; 2],
) -> Option<f32> {
    let dx = pt[0] - pos[0];
    let dy = pt[1] - pos[1];
    let ecs = app.world().world();

    if let Ok(shape) = ecs.get::<&ShapeSdf>(entity) {
        let hw = shape.size[0].abs() * scale[0] * 0.5;
        let hh = shape.size[1].abs() * scale[1] * 0.5;
        let hit = match shape.shape {
            ShapeKind::Circle => {
                let r = hw.min(hh);
                r > 0.0 && dx * dx + dy * dy <= r * r
            }
            ShapeKind::Ellipse => {
                hw > 0.0 && hh > 0.0 && (dx * dx) / (hw * hw) + (dy * dy) / (hh * hh) <= 1.0
            }
            ShapeKind::RoundedRect | ShapeKind::Hexagon => dx.abs() <= hw && dy.abs() <= hh,
        };
        if hit {
            return Some(if shape.z_layer.is_finite() {
                shape.z_layer
            } else {
                0.0
            });
        }
    }

    if let Ok(sprite) = ecs.get::<&SpriteRenderer>(entity) {
        let (w, h): (f32, f32) = app
            .atlases
            .get(&sprite.atlas)
            .and_then(|atlas| atlas.meta.frames.get(&sprite.frame))
            .map_or((32.0, 32.0), |f| (f.w as f32, f.h as f32));
        let hw = w.abs() * scale[0] * 0.5;
        let hh = h.abs() * scale[1] * 0.5;
        if dx.abs() <= hw && dy.abs() <= hh {
            return Some(if sprite.z_layer.is_finite() {
                sprite.z_layer
            } else {
                0.0
            });
        }
    }

    if let Ok(col) = ecs.get::<&Collider2d>(entity) {
        let hit = match col.shape {
            ColliderShape2d::Circle { radius } => {
                let r = radius.abs() * scale[0].max(scale[1]);
                r > 0.0 && dx * dx + dy * dy <= r * r
            }
            ColliderShape2d::Aabb { half_extents } => {
                let hw = half_extents[0].abs() * scale[0];
                let hh = half_extents[1].abs() * scale[1];
                dx.abs() <= hw && dy.abs() <= hh
            }
        };
        if hit {
            return Some(0.0);
        }
    }

    None
}

fn insert_hit(out: &mut [(f32, StableId)], count: &mut usize, z: f32, id: StableId) {
    let mut pos = (*count).min(out.len());
    while pos > 0 && is_in_front(z, id, out[pos - 1].0, out[pos - 1].1) {
        if pos < out.len() {
            out[pos] = out[pos - 1];
        }
        pos -= 1;
    }
    if pos < out.len() {
        out[pos] = (z, id);
        if *count < out.len() {
            *count += 1;
        }
    }
}

fn is_in_front(z_a: f32, id_a: StableId, z_b: f32, id_b: StableId) -> bool {
    z_a > z_b || (z_a == z_b && id_a < id_b)
}

#[cfg(test)]
#[path = "hit_test_tests.rs"]
mod tests;
