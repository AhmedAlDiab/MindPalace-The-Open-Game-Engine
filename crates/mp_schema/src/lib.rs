//! Declarative scene format (v1).
//!
//! Scenes are strict JSON: every struct uses `deny_unknown_fields`, so a typo
//! in a component or field is an error rather than silently ignored data. The
//! same types are deserialised by `mp sim`/`mp snap` and serialised back out by
//! `mp sim --dump-state`, which keeps round trips honest.
//!
//! Primary types: [`Scene`], [`EntityDef`], [`Components`], [`Transform`],
//! [`WidgetDef`], and [`validate_scene`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

use serde::{Deserialize, Serialize};

pub mod assets;
pub mod collision;
pub mod custom;
pub use custom::{CustomData, MAX_CUSTOM_DEPTH, MAX_CUSTOM_KEY_BYTES, MAX_CUSTOM_KEYS};
pub mod effects;
mod hierarchy;
pub use hierarchy::{MAX_PARENT_DEPTH, Parent, assign_ids, validate_hierarchy};
pub mod hybrid_3d;
pub use hybrid_3d::{Camera3DComponent, Mesh3D, Primitive3D};
pub mod material;
pub use material::{MAX_MATERIAL_SHADER_BYTES, Material2d};
pub mod prefabs;
pub use prefabs::{
    InstanceTable, PrefabDef, expand_prefab_instances, expand_prefab_instances_with_paths,
    validate_prefabs,
};
pub mod scene3d;
pub use scene3d::{MAX_LOCAL_LIGHTS_3D, PointLight3dDef, SpotLight3dDef};
pub mod tilemap;
pub use tilemap::{MAX_TILEMAP_CELLS, MAX_TILEMAP_DIM, TileDef, Tilemap};
pub mod validate;
pub mod widgets;

/// Largest handle in the contiguous safe integer range of a double-based VM (`2^53 - 1`).
pub const MAX_EXACT_SCRIPT_ID: u64 = (1_u64 << 53) - 1;
/// Maximum number of flipbooks allowed per scene.
pub const MAX_FLIPBOOKS: usize = 32;
pub use collision::{Collider2d, ColliderShape2d};
pub use effects::{
    EasingName, EmitterDef, FlipbookDef, TransitionDef, TransitionKindName, TweenDef,
    TweenPropertyName,
};
pub use validate::{
    MAX_ERRORS, ValidationError, ValidationReport, validate_scene, validate_scene_with_warnings,
};
pub use widgets::{
    BadgeDef, ButtonDef, GridLayoutDef, MAX_UI_LABEL_BYTES, MAX_UI_NAMED_NODES, MAX_UI_NODES,
    MAX_UI_TEXTS, MAX_UI_WIDGETS, MAX_WIDGET_NAME_BYTES, ModalDef, ProgressBarDef, RadialDialDef,
    ScrollDef, SliderDef, StackDef, StackDirection, TextDef, ToggleDef, UiDoc, UiThemeDef,
    WidgetDef,
};

/// URL embedded in every scene and snapshot for editor/agent tooling.
pub const SCENE_SCHEMA_URL: &str = "https://mindpalace.dev/schemas/v1/scene.json";
/// Snapshot schema url constant.
pub const SNAPSHOT_SCHEMA_URL: &str = "https://mindpalace.dev/schemas/v1/snapshot.json";
/// Scene version constant.
pub const SCENE_VERSION: u32 = 1;

/// Inclusive camera zoom bounds shared with the runtime camera rig.
pub const MIN_ZOOM: f32 = 0.01;
/// Maximum reasonable zoom constant.
pub const MAX_REASONABLE_ZOOM: f32 = 1024.0;

fn default_one() -> f32 {
    1.0
}

fn is_f32_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_zero_pair(value: &[f32; 2]) -> bool {
    value[0] == 0.0 && value[1] == 0.0
}

fn default_white() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_background() -> [f32; 4] {
    [0.03, 0.03, 0.05, 1.0]
}

/// Root of a `.scene.json` file.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Format version. M1 understands only `1`.
    #[serde(default = "Scene::default_version")]
    pub version: u32,
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub name: String,
    /// Built-in deterministic motion, useful for smoke tests and demos.
    #[serde(default)]
    pub demo_motion: bool,
    /// Canvas.
    pub canvas: Canvas,
    #[serde(default)]
    /// Root entities.
    pub root_entities: Vec<EntityDef>,
    /// Authored screen tree, drawn and driven by the runtime.
    #[serde(default)]
    pub ui: Option<UiDoc>,
    /// Tweens started when the scene loads.
    #[serde(default)]
    pub tweens: Vec<TweenDef>,
    /// Scene fade or slide transitions.
    #[serde(default)]
    pub transitions: Vec<TransitionDef>,
    /// Particle emitters attached to entities.
    #[serde(default)]
    pub particle_emitters: Vec<EmitterDef>,
    /// Atlas flipbook animations attached to entities. Omitted from
    /// serialised scenes when empty (Invariant #6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flipbooks: Vec<FlipbookDef>,
    /// Reusable entity templates referenced by [`Scene::instances`].
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub prefabs: std::collections::BTreeMap<String, PrefabDef>,
    /// Compact tabular prefab instances expanded deterministically on load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<InstanceTable>,
}

