//! Semantic validation for authored UI, shared by host and Android callers.

use super::ValidationReport;
use crate::{UiDoc, WidgetDef};

pub(super) fn validate_ui(file: &str, doc: &UiDoc, report: &mut ValidationReport) {
    widget(file, "$.ui.root", &doc.root, report);
    if let Some(theme) = &doc.theme {
        for (name, value) in [
            ("spacing", theme.spacing),
            ("corner_radius", theme.corner_radius),
            ("border_width", theme.border_width),
            ("shadow_feather", theme.shadow_feather),
        ] {
            if let Some(value) = value {
                nonnegative(file, &format!("$.ui.theme.{name}"), value, report);
            }
        }
        for (name, value) in [
            ("font_size", theme.font_size),
            ("font_scale", theme.font_scale),
        ] {
            if let Some(value) = value {
                positive(file, &format!("$.ui.theme.{name}"), value, report);
            }
        }
        for (name, color) in [
            ("bg", theme.bg),
            ("surface", theme.surface),
            ("surface_pressed", theme.surface_pressed),
            ("surface_disabled", theme.surface_disabled),
            ("text", theme.text),
            ("text_disabled", theme.text_disabled),
            ("accent", theme.accent),
            ("border", theme.border),
            ("scrim", theme.scrim),
        ] {
            if let Some(color) = color {
                valid_color(file, &format!("$.ui.theme.{name}"), color, report);
            }
        }
    }
}

fn valid_color(file: &str, path: &str, color: [f32; 4], report: &mut ValidationReport) {
    if color
        .iter()
        .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
    {
        report.error(
            file,
            path,
            "INVALID_COLOR",
            "color channels must be finite and in 0..=1",
        );
    }
}

fn positive(file: &str, path: &str, value: f32, report: &mut ValidationReport) {
    if !value.is_finite() || value <= 0.0 {
        report.error(file, path, "INVALID_UI_SIZE", "must be finite and positive");
    }
}

fn nonnegative(file: &str, path: &str, value: f32, report: &mut ValidationReport) {
    if !value.is_finite() || value < 0.0 {
        report.error(
            file,
            path,
            "INVALID_UI_RANGE",
            "must be finite and non-negative",
        );
    }
}

fn widget(file: &str, path: &str, def: &WidgetDef, report: &mut ValidationReport) {
    let (width, height, children) = match def {
        WidgetDef::Stack(stack) => {
            nonnegative(file, &format!("{path}.gap"), stack.gap, report);
            nonnegative(file, &format!("{path}.grow"), stack.grow, report);
            for (i, value) in stack.padding.iter().enumerate() {
                nonnegative(file, &format!("{path}.padding[{i}]"), *value, report);
            }
            (stack.width, stack.height, stack.children.as_slice())
        }
        WidgetDef::Text(text) => {
            if !text.size.is_finite() || text.size <= 0.0 || text.size > 4096.0 {
                report.error(
                    file,
                    format!("{path}.size"),
                    "INVALID_UI_SIZE",
                    "must be finite and in (0, 4096]",
                );
            }
            (text.width, text.height, &[][..])
        }
        WidgetDef::Button(button) => (button.width, button.height, &[][..]),
        WidgetDef::Toggle(toggle) => (toggle.width, toggle.height, &[][..]),
        WidgetDef::Slider(slider) => {
            if !slider.min.is_finite() || !slider.max.is_finite() || slider.min >= slider.max {
                report.error(
                    file,
                    format!("{path}.min"),
                    "INVALID_UI_RANGE",
                    "slider requires finite min < max",
                );
            }
            if !slider.value.is_finite() {
                report.error(
                    file,
                    format!("{path}.value"),
                    "INVALID_UI_RANGE",
                    "slider value must be finite",
                );
            }
            (slider.width, slider.height, &[][..])
        }
        WidgetDef::Scroll(scroll) => {
            nonnegative(
                file,
                &format!("{path}.max_offset"),
                scroll.max_offset,
                report,
            );
            (scroll.width, scroll.height, scroll.children.as_slice())
        }
        WidgetDef::Image(image) => {
            if image.sprite.trim().is_empty() {
                report.error(
                    file,
                    format!("{path}.sprite"),
                    "EMPTY_FRAME",
                    "image sprite frame name must not be empty",
                );
            }
            if let Some(atlas) = &image.atlas
                && atlas.trim().is_empty()
            {
                report.error(
                    file,
                    format!("{path}.atlas"),
                    "EMPTY_ASSET_PATH",
                    "image atlas path must not be empty",
                );
            }
            if let Some(tint) = image.tint {
                valid_color(file, &format!("{path}.tint"), tint, report);
            }
            (image.width, image.height, &[][..])
        }
        WidgetDef::Modal(modal) => (None, None, modal.children.as_slice()),
    };
    for (name, value) in [("width", width), ("height", height)] {
        if let Some(value) = value {
            positive(file, &format!("{path}.{name}"), value, report);
        }
    }
    for (i, child) in children.iter().enumerate() {
        widget(file, &format!("{path}.children[{i}]"), child, report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scene, validate_scene};

    #[test]
    fn scene_validation_rejects_invalid_scroll_slider_sizes_and_padding() {
        for (root, field) in [
            (r#"{"type":"scroll","max_offset":-1}"#, "max_offset"),
            (r#"{"type":"slider","min":10,"max":1}"#, "min"),
            (r#"{"type":"slider","min":1,"max":1}"#, "min"),
            (r#"{"type":"button","label":"OK","width":0}"#, "width"),
            (r#"{"type":"stack","gap":-1}"#, "gap"),
            (r#"{"type":"stack","padding":[0,-1,0,0]}"#, "padding[1]"),
        ] {
            let json = format!(
                r#"{{"version":1,"name":"ui","canvas":{{"width":200,"height":200}},"ui":{{"root":{root}}}}}"#
            );
            let report = validate_scene("ui.scene.json", &json).unwrap_err();
            assert!(
                report
                    .errors
                    .iter()
                    .any(|error| error.path == format!("$.ui.root.{field}")),
                "{report:?}"
            );
        }
    }

    #[test]
    fn nonfinite_ui_values_are_rejected_for_typed_scenes() {
        let mut scene: Scene =
            serde_json::from_str(r#"{"version":1,"name":"ui","canvas":{"width":200,"height":200},"ui":{"root":{"type":"scroll"}}}"#)
                .unwrap();
        let WidgetDef::Scroll(scroll) = &mut scene.ui.as_mut().unwrap().root else {
            unreachable!()
        };
        scroll.max_offset = f32::NAN;
        let mut report = ValidationReport::default();
        super::super::validate_scene_semantics("ui", &scene, &mut report);
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.path == "$.ui.root.max_offset")
        );
    }
}
