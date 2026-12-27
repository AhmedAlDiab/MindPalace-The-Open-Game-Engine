//! Live parent resolution; bounded stack storage, no cache or entity-count cap.
use mp_core::{StableId, sin_cos_rad};
use mp_ecs::MpWorld;
use mp_schema::{MAX_PARENT_DEPTH, Parent, Transform};

/// Invalid live links fall back to the queried entity's local transform.
/// Despawning a parent therefore leaves children visible and independently usable.
pub fn world_transform(world: &MpWorld, id: StableId) -> Option<Transform> {
    let local = (*world.get::<&Transform>(id).ok()?).clone();
    if world.get::<&Parent>(id).is_err() {
        return Some(local);
    }
    let mut path = [StableId(0); MAX_PARENT_DEPTH + 1];
    path[0] = id;
    let mut len = 1;
    let mut cursor = id;
    while let Ok(parent) = world.get::<&Parent>(cursor) {
        let next = StableId(parent.entity);
        if len == path.len() || path[..len].contains(&next) {
            return None;
        }
        if world.entity(next).is_none() {
            return Some(local);
        }
        path[len] = next;
        len += 1;
        cursor = next;
    }
    let mut result = Transform::default();
    for ancestor in path[..len].iter().rev() {
        // A parent without Transform is an identity grouping node.
        if let Ok(transform) = world.get::<&Transform>(*ancestor) {
            let (s, c) = sin_cos_rad(result.rot);
            let x = transform.x * result.scale_x;
            let y = transform.y * result.scale_y;
            result.x += c * x - s * y;
            result.y += s * x + c * y;
            result.rot += transform.rot;
            result.scale_x *= transform.scale_x;
            result.scale_y *= transform.scale_y;
        }
    }
    Some(result)
}
