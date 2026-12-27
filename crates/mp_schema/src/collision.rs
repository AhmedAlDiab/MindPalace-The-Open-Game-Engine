//! 2D collision components shared by the scene schema and the runtime.
//!
//! A collider is plain data: `mp_schema` owns the type so a scene can carry
//! one, and `mp_runtime` inserts it as a hecs component. Nothing here depends
//! on the renderer or the platform.

use serde::{Deserialize, Serialize};

fn default_layer() -> u32 {
    1
}

fn default_mask() -> u32 {
    u32::MAX
}

/// Shape of a [`Collider2d`], in local pixels.
///
/// The runtime keeps every broadphase bound axis-aligned, so a rotated `Aabb`
/// is treated as its enclosing axis-aligned box.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub enum ColliderShape2d {
    /// Box described by half extents, so `[8.0, 8.0]` is 16x16 pixels.
    Aabb {
        /// Half extents.
        half_extents: [f32; 2],
    },
    /// Circle of this radius in pixels.
    Circle {
        /// Radius.
        radius: f32,
    },
}

impl Default for ColliderShape2d {
    fn default() -> Self {
        Self::Aabb {
            half_extents: [8.0, 8.0],
        }
    }
}

/// A 2D collider attached to an entity.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Collider2d {
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub shape: ColliderShape2d,
    /// Local offset from the entity origin, before the transform scale.
    #[serde(default)]
    pub offset: [f32; 2],
    /// Layer bit of this collider (default `1`).
    #[serde(default = "default_layer")]
    pub layer: u32,
    /// Layers this collider interacts with (default every layer).
    #[serde(default = "default_mask")]
    pub mask: u32,
    /// Overlap reported without a physical response.
    #[serde(default)]
    pub is_trigger: bool,
}

impl Default for Collider2d {
    fn default() -> Self {
        Self::new(ColliderShape2d::default())
    }
}

impl Collider2d {
    /// A collider on the default layer that interacts with everything.
    pub fn new(shape: ColliderShape2d) -> Self {
        Self {
            shape,
            offset: [0.0, 0.0],
            layer: default_layer(),
            mask: default_mask(),
            is_trigger: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_documented_values() {
        let collider: Collider2d = serde_json::from_str(r#"{"shape":{"Circle":{"radius":4.0}}}"#)
            .expect("a bare shape is enough");
        assert_eq!(collider.offset, [0.0, 0.0]);
        assert_eq!(collider.layer, 1);
        assert_eq!(collider.mask, u32::MAX);
        assert!(!collider.is_trigger);
    }

    #[test]
    fn an_unknown_field_is_rejected() {
        let parsed = serde_json::from_str::<Collider2d>(
            r#"{"shape":{"Circle":{"radius":4.0}},"radius":2.0}"#,
        );
        assert!(parsed.is_err());
    }

    #[test]
    fn rust_default_matches_serde_wire_defaults() {
        let from_json: Collider2d =
            serde_json::from_str(r#"{"shape":{"Aabb":{"half_extents":[8.0,8.0]}}}"#).unwrap();
        assert_eq!(Collider2d::default(), from_json);
        assert_eq!(Collider2d::default().layer, 1);
        assert_eq!(Collider2d::default().mask, u32::MAX);
    }
}
