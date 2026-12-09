//! Authored UI widget tree.
//!
//! A [`UiDoc`] is the JSON form of a screen: one widget tree that the runtime
//! turns into a [`mp_ui::UINode`] tree plus widget state. Widgets are leaves or
//! containers; only buttons, toggles, sliders, scroll containers and modals
//! carry behaviour.

use serde::{Deserialize, Serialize};

/// Root of an authored screen.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UiDoc {
    #[serde(default)]
    pub root: WidgetDef,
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
    Modal(ModalDef),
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
    pub width: Option<f32>,
    #[serde(default = "default_row_height")]
    pub height: Option<f32>,
}

impl Default for SliderDef {
    fn default() -> Self {
        Self {
            value: 0.0,
            min: 0.0,
            max: 1.0,
            width: None,
            height: Some(64.0),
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
    fn unknown_widgets_are_rejected() {
        assert!(serde_json::from_str::<UiDoc>(r#"{"root":{"type":"magic"}}"#).is_err());
    }
}