impl Scene {
    fn default_version() -> u32 {
        SCENE_VERSION
    }
}

/// Logical canvas size in pixels. Rendering stretches this to the target
/// surface; a phone-sized canvas keeps authored coordinates meaningful.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// sRGB background colour.
    #[serde(default = "default_background")]
    pub background: [f32; 4],
}

/// One authored entity.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EntityDef {
    /// Optional stable id. Missing ids are assigned deterministically in array
    /// order, skipping any explicitly used ids.
    #[serde(default)]
    pub id: Option<u64>,
    /// Human/debug name. Also used by snapshot output.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub components: Components,
}

/// Draws this entity in logical canvas space, bypassing the camera and shake.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ScreenSpace {}

/// Visibility flag component. Defaults to `true` when omitted.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
pub struct Visible(pub bool);

impl Default for Visible {
    fn default() -> Self {
        Self(true)
    }
}

/// The registered component set for scene v1.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Components {
    #[serde(rename = "Parent", default, skip_serializing_if = "Option::is_none")]
    /// Parent.
    pub parent: Option<Parent>,
    #[serde(rename = "Transform", default, skip_serializing_if = "Option::is_none")]
    /// Transform.
    pub transform: Option<Transform>,
    #[serde(rename = "Camera2D", default, skip_serializing_if = "Option::is_none")]
    /// Camera 2d.
    pub camera_2d: Option<Camera2D>,
    #[serde(rename = "ShapeSdf", default, skip_serializing_if = "Option::is_none")]
    /// Shape SDF.
    pub shape_sdf: Option<ShapeSdf>,
    #[serde(
        rename = "SpriteRenderer",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    /// Sprite renderer.
    pub sprite_renderer: Option<SpriteRenderer>,
    /// Optional sprite blend/sort extensions (`additive`, `depth_hint`).
    #[serde(
        rename = "SpriteOptions",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub sprite_options: Option<SpriteOptions>,
    #[serde(rename = "NineSlice", default, skip_serializing_if = "Option::is_none")]
    /// Nine slice.
    pub nine_slice: Option<NineSlice>,
    #[serde(rename = "TextMsdf", default, skip_serializing_if = "Option::is_none")]
    /// Text MSDF.
    pub text_msdf: Option<TextMsdf>,
    #[serde(
        rename = "ScreenSpace",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    /// Screen space.
    pub screen_space: Option<ScreenSpace>,
    #[serde(
        rename = "Collider2d",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    /// Collider.
    pub collider: Option<Collider2d>,
    #[serde(rename = "Tilemap", default, skip_serializing_if = "Option::is_none")]
    /// Tilemap.
    pub tilemap: Option<Tilemap>,
    #[serde(
        rename = "Material2d",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    /// Material 2d.
    pub material_2d: Option<Material2d>,
    #[serde(rename = "Visible", default, skip_serializing_if = "Option::is_none")]
    /// Visibility flag.
    pub visible: Option<Visible>,
    #[serde(rename = "Mesh3D", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    /// Optional 3D mesh component for hybrid 2D+3D scenes.
    pub mesh_3d: Option<Mesh3D>,
    #[serde(rename = "Camera3D", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    /// Optional 3D camera component for hybrid 2D+3D scenes.
    pub camera_3d: Option<Camera3DComponent>,
    #[serde(rename = "Custom", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    /// Optional bounded extensible JSON property bag for game-specific data.
    pub custom: Option<CustomData>,
}

/// 2D transform in canvas pixels, counter-clockwise rotation in radians.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Transform {
    #[serde(default)]
    /// X component.
    pub x: f32,
    #[serde(default)]
    /// Y component.
    pub y: f32,
    #[serde(default)]
    /// Rotation.
    pub rot: f32,
    #[serde(default = "default_one")]
    /// Scale X.
    pub scale_x: f32,
    #[serde(default = "default_one")]
    /// Scale Y.
    pub scale_y: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            rot: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
        }
    }
}

/// Optional camera. `x`/`y` are the world point shown at screen centre.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Camera2D {
    #[serde(default)]
    /// X component.
    pub x: f32,
    #[serde(default)]
    /// Y component.
    pub y: f32,
    #[serde(default = "default_one")]
    /// Zoom.
    pub zoom: f32,
    /// Snap rendered camera position to integer pixels when `true`.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub pixel_perfect: bool,
}

