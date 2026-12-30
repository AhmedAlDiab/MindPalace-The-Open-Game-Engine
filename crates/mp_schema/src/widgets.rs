//! Authored UI widget tree.
//!
//! A [`UiDoc`] is the JSON form of a screen: one widget tree that the runtime
//! turns into a `mp_ui::UINode` tree plus widget state. Widgets are leaves or
//! containers; buttons, toggles, sliders, progress bars, gauges, badges,
//! radial dials, scroll containers and modals carry behaviour or state.

use serde::{Deserialize, Serialize};

/// Maximum widget name bytes accepted for a stable UI handle.
pub const MAX_WIDGET_NAME_BYTES: usize = 32;
/// Maximum stateful widgets supported per UI tree at runtime.
pub const MAX_UI_WIDGETS: usize = 256;
/// Maximum `Text` nodes supported per UI tree at runtime.
pub const MAX_UI_TEXTS: usize = 128;
/// Maximum UTF-8 bytes kept per widget label or text node at runtime.
pub const MAX_UI_LABEL_BYTES: usize = 96;
/// Maximum named UI nodes tracked per tree at runtime.
pub const MAX_UI_NAMED_NODES: usize = MAX_UI_WIDGETS;
/// Maximum total UI nodes supported per UI tree at runtime.
pub const MAX_UI_NODES: usize = 4_096;

/// Root of an authored screen.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UiDoc {
    #[serde(default)]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub root: WidgetDef,
    /// Optional theme overrides; absent fields keep the dark defaults, so
    /// `{}` (or omitting `theme`) renders the polished stock look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<UiThemeDef>,
}

/// Sparse theme overrides for an authored screen. Every field is optional
/// and omitted when unset (Invariant #6: minimal JSON, smart defaults).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UiThemeDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub bg: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub surface: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub surface_pressed: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub surface_disabled: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub text: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub text_disabled: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub accent: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub scrim: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub font_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub shadow_feather: Option<f32>,
    /// Optional `.msdf.json` font path resolved before falling back to the first loaded font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub font: Option<String>,
}

/// One widget.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum WidgetDef {
    /// Stack variant.
    Stack(StackDef),
    /// Text variant.
    Text(TextDef),
    /// Button variant.
    Button(ButtonDef),
    /// Toggle variant.
    Toggle(ToggleDef),
    /// Slider variant.
    Slider(SliderDef),
    /// Scroll variant.
    Scroll(ScrollDef),
    /// Image variant.
    Image(ImageDef),
    /// Modal variant.
    Modal(ModalDef),
    /// Progress bar variant.
    ProgressBar(ProgressBarDef),
    /// Gauge variant.
    Gauge(ProgressBarDef),
    /// Badge variant.
    Badge(BadgeDef),
    /// Grid layout variant.
    GridLayout(GridLayoutDef),
    /// Radial dial variant.
    RadialDial(RadialDialDef),
}

impl Default for WidgetDef {
    fn default() -> Self {
        Self::Stack(StackDef::default())
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
/// Stack direction enumeration.
#[allow(missing_docs)] // schemars 0.8 rewrites documented enum variants into oneOf, changing the locked scene schema.
pub enum StackDirection {
    #[default]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    Column,
    Row,
}

/// Flex container.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StackDef {
    #[serde(default)]
    /// Direction.
    pub direction: StackDirection,
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default)]
    /// Height.
    pub height: Option<f32>,
    #[serde(default)]
    /// Padding.
    pub padding: [f32; 4],
    #[serde(default)]
    /// Gap.
    pub gap: f32,
    #[serde(default)]
    /// Grow.
    pub grow: f32,
    #[serde(default)]
    /// Children.
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Fill.
    pub fill: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Shadow offset.
    pub shadow_offset: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub shadow_feather: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Shadow strength.
    pub shadow_strength: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
/// Text def.
pub struct TextDef {
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub text: String,
    #[serde(default = "default_font_size")]
    /// Size.
    pub size: f32,
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default)]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
    /// Wrap text onto multiple lines within the widget's laid-out width.
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "schema-gen", schemars(skip))]
    pub wrap: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
