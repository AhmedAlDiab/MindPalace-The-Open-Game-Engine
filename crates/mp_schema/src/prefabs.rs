//! Compact tabular prefab definitions and deterministic scene instancing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Components, EntityDef, Scene, Transform, ValidationReport};

/// Reusable entity component template keyed by name in [`Scene::prefabs`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PrefabDef {
    #[allow(missing_docs)]
    // schemars 0.8 rewrites documented enum variants / $ref fields into oneOf/allOf, changing the locked scene schema.
    pub components: Components,
}

/// Compact column-oriented table instantiating one [`PrefabDef`] across many rows.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct InstanceTable {
    /// Prefab.
    pub prefab: String,
    #[serde(default)]
    /// Fields.
    pub fields: Vec<String>,
    /// Rows.
    pub rows: Vec<Vec<Value>>,
}

const VALID_COLUMNS: &[&str] = &[
    "id", "name", "x", "y", "rot", "scale_x", "scale_y", "z_layer", "frame", "text", "fill",
    "color", "size",
];

fn as_f32(value: &Value, col: &str) -> Result<f32, String> {
    let n = value
        .as_f64()
        .ok_or_else(|| format!("column `{col}` expects a number"))?;
    let f = n as f32;
    if !f.is_finite() {
        return Err(format!("column `{col}` must be finite"));
    }
    Ok(f)
}

fn as_color(value: &Value, col: &str) -> Result<[f32; 4], String> {
    let arr = value
        .as_array()
        .filter(|a| a.len() == 4)
        .ok_or_else(|| format!("column `{col}` expects [r, g, b, a]"))?;
    Ok([
        as_f32(&arr[0], col)?,
        as_f32(&arr[1], col)?,
        as_f32(&arr[2], col)?,
        as_f32(&arr[3], col)?,
    ])
}

fn as_size(value: &Value) -> Result<[f32; 2], String> {
    let arr = value
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| "column `size` expects [w, h]".to_owned())?;
    Ok([as_f32(&arr[0], "size")?, as_f32(&arr[1], "size")?])
}

fn ensure_transform(components: &mut Components) -> &mut Transform {
    components.transform.get_or_insert(Transform {
        x: 0.0,
        y: 0.0,
        rot: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
    })
}

fn apply_column(entity: &mut EntityDef, col: &str, value: &Value) -> Result<(), String> {
    match col {
        "id" => {
            let id = value
                .as_u64()
                .ok_or_else(|| "column `id` expects a non-negative integer".to_owned())?;
            if id == u64::MAX {
                return Err(format!("entity id {id} is reserved"));
            }
            entity.id = Some(id);
        }
        "name" => {
            let name = value
                .as_str()
                .ok_or_else(|| "column `name` expects a string".to_owned())?;
            if name.trim().is_empty() {
                return Err("column `name` must not be empty".to_owned());
            }
            entity.name = Some(name.to_owned());
        }
        "x" => ensure_transform(&mut entity.components).x = as_f32(value, col)?,
        "y" => ensure_transform(&mut entity.components).y = as_f32(value, col)?,
        "rot" => ensure_transform(&mut entity.components).rot = as_f32(value, col)?,
        "scale_x" => ensure_transform(&mut entity.components).scale_x = as_f32(value, col)?,
        "scale_y" => ensure_transform(&mut entity.components).scale_y = as_f32(value, col)?,
        "z_layer" => {
            let z = as_f32(value, col)?;
            if let Some(s) = entity.components.shape_sdf.as_mut() {
                s.z_layer = z;
            } else if let Some(s) = entity.components.sprite_renderer.as_mut() {
                s.z_layer = z;
            } else if let Some(s) = entity.components.nine_slice.as_mut() {
                s.z_layer = z;
            } else if let Some(s) = entity.components.text_msdf.as_mut() {
                s.z_layer = z;
            } else {
                return Err(
                    "column `z_layer` requires a renderable component on the prefab".into(),
                );
            }
        }
        "frame" => {
            let frame = value
                .as_str()
                .ok_or_else(|| "column `frame` expects a string".to_owned())?;
            if let Some(s) = entity.components.sprite_renderer.as_mut() {
                s.frame = frame.to_owned();
            } else if let Some(s) = entity.components.nine_slice.as_mut() {
                s.frame = frame.to_owned();
            } else {
                return Err(
                    "column `frame` requires SpriteRenderer or NineSlice on the prefab".into(),
                );
            }
        }
        "text" => {
            let text = value
                .as_str()
                .ok_or_else(|| "column `text` expects a string".to_owned())?;
            let target = entity
                .components
                .text_msdf
                .as_mut()
                .ok_or_else(|| "column `text` requires TextMsdf on the prefab".to_owned())?;
            target.text = text.to_owned();
        }
        "fill" => {
            let fill = as_color(value, col)?;
            let target = entity
                .components
                .shape_sdf
                .as_mut()
                .ok_or_else(|| "column `fill` requires ShapeSdf on the prefab".to_owned())?;
            target.fill = fill;
        }
        "color" => {
            let color = as_color(value, col)?;
            if let Some(s) = entity.components.sprite_renderer.as_mut() {
                s.color = color;
            } else if let Some(s) = entity.components.nine_slice.as_mut() {
                s.color = color;
            } else if let Some(s) = entity.components.text_msdf.as_mut() {
                s.color = color;
            } else {
                return Err(
                    "column `color` requires SpriteRenderer, NineSlice, or TextMsdf".into(),
                );
            }
        }
        "size" => {
            let size = as_size(value)?;
            if let Some(s) = entity.components.shape_sdf.as_mut() {
                s.size = size;
            } else {
                return Err("column `size` requires ShapeSdf on the prefab".into());
            }
        }
        other => return Err(format!("unknown instance column `{other}`")),
    }
    Ok(())
}

