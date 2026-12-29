//! Semantic validation for authored UI, shared by host and Android callers.

use super::ValidationReport;
use crate::{UiDoc, WidgetDef};

pub(super) fn validate_ui(file: &str, doc: &UiDoc, report: &mut ValidationReport) {
    let mut names: Vec<(String, String)> = Vec::new();
    let mut counts = (0usize, 0usize, 0usize);
    widget(
        file,
        "$.ui.root",
        &doc.root,
        report,
        &mut names,
        &mut counts,
    );
    if counts.0 > crate::MAX_UI_WIDGETS {
        report.error(
            file,
            "$.ui.root",
            "TOO_MANY_WIDGETS",
            format!(
                "UI has {} stateful widgets, exceeding runtime cap {}",
                counts.0,
                crate::MAX_UI_WIDGETS
            ),
        );
    }
    if counts.1 > crate::MAX_UI_TEXTS {
        report.error(
            file,
            "$.ui.root",
            "TOO_MANY_TEXTS",
            format!(
                "UI has {} text nodes, exceeding runtime cap {}",
                counts.1,
                crate::MAX_UI_TEXTS
            ),
        );
    }
    if counts.2 > crate::MAX_UI_NODES {
        report.error(
            file,
            "$.ui.root",
            "TOO_MANY_UI_NODES",
            format!(
                "UI has {} total nodes, exceeding runtime cap {}",
                counts.2,
                crate::MAX_UI_NODES
            ),
        );
    }
    if names.len() > crate::MAX_UI_NAMED_NODES {
        report.error(
            file,
            "$.ui.root",
            "TOO_MANY_NAMED_NODES",
            format!(
                "UI has {} named nodes, exceeding runtime cap {}",
                names.len(),
                crate::MAX_UI_NAMED_NODES
            ),
        );
    }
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

fn check_label_len(file: &str, path: &str, value: &str, report: &mut ValidationReport) {
    if value.len() > crate::MAX_UI_LABEL_BYTES {
        report.error(
            file,
            path,
            "LABEL_TOO_LONG",
            format!(
                "text is {} UTF-8 bytes, exceeding runtime cap {}",
                value.len(),
                crate::MAX_UI_LABEL_BYTES
            ),
        );
    }
}

fn widget(
    file: &str,
    path: &str,
    def: &WidgetDef,
    report: &mut ValidationReport,
    names: &mut Vec<(String, String)>,
    counts: &mut (usize, usize, usize),
) {
    counts.2 = counts.2.saturating_add(1);
    match def {
        WidgetDef::Text(_) => counts.1 += 1,
        WidgetDef::Stack(s) => {
            if s.fill.is_some() {
                counts.0 += 1;
            }
        }
        WidgetDef::GridLayout(g) => {
            if g.fill.is_some() {
                counts.0 += 1;
            }
            let row_nodes = g.children.len().div_ceil(g.columns.max(1) as usize);
            counts.2 = counts.2.saturating_add(row_nodes);
        }
        _ => counts.0 += 1,
    }
    let (width, height, children, name) = match def {
        WidgetDef::Stack(stack) => {
            nonnegative(file, &format!("{path}.gap"), stack.gap, report);
            nonnegative(file, &format!("{path}.grow"), stack.grow, report);
            for (i, value) in stack.padding.iter().enumerate() {
                nonnegative(file, &format!("{path}.padding[{i}]"), *value, report);
            }
            (
                stack.width,
                stack.height,
                stack.children.as_slice(),
                stack.name.as_deref(),
            )
        }
        WidgetDef::Text(text) => {
            check_label_len(file, &format!("{path}.text"), &text.text, report);
            if !text.size.is_finite() || text.size <= 0.0 || text.size > 4096.0 {
                report.error(
                    file,
                    format!("{path}.size"),
                    "INVALID_UI_SIZE",
                    "must be finite and in (0, 4096]",
                );
            }
            (text.width, text.height, &[][..], text.name.as_deref())
        }
        WidgetDef::Button(button) => {
            check_label_len(file, &format!("{path}.label"), &button.label, report);
            (button.width, button.height, &[][..], button.name.as_deref())
        }
        WidgetDef::Toggle(toggle) => {
            check_label_len(file, &format!("{path}.label"), &toggle.label, report);
            (toggle.width, toggle.height, &[][..], toggle.name.as_deref())
        }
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
            if slider.detents == 1 {
                report.error(
                    file,
                    format!("{path}.detents"),
                    "INVALID_UI_RANGE",
                    "slider detents must be 0 (continuous) or at least 2",
                );
            }
            (slider.width, slider.height, &[][..], slider.name.as_deref())
        }
        WidgetDef::Scroll(scroll) => {
            nonnegative(
                file,
                &format!("{path}.max_offset"),
                scroll.max_offset,
                report,
            );
            (
                scroll.width,
                scroll.height,
                scroll.children.as_slice(),
                scroll.name.as_deref(),
            )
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
            (image.width, image.height, &[][..], image.name.as_deref())
        }
        WidgetDef::Modal(modal) => (None, None, modal.children.as_slice(), modal.name.as_deref()),
        WidgetDef::ProgressBar(d) | WidgetDef::Gauge(d) => {
            if !d.min.is_finite() || !d.max.is_finite() || d.min >= d.max {
                report.error(
                    file,
                    format!("{path}.min"),
                    "INVALID_UI_RANGE",
                    "progress requires finite min < max",
                );
            }
            if !d.value.is_finite() {
                report.error(
                    file,
                    format!("{path}.value"),
                    "INVALID_UI_RANGE",
                    "progress value must be finite",
                );
            }
            (d.width, d.height, &[][..], d.name.as_deref())
        }
        WidgetDef::Badge(badge) => {
            check_label_len(file, &format!("{path}.label"), &badge.label, report);
            (badge.width, badge.height, &[][..], badge.name.as_deref())
        }
        WidgetDef::GridLayout(grid) => {
            if grid.columns == 0 {
                report.error(
                    file,
                    format!("{path}.columns"),
                    "INVALID_UI_RANGE",
                    "grid columns must be at least 1",
                );
            }
            nonnegative(file, &format!("{path}.gap"), grid.gap, report);
            nonnegative(file, &format!("{path}.grow"), grid.grow, report);
            for (i, value) in grid.padding.iter().enumerate() {
                nonnegative(file, &format!("{path}.padding[{i}]"), *value, report);
            }
            (
                grid.width,
                grid.height,
                grid.children.as_slice(),
                grid.name.as_deref(),
            )
        }
        WidgetDef::RadialDial(d) => {
            if !d.min.is_finite() || !d.max.is_finite() || d.min >= d.max {
                report.error(
                    file,
                    format!("{path}.min"),
                    "INVALID_UI_RANGE",
                    "dial requires finite min < max",
                );
            }
            if !d.value.is_finite() {
                report.error(
                    file,
                    format!("{path}.value"),
                    "INVALID_UI_RANGE",
                    "dial value must be finite",
                );
            }
            if d.detents == 1 {
                report.error(
                    file,
                    format!("{path}.detents"),
                    "INVALID_UI_RANGE",
                    "dial detents must be 0 (continuous) or at least 2",
                );
            }
            (d.width, d.height, &[][..], d.name.as_deref())
        }
    };
    if let Some(name) = name {
        if name.is_empty() {
            report.error(
                file,
                format!("{path}.name"),
                "EMPTY_WIDGET_NAME",
                "widget name must not be empty",
            );
        } else if name.len() > crate::MAX_WIDGET_NAME_BYTES {
            report.error(
                file,
                format!("{path}.name"),
                "INVALID_WIDGET_NAME",
                "widget name must be at most 32 bytes",
            );
        }
        let existing = names.iter().position(|(existing, _)| existing == name);
        match existing {
            Some(index) => {
                let first_path = &names[index].1;
                if first_path != path {
                    report.error(
                        file,
                        format!("{path}.name"),
                        "DUPLICATE_WIDGET_NAME",
                        format!("widget name `{name}` already used at {first_path}"),
                    );
                }
            }
            None => names.push((name.to_owned(), path.to_owned())),
        }
    }
    for (name, value) in [("width", width), ("height", height)] {
        if let Some(value) = value {
            positive(file, &format!("{path}.{name}"), value, report);
        }
    }
    for (i, child) in children.iter().enumerate() {
        widget(
            file,
            &format!("{path}.children[{i}]"),
            child,
            report,
            names,
            counts,
        );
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

    #[test]
    fn rich_widget_validation_rejects_bad_ranges_detents_and_names() {
        for (root, field) in [
            (r#"{"type":"progress_bar","min":10,"max":1}"#, "min"),
            (r#"{"type":"gauge","min":1,"max":1}"#, "min"),
            (r#"{"type":"grid_layout","columns":0}"#, "columns"),
            (
                r#"{"type":"grid_layout","gap":-1,"padding":[0,0,-1,0]}"#,
                "gap",
            ),
            (
                r#"{"type":"grid_layout","gap":-1,"padding":[0,0,-1,0]}"#,
                "padding[2]",
            ),
            (r#"{"type":"slider","detents":1}"#, "detents"),
            (r#"{"type":"radial_dial","detents":1}"#, "detents"),
            (r#"{"type":"radial_dial","min":2,"max":1}"#, "min"),
            (
                r#"{"type":"grid_layout","children":[{"type":"button","label":"A","name":"x"},{"type":"button","label":"B","name":"x"}]}"#,
                "children[1].name",
            ),
        ] {
            let json = format!(
                r#"{{"version":1,"name":"ui","canvas":{{"width":200,"height":200}},"ui":{{"root":{root}}}}}"#
            );
            let report = validate_scene("ui.scene.json", &json).unwrap_err();
            let path = format!("$.ui.root.{field}");
            assert!(
                report.errors.iter().any(|error| error.path == path),
                "{root}: {report:?}"
            );
        }
    }

    #[test]
    fn nonfinite_rich_widget_values_are_rejected() {
        let mut scene: Scene = serde_json::from_str(
            r#"{"version":1,"name":"ui","canvas":{"width":200,"height":200},"ui":{"root":{"type":"stack","children":[{"type":"progress_bar"},{"type":"radial_dial"}]}}}"#,
        )
        .unwrap();
        let root = &mut scene.ui.as_mut().unwrap().root;
        let WidgetDef::Stack(stack) = root else {
            unreachable!()
        };
        if let WidgetDef::ProgressBar(def) = &mut stack.children[0] {
            def.value = f32::NAN;
        }
        if let WidgetDef::RadialDial(def) = &mut stack.children[1] {
            def.value = f32::NAN;
        }
        let mut report = ValidationReport::default();
        super::super::validate_scene_semantics("ui", &scene, &mut report);
        for path in ["$.ui.root.children[0].value", "$.ui.root.children[1].value"] {
            assert!(
                report.errors.iter().any(|error| error.path == path),
                "{report:?}"
            );
        }
    }
}
