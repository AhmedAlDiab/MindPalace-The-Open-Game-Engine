//! Portable hybrid 3D frame dispatch planner.
//!
//! Decides whether a hybrid frame draws a single object uniform or a
//! multi-object draw list so the logic can be unit-tested natively without
//! `wasm32-unknown-unknown` or a WebGPU device.

/// Dispatch decision for a single hybrid 3D frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HybridDispatchPlan {
    /// Draw only the single `object` uniform via `Renderer3D::draw_frame`.
    SingleObject,
    /// Draw `count` items from a multi-object `DrawList3D` via `Renderer3D::draw_list`.
    MultiObject(usize),
    /// A draw list was supplied, but it contains zero items (clear only).
    EmptyDrawList,
}

/// Choose the 3D draw path for a hybrid frame.
pub(crate) fn plan_hybrid_dispatch(draw_list_len: Option<usize>) -> HybridDispatchPlan {
    match draw_list_len {
        None => HybridDispatchPlan::SingleObject,
        Some(0) => HybridDispatchPlan::EmptyDrawList,
        Some(count) => HybridDispatchPlan::MultiObject(count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_single_object_when_no_draw_list_is_provided() {
        assert_eq!(plan_hybrid_dispatch(None), HybridDispatchPlan::SingleObject);
    }

    #[test]
    fn plans_empty_draw_list_when_count_is_zero() {
        assert_eq!(
            plan_hybrid_dispatch(Some(0)),
            HybridDispatchPlan::EmptyDrawList
        );
    }

    #[test]
    fn plans_multi_object_for_non_empty_draw_list() {
        assert_eq!(
            plan_hybrid_dispatch(Some(1)),
            HybridDispatchPlan::MultiObject(1)
        );
        assert_eq!(
            plan_hybrid_dispatch(Some(42)),
            HybridDispatchPlan::MultiObject(42)
        );
    }
}