/// Build one expanded instance row, enforcing row arity and column conversions.
fn build_instance_entity(
    prefab: &PrefabDef,
    table: &InstanceTable,
    row: &[Value],
) -> Result<EntityDef, String> {
    if row.len() != table.fields.len() {
        return Err(format!(
            "prefab `{}` row has {} values, expected {}",
            table.prefab,
            row.len(),
            table.fields.len()
        ));
    }
    let mut entity = EntityDef {
        id: None,
        name: None,
        components: prefab.components.clone(),
    };
    for (col, cell) in table.fields.iter().zip(row.iter()) {
        apply_column(&mut entity, col, cell)?;
    }
    Ok(entity)
}

/// Like [`expand_prefab_instances`], paired with per-row JSON paths.
pub fn expand_prefab_instances_with_paths(
    scene: &Scene,
) -> Result<Vec<(String, EntityDef)>, String> {
    if scene.instances.is_empty() {
        return Ok(Vec::new());
    }
    let prefabs: &BTreeMap<String, PrefabDef> = &scene.prefabs;
    let mut out = Vec::new();
    for (t_idx, table) in scene.instances.iter().enumerate() {
        let prefab = prefabs
            .get(&table.prefab)
            .ok_or_else(|| format!("unknown prefab `{}`", table.prefab))?;
        for (r_idx, row) in table.rows.iter().enumerate() {
            let entity = build_instance_entity(prefab, table, row)?;
            out.push((format!("$.instances[{t_idx}].rows[{r_idx}]"), entity));
        }
    }
    Ok(out)
}

/// Best-effort expanded instance entities used for cross-table validation.
pub(crate) fn instance_entities_for_validation(scene: &Scene) -> Vec<(String, EntityDef)> {
    let mut out = Vec::new();
    for (t_idx, table) in scene.instances.iter().enumerate() {
        let Some(prefab) = scene.prefabs.get(&table.prefab) else {
            continue;
        };
        let mut seen_cols = BTreeSet::new();
        let mut bad_header = false;
        for col in &table.fields {
            if !VALID_COLUMNS.contains(&col.as_str()) || !seen_cols.insert(col.as_str()) {
                bad_header = true;
                break;
            }
        }
        if bad_header {
            continue;
        }
        for (r_idx, row) in table.rows.iter().enumerate() {
            if row.len() != table.fields.len() {
                continue;
            }
            let mut entity = EntityDef {
                id: None,
                name: None,
                components: prefab.components.clone(),
            };
            for (col, cell) in table.fields.iter().zip(row.iter()) {
                let _ = apply_column(&mut entity, col, cell);
            }
            out.push((format!("$.instances[{t_idx}].rows[{r_idx}]"), entity));
        }
    }
    out
}