/// Button def.
pub struct ButtonDef {
    /// Label.
    pub label: String,
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default)]
    /// Whether disabled is enabled.
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Icon.
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Icon atlas.
    pub icon_atlas: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Icon size.
    pub icon_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Icon tint.
    pub icon_tint: Option<[f32; 4]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
/// Toggle def.
pub struct ToggleDef {
    /// Label.
    pub label: String,
    #[serde(default)]
    /// Whether on is enabled.
    pub on: bool,
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
/// Slider def.
pub struct SliderDef {
    #[serde(default)]
    /// Value.
    pub value: f32,
    #[serde(default)]
    /// Minimum.
    pub min: f32,
    #[serde(default = "default_one")]
    /// Maximum.
    pub max: f32,
    #[serde(default)]
    /// Detents.
    pub detents: u16,
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

impl Default for SliderDef {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
            detents: 0,
            width: None,
            height: Some(64.0),
            name: None,
        }
    }
}

/// Horizontal progress bar or gauge.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ProgressBarDef {
    #[serde(default)]
    /// Value.
    pub value: f32,
    #[serde(default)]
    /// Minimum.
    pub min: f32,
    #[serde(default = "default_one")]
    /// Maximum.
    pub max: f32,
    #[serde(default = "default_true")]
    /// Whether show value is enabled.
    pub show_value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Width.
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

impl Default for ProgressBarDef {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
            show_value: true,
            width: None,
            height: None,
            name: None,
        }
    }
}

/// Small pill label.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BadgeDef {
    #[serde(default)]
    /// Label.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Width.
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

/// Fixed-column grid container.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GridLayoutDef {
    #[serde(default = "default_grid_columns")]
    /// Columns.
    pub columns: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Width.
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default)]
    /// Padding.
    pub padding: [f32; 4],
    #[serde(default)]
    /// Gap.
    pub gap: f32,
    #[serde(default)]
    /// Grow.
    pub grow: f32,
    #[serde(default)]
    /// Children.
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Fill.
    pub fill: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Shadow offset.
    pub shadow_offset: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub shadow_feather: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Shadow strength.
    pub shadow_strength: Option<f32>,
}

impl Default for GridLayoutDef {
    fn default() -> Self {
        Self {
            columns: 2,
            width: None,
            height: None,
            padding: [0.0; 4],
            gap: 0.0,
            grow: 0.0,
            children: Vec::new(),
            name: None,
            fill: None,
            corner_radius: None,
            border: None,
            border_width: None,
            shadow_offset: None,
            shadow_feather: None,
            shadow_strength: None,
        }
    }
}

/// Circular dial with optional detents.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RadialDialDef {
    #[serde(default)]
    /// Value.
    pub value: f32,
    #[serde(default)]
    /// Minimum.
    pub min: f32,
    #[serde(default = "default_one")]
    /// Maximum.
    pub max: f32,
    #[serde(default)]
    /// Detents.
    pub detents: u16,
    #[serde(default = "default_true")]
    /// Whether show value is enabled.
    pub show_value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Width.
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Height.
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

impl Default for RadialDialDef {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
            detents: 0,
            show_value: true,
            width: None,
            height: None,
            name: None,
        }
    }
}

/// Clipped, scrollable container.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ScrollDef {
    #[serde(default)]
    /// Width.
    pub width: Option<f32>,
    #[serde(default)]
    /// Height.
    pub height: Option<f32>,
    #[serde(default)]
    /// Maximum offset.
    pub max_offset: f32,
    #[serde(default)]
    /// Children.
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

/// A sprite drawn from a baked atlas frame.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ImageDef {
    /// Frame name inside the atlas.
    pub sprite: String,
    /// Atlas reference (the scene `atlas` component value). Omit to use the
    /// first atlas that contains `sprite`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atlas: Option<String>,
    /// Destination width; omitted uses the frame's source width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// Destination height; omitted uses the frame's source height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    /// Straight-alpha tint multiplied with the sprite (defaults to white).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

/// Full-screen modal group. The back button closes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ModalDef {
    #[serde(default)]
    /// Whether open is enabled.
    pub open: bool,
    #[serde(default)]
    /// Children.
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Name.
    pub name: Option<String>,
}