impl Camera2D {
    /// Centered on.
    pub fn centered_on(width: u32, height: u32) -> Self {
        Self {
            x: width as f32 * 0.5,
            y: height as f32 * 0.5,
            zoom: 1.0,
            pixel_perfect: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
/// Shape kind enumeration.
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum ShapeKind {
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    #[serde(alias = "rect")]
    RoundedRect,
    Circle,
    Ellipse,
    Hexagon,
}

#[cfg(feature = "schema-gen")]
impl schemars::JsonSchema for ShapeKind {
    fn schema_name() -> String {
        "ShapeKind".to_owned()
    }

    fn json_schema(_gen: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        let mut obj = schemars::schema::SchemaObject {
            instance_type: Some(schemars::schema::InstanceType::String.into()),
            ..Default::default()
        };
        obj.enum_values = Some(vec![
            serde_json::Value::String("rounded_rect".to_owned()),
            serde_json::Value::String("circle".to_owned()),
        ]);
        schemars::schema::Schema::Object(obj)
    }
}

/// A signed-distance-field shape drawn by the `mp_render` SDF pass.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ShapeSdf {
    /// Draw-order layer; larger values draw later.
    #[serde(default, skip_serializing_if = "is_f32_zero")]
    pub z_layer: f32,
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub shape: ShapeKind,
    /// Width and height in canvas pixels.
    pub size: [f32; 2],
    /// Corner radius in pixels. Circles use `min(size) / 2` regardless.
    #[serde(default)]
    pub corner_radius: f32,
    /// sRGB fill colour.
    #[serde(default = "default_white")]
    pub fill: [f32; 4],
    /// sRGB border colour.
    #[serde(default = "default_white")]
    pub border: [f32; 4],
    /// Border thickness in pixels. `0` disables the border.
    #[serde(default)]
    pub border_width: f32,
    /// Soft-shadow feather in pixels. `0` (with `shadow_strength`) disables.
    #[serde(default, skip_serializing_if = "is_f32_zero")]
    pub shadow_feather: f32,
    /// Shadow offset in canvas pixels; tinted by `border` colour.
    #[serde(default, skip_serializing_if = "is_zero_pair")]
    pub shadow_offset: [f32; 2],
    /// Shadow strength `0..=1` (alpha multiplier). `0` disables the shadow.
    #[serde(default, skip_serializing_if = "is_f32_zero")]
    pub shadow_strength: f32,
    /// Optional axis-aligned clip rectangle `[x, y, width, height]` in logical
    /// canvas pixels; clips this shape's fragments to the rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_rect: Option<[f32; 4]>,
}

impl Default for ShapeSdf {
    fn default() -> Self {
        Self {
            z_layer: 0.0,
            shape: ShapeKind::RoundedRect,
            size: [32.0, 32.0],
            corner_radius: 0.0,
            fill: [1.0, 1.0, 1.0, 1.0],
            border: [0.0, 0.0, 0.0, 0.0],
            border_width: 0.0,
            shadow_feather: 0.0,
            shadow_offset: [0.0, 0.0],
            shadow_strength: 0.0,
            clip_rect: None,
        }
    }
}

/// A textured sprite drawn from a baked atlas.
///
/// `atlas` is the `.atlas.json` path relative to the scene file (or to the
/// project's `assets/` directory); `frame` names a rectangle inside it. The
/// runtime only reads raw `.rgba` bytes, so authoring tools must run
/// `mp bake atlas` first.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SpriteRenderer {
    /// Atlas.
    pub atlas: String,
    /// Frame.
    pub frame: String,
    /// sRGB tint multiplied with the sampled texel.
    #[serde(default = "default_white")]
    pub color: [f32; 4],
    /// Draw order; lower layers are drawn first.
    #[serde(default)]
    pub z_layer: f32,
}

/// Optional sprite blend and sort extensions paired with [`SpriteRenderer`].
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SpriteOptions {
    /// When `true`, renders the entity's sprite with additive blending.
    #[serde(default, skip_serializing_if = "is_false")]
    pub additive: bool,
    /// Optional intra-layer sort key allowing cross-atlas interleaving.
    #[serde(default, skip_serializing_if = "is_i32_zero")]
    pub depth_hint: i32,
    /// Optional hit-flash overlay `[r, g, b, mix]` (`a` in `0.0..=1.0`).
    #[serde(default, skip_serializing_if = "is_zero_rgba")]
    pub flash_color: [f32; 4],
}

/// A nine-slice frame from a baked atlas.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct NineSlice {
    /// Atlas.
    pub atlas: String,
    /// Frame.
    pub frame: String,
    /// Source border sizes `[left, top, right, bottom]` in atlas pixels.
    pub border: [f32; 4],
    #[serde(default = "default_white")]
    /// Color.
    pub color: [f32; 4],
    #[serde(default)]
    /// Z layer.
    pub z_layer: f32,
}

