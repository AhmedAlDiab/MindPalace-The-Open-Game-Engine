//! Authored UI widget tree.
//!
//! A [`UiDoc`] is the JSON form of a screen: one widget tree that the runtime
//! turns into a [`mp_ui::UINode`] tree plus widget state. Widgets are leaves or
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

/// Root of an authored screen.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UiDoc {
    #[serde(default)]
    pub root: WidgetDef,
    /// Optional theme overrides; absent fields keep the dark defaults, so
    /// `{}` (or omitting `theme`) renders the polished stock look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<UiThemeDef>,
}

/// Sparse theme overrides for an authored screen. Every field is optional
/// and omitted when unset (Invariant #6: minimal JSON, smart defaults).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UiThemeDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_pressed: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_disabled: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_disabled: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scrim: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_feather: Option<f32>,
}

/// One widget.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum WidgetDef {
    Stack(StackDef),
    Text(TextDef),
    Button(ButtonDef),
    Toggle(ToggleDef),
    Slider(SliderDef),
    Scroll(ScrollDef),
    Image(ImageDef),
    Modal(ModalDef),
    ProgressBar(ProgressBarDef),
    Gauge(ProgressBarDef),
    Badge(BadgeDef),
    GridLayout(GridLayoutDef),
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
pub enum StackDirection {
    #[default]
    Column,
    Row,
}

/// Flex container.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct StackDef {
    #[serde(default)]
    pub direction: StackDirection,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub padding: [f32; 4],
    #[serde(default)]
    pub gap: f32,
    #[serde(default)]
    pub grow: f32,
    #[serde(default)]
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_feather: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_strength: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TextDef {
    pub text: String,
    #[serde(default = "default_font_size")]
    pub size: f32,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ButtonDef {
    pub label: String,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    pub height: Option<f32>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_atlas: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_tint: Option<[f32; 4]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ToggleDef {
    pub label: String,
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SliderDef {
    #[serde(default)]
    pub value: f32,
    #[serde(default)]
    pub min: f32,
    #[serde(default = "default_one")]
    pub max: f32,
    #[serde(default)]
    pub detents: u16,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub value: f32,
    #[serde(default)]
    pub min: f32,
    #[serde(default = "default_one")]
    pub max: f32,
    #[serde(default = "default_true")]
    pub show_value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Fixed-column grid container.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct GridLayoutDef {
    #[serde(default = "default_grid_columns")]
    pub columns: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default)]
    pub padding: [f32; 4],
    #[serde(default)]
    pub gap: f32,
    #[serde(default)]
    pub grow: f32,
    #[serde(default)]
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_offset: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_feather: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub value: f32,
    #[serde(default)]
    pub min: f32,
    #[serde(default = "default_one")]
    pub max: f32,
    #[serde(default)]
    pub detents: u16,
    #[serde(default = "default_true")]
    pub show_value: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub max_offset: f32,
    #[serde(default)]
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
    pub name: Option<String>,
}

/// Full-screen modal group. The back button closes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ModalDef {
    #[serde(default)]
    pub open: bool,
    #[serde(default)]
    pub children: Vec<WidgetDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

fn default_font_size() -> f32 {
    24.0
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