fn default_font_size() -> f32 {
    24.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn default_row_height() -> Option<f32> {
    Some(96.0)
}

fn default_one() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_grid_columns() -> u16 {
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tagged_widgets_round_trip() {
        let json = r#"{"root":{"type":"stack","children":[
            {"type":"button","label":"Play"},
            {"type":"slider","min":0,"max":10,"value":3}
        ]}}"#;
        let doc: UiDoc = serde_json::from_str(json).expect("ui parses");
        let WidgetDef::Stack(stack) = &doc.root else {
            panic!("root is a stack");
        };
        assert_eq!(stack.children.len(), 2);
        assert!(serde_json::to_string(&doc).unwrap().contains("button"));
    }

    #[test]
    fn defaults_fill_missing_fields() {
        let doc: UiDoc = serde_json::from_str(r#"{"root":{"type":"text","text":"Hi"}}"#).unwrap();
        let WidgetDef::Text(text) = doc.root else {
            panic!("root is text");
        };
        assert_eq!(text.size, 24.0);
    }

    #[test]
    fn theme_is_sparse_and_omitted_when_unset() {
        assert!(
            !serde_json::to_string(&UiDoc::default())
                .unwrap()
                .contains("theme")
        );
        let doc: UiDoc = serde_json::from_str(
            r#"{"root":{"type":"stack"},"theme":{"accent":[1,0,0,1],"corner_radius":12}}"#,
        )
        .unwrap();
        let theme = doc.theme.expect("theme present");
        assert_eq!(theme.accent, Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(theme.corner_radius, Some(12.0));
        assert_eq!(theme.bg, None);
    }

    #[test]
    fn image_widget_round_trips_and_rejects_unknown_fields() {
        let doc: UiDoc =
            serde_json::from_str(r#"{"root":{"type":"image","sprite":"icon","width":32}}"#)
                .expect("image parses");
        let WidgetDef::Image(image) = &doc.root else {
            panic!("root is an image");
        };
        assert_eq!(image.sprite, "icon");
        assert_eq!(image.width, Some(32.0));
        assert_eq!(image.atlas, None);
        assert_eq!(image.tint, None);
        // Omitted optional fields stay out of the serialised form.
        let text = serde_json::to_string(&doc).unwrap();
        assert!(!text.contains("atlas") && !text.contains("tint"));
        assert!(
            serde_json::from_str::<UiDoc>(r#"{"root":{"type":"image","sprite":"x","nope":1}}"#)
                .is_err()
        );
    }

    #[test]
    fn unknown_widgets_are_rejected() {
        assert!(serde_json::from_str::<UiDoc>(r#"{"root":{"type":"magic"}}"#).is_err());
    }

    #[test]
    fn rich_widgets_fill_defaults_and_round_trip() {
        let doc: UiDoc = serde_json::from_str(
            r#"{"root":{"type":"stack","children":[
                {"type":"progress_bar"},
                {"type":"gauge"},
                {"type":"badge"},
                {"type":"grid_layout"},
                {"type":"radial_dial"},
                {"type":"slider"}
            ]}}"#,
        )
        .expect("rich widgets parse");
        let WidgetDef::Stack(stack) = &doc.root else {
            panic!("root is a stack");
        };
        assert!(matches!(&stack.children[0], WidgetDef::ProgressBar(d)
            if d.value == 0.0 && d.min == 0.0 && d.max == 1.0 && d.show_value));
        assert!(matches!(&stack.children[1], WidgetDef::Gauge(d)
            if d.min == 0.0 && d.max == 1.0 && d.show_value));
        assert!(matches!(&stack.children[2], WidgetDef::Badge(d)
            if d.label.is_empty() && d.width.is_none() && d.name.is_none()));
        assert!(matches!(&stack.children[3], WidgetDef::GridLayout(d)
            if d.columns == 2 && d.padding == [0.0; 4] && d.gap == 0.0
                && d.grow == 0.0 && d.children.is_empty()));
        assert!(matches!(&stack.children[4], WidgetDef::RadialDial(d)
            if d.detents == 0 && d.max == 1.0 && d.show_value));
        assert!(matches!(&stack.children[5], WidgetDef::Slider(d) if d.detents == 0));
        let encoded = serde_json::to_string(&doc).unwrap();
        let decoded: UiDoc = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, doc);
    }
}