fn default_text_size() -> f32 {
    48.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_i32_zero(value: &i32) -> bool {
    *value == 0
}

fn is_zero_rgba(value: &[f32; 4]) -> bool {
    value[0] == 0.0 && value[1] == 0.0 && value[2] == 0.0 && value[3] == 0.0
}

/// Horizontal alignment applied to every laid-out line of MSDF text.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum TextAlign {
    #[default]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Left,
    Center,
    Right,
}

/// MSDF text drawn with a baked font.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TextMsdf {
    /// `.msdf.json` path relative to the scene file (or project `assets/`).
    pub font: String,
    /// Text.
    pub text: String,
    /// Rendered em size in canvas pixels.
    #[serde(default = "default_text_size")]
    pub size: f32,
    #[serde(default = "default_white")]
    /// Color.
    pub color: [f32; 4],
    #[serde(default)]
    /// Z layer.
    pub z_layer: f32,
    /// Optional wrap width in canvas pixels.
    #[serde(default)]
    pub max_width: Option<f32>,
    /// Horizontal alignment of each line around the entity origin.
    #[serde(default)]
    pub align: TextAlign,
    /// Mark text as populated dynamically at runtime, suppressing `EMPTY_TEXT` validation warnings.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub dynamic: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_scene_round_trips() {
        let json = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 1080, "height": 2400 },
            "root_entities": [
                {
                    "id": 7,
                    "name": "card",
                    "components": {
                        "Transform": { "x": 540.0, "y": 1200.0 },
                        "ShapeSdf": {
                            "shape": "rounded_rect",
                            "size": [800.0, 500.0],
                            "corner_radius": 64.0,
                            "fill": [0.2, 0.6, 0.9, 1.0],
                            "border": [1.0, 1.0, 1.0, 1.0],
                            "border_width": 8.0
                        }
                    }
                }
            ]
        }"#;

        let scene: Scene = serde_json::from_str(json).expect("scene parses");
        assert_eq!(scene.root_entities.len(), 1);
        let shape = scene.root_entities[0]
            .components
            .shape_sdf
            .as_ref()
            .expect("shape present");
        assert_eq!(shape.shape, ShapeKind::RoundedRect);
        let encoded = serde_json::to_string(&scene).unwrap();
        assert!(encoded.contains("\"ShapeSdf\""));
        let alias_scene: Scene = serde_json::from_str(
            r#"{"version":1,"name":"demo","canvas":{"width":10,"height":10},"root_entities":[{"components":{"ShapeSdf":{"shape":"rect","size":[10.0,10.0]}}}]}"#,
        )
        .unwrap();
        let alias_shape = alias_scene.root_entities[0]
            .components
            .shape_sdf
            .as_ref()
            .unwrap();
        assert_eq!(alias_shape.shape, ShapeKind::RoundedRect);
        assert!(
            serde_json::to_string(&alias_scene)
                .unwrap()
                .contains("\"shape\":\"rounded_rect\"")
        );
    }

    #[test]
    fn screen_space_and_clip_rect_round_trip() {
        let json = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 200, "height": 200 },
            "root_entities": [
                {
                    "id": 1,
                    "components": {
                        "ScreenSpace": {},
                        "ShapeSdf": {
                            "shape": "rounded_rect",
                            "size": [100.0, 50.0],
                            "clip_rect": [10.0, 20.0, 100.0, 50.0]
                        }
                    }
                }
            ]
        }"#;
        let scene: Scene = serde_json::from_str(json).expect("scene parses");
        let components = &scene.root_entities[0].components;
        assert!(components.screen_space.is_some());
        let shape = components.shape_sdf.as_ref().expect("shape present");
        assert_eq!(shape.clip_rect, Some([10.0, 20.0, 100.0, 50.0]));

        let default_components = serde_json::to_string(&Components::default()).unwrap();
        assert!(!default_components.contains("ScreenSpace"));
        let encoded = serde_json::to_string(&scene).unwrap();
        assert!(encoded.contains("ScreenSpace"));
        assert!(encoded.contains("clip_rect"));
        let bare: Scene = serde_json::from_str(
            r#"{"version":1,"name":"demo","canvas":{"width":10,"height":10},"root_entities":[{"components":{"ShapeSdf":{"shape":"circle","size":[10.0,10.0]}}}]}"#,
        )
        .unwrap();
        let bare_encoded = serde_json::to_string(&bare).unwrap();
        assert!(!bare_encoded.contains("ScreenSpace"));
        assert!(!bare_encoded.contains("clip_rect"));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let json = r#"{
            "version": 1,
            "name": "demo",
            "canvas": { "width": 10, "height": 10 },
            "root_entities": [],
            "typo": true
        }"#;
        let error = serde_json::from_str::<Scene>(json).unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }
}
