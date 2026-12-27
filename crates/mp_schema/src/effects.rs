//! Authored tween, transition and particle definitions.
//!
//! These are declarative only: the runtime decides when to start them. Keeping
//! the enums here means a scene never needs to know runtime type names.

use serde::{Deserialize, Serialize};

fn default_seconds() -> f32 {
    0.5
}

fn default_fps() -> f32 {
    12.0
}

fn default_lifetime() -> f32 {
    1.0
}

fn default_speed() -> [f32; 2] {
    [40.0, 120.0]
}

fn default_start_size() -> f32 {
    24.0
}

/// Property a [`TweenDef`] drives.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum TweenPropertyName {
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Position,
    Scale,
    Rotation,
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Color,
    Alpha,
}

/// Easing curve names, matching `mp_core::Easing`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum EasingName {
    #[default]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Linear,
    EaseInQuad,
    EaseOutQuad,
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    EaseInOutQuad,
    EaseOutCubic,
    EaseOutBack,
}

/// One tween.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TweenDef {
    /// Stable id of the target entity.
    pub entity: u64,
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub property: TweenPropertyName,
    #[serde(default)]
    /// From.
    pub from: [f32; 4],
    #[serde(default)]
    /// To.
    pub to: [f32; 4],
    #[serde(default = "default_seconds")]
    /// Seconds.
    pub seconds: f32,
    #[serde(default)]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub easing: EasingName,
}

/// Transition style names, matching `mp_runtime::transition::TransitionKind`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum TransitionKindName {
    #[default]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Fade,
    SlideLeft,
    SlideRight,
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    SlideUp,
    SlideDown,
}

/// One scene transition.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TransitionDef {
    #[serde(default)]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub kind: TransitionKindName,
    #[serde(default = "default_seconds")]
    /// Out seconds.
    pub out_seconds: f32,
    #[serde(default = "default_seconds")]
    /// In seconds.
    pub in_seconds: f32,
}

/// One particle emitter, attached to an entity's position.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EmitterDef {
    /// Entity.
    pub entity: u64,
    #[serde(default = "default_lifetime")]
    /// Lifetime.
    pub lifetime: f32,
    #[serde(default = "default_speed")]
    /// Speed.
    pub speed: [f32; 2],
    #[serde(default)]
    /// Gravity.
    pub gravity: [f32; 2],
    #[serde(default = "default_start_size")]
    /// Start size.
    pub start_size: f32,
    #[serde(default)]
    /// End size.
    pub end_size: f32,
    #[serde(default)]
    /// Start color.
    pub start_color: [f32; 4],
    #[serde(default)]
    /// End color.
    pub end_color: [f32; 4],
    /// Particles per second; `0.0` means bursts only.
    #[serde(default)]
    pub rate: f32,
    /// Burst size emitted once when the scene loads.
    #[serde(default)]
    pub burst: u16,
}

/// One atlas flipbook animation attached to an entity.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FlipbookDef {
    /// Stable id of the animated entity.
    pub entity: u64,
    /// `.atlas.json` reference (same form as `SpriteRenderer.atlas`).
    pub atlas: String,
    /// Atlas frame names in playback order.
    pub frames: Vec<String>,
    #[serde(default = "default_fps")]
    /// Frames per second.
    pub fps: f32,
    #[serde(default)]
    /// Whether looping is enabled.
    pub looping: bool,
    #[serde(default)]
    /// Z layer.
    pub z_layer: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tween_defaults_are_filled() {
        let tween: TweenDef =
            serde_json::from_str(r#"{"entity":1,"property":"position","to":[10,20,0,0]}"#).unwrap();
        assert_eq!(tween.seconds, 0.5);
        assert_eq!(tween.easing, EasingName::Linear);
    }

    #[test]
    fn emitter_defaults_are_filled() {
        let emitter: EmitterDef = serde_json::from_str(r#"{"entity":7}"#).unwrap();
        assert_eq!(emitter.lifetime, 1.0);
        assert_eq!(emitter.start_size, 24.0);
        assert_eq!(emitter.burst, 0);
    }

    #[test]
    fn flipbook_defaults_are_filled_and_unknown_fields_rejected() {
        let def: FlipbookDef =
            serde_json::from_str(r#"{"entity":3,"atlas":"fx.atlas.json","frames":["a","b"]}"#)
                .unwrap();
        assert_eq!(def.fps, 12.0);
        assert!(!def.looping);
        assert!(
            serde_json::from_str::<FlipbookDef>(
                r#"{"entity":3,"atlas":"a","frames":[],"bogus":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn transition_kind_parses() {
        let def: TransitionDef = serde_json::from_str(r#"{"kind":"slide_up"}"#).unwrap();
        assert_eq!(def.kind, TransitionKindName::SlideUp);
    }
}