/// Validate [`Scene::prefabs`] and [`Scene::instances`] into `report`.
pub fn validate_prefabs(file: &str, scene: &Scene, report: &mut ValidationReport) {
    let mut seen_ids: BTreeSet<u64> = scene.root_entities.iter().filter_map(|e| e.id).collect();
    let mut seen_names: BTreeSet<String> = scene
        .root_entities
        .iter()
        .filter_map(|e| e.name.clone())
        .collect();
    let mut seen_camera = scene
        .root_entities
        .iter()
        .any(|e| e.components.camera_2d.is_some());
    let mut seen_camera_3d = scene
        .root_entities
        .iter()
        .any(|e| e.components.camera_3d.is_some());
    let mut seen_rows: BTreeSet<(usize, String, Vec<String>, String)> = BTreeSet::new();
    for (name, prefab) in &scene.prefabs {
        if name.trim().is_empty() {
            report.error(
                file,
                "$.prefabs",
                "EMPTY_PREFAB_NAME",
                "prefab name must not be empty",
            );
        }
        let definition = EntityDef {
            id: None,
            name: None,
            components: prefab.components.clone(),
        };
        crate::validate::validate_entity(file, &format!("$.prefabs.{name}"), &definition, report);
    }
    for (t_idx, table) in scene.instances.iter().enumerate() {
        let base = format!("$.instances[{t_idx}]");
        let Some(prefab) = scene.prefabs.get(&table.prefab) else {
            report.error(
                file,
                format!("{base}.prefab"),
                "UNKNOWN_PREFAB",
                format!("unknown prefab `{}`", table.prefab),
            );
            continue;
        };
        let mut seen_cols = BTreeSet::new();
        let mut bad_header = false;
        for (c_idx, col) in table.fields.iter().enumerate() {
            if !VALID_COLUMNS.contains(&col.as_str()) {
                report.error(
                    file,
                    format!("{base}.fields[{c_idx}]"),
                    "UNKNOWN_INSTANCE_FIELD",
                    format!("unknown instance column `{col}`"),
                );
                bad_header = true;
            } else if !seen_cols.insert(col.as_str()) {
                report.error(
                    file,
                    format!("{base}.fields[{c_idx}]"),
                    "DUPLICATE_INSTANCE_FIELD",
                    format!("duplicate instance column `{col}`"),
                );
                bad_header = true;
            }
        }
        if bad_header {
            continue;
        }
        for (r_idx, row) in table.rows.iter().enumerate() {
            let r_path = format!("{base}.rows[{r_idx}]");
            if row.len() != table.fields.len() {
                report.error(
                    file,
                    r_path,
                    "INSTANCE_ARITY",
                    format!(
                        "row has {} values, expected {}",
                        row.len(),
                        table.fields.len()
                    ),
                );
                continue;
            }
            let key = (
                t_idx,
                table.prefab.clone(),
                table.fields.clone(),
                serde_json::to_string(row).unwrap_or_default(),
            );
            if !seen_rows.insert(key) {
                report.error(
                    file,
                    r_path,
                    "DUPLICATE_INSTANCE_ROW",
                    format!("duplicate instance row for prefab `{}`", table.prefab),
                );
                continue;
            }
            let mut entity = EntityDef {
                id: None,
                name: None,
                components: prefab.components.clone(),
            };
            for (c_idx, (col, cell)) in table.fields.iter().zip(row.iter()).enumerate() {
                if col == "id" && cell.as_u64() == Some(u64::MAX) {
                    report.error(
                        file,
                        format!("{r_path}.id"),
                        "ID_RESERVED",
                        format!(
                            "entity id {} is reserved by the automatic id allocator",
                            u64::MAX
                        ),
                    );
                    continue;
                }
                if let Err(msg) = apply_column(&mut entity, col, cell) {
                    report.error(
                        file,
                        format!("{r_path}[{c_idx}]"),
                        "INVALID_INSTANCE_VALUE",
                        msg,
                    );
                }
            }
            crate::validate::validate_entity(file, &r_path, &entity, report);
            if entity.id == Some(u64::MAX) {
                report.error(
                    file,
                    format!("{r_path}.id"),
                    "ID_RESERVED",
                    format!(
                        "entity id {} is reserved by the automatic id allocator",
                        u64::MAX
                    ),
                );
            }
            if let Some(id) = entity.id
                && !seen_ids.insert(id)
            {
                report.error(
                    file,
                    format!("{r_path}.id"),
                    "DUPLICATE_ID",
                    format!("entity id {id} is used more than once"),
                );
            }
            if entity.components.camera_2d.is_some() && std::mem::replace(&mut seen_camera, true) {
                report.error(
                    file,
                    format!("{r_path}.components.Camera2D"),
                    "DUPLICATE_CAMERA",
                    "at most one Camera2D is allowed",
                );
            }
            if entity.components.camera_3d.is_some() && std::mem::replace(&mut seen_camera_3d, true)
            {
                report.error(
                    file,
                    format!("{r_path}.components.Camera3D"),
                    "DUPLICATE_CAMERA",
                    "at most one Camera3D is allowed",
                );
            }
            if let Some(name) = &entity.name
                && !seen_names.insert(name.clone())
            {
                report.error(
                    file,
                    format!("{r_path}.name"),
                    "DUPLICATE_NAME",
                    format!("entity name {name:?} is used more than once"),
                );
            }
        }
    }
}

/// Deterministically expand [`Scene::instances`] into [`EntityDef`] rows.
pub fn expand_prefab_instances(scene: &Scene) -> Result<Vec<EntityDef>, String> {
    Ok(expand_prefab_instances_with_paths(scene)?
        .into_iter()
        .map(|(_, entity)| entity)
        .collect())
}
