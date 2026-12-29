//! Deterministic scene, entity, prefab, and asset-ref extractor for `mp graph`.

use std::collections::BTreeMap;

use serde_json::json;

use crate::graph_command::data_extract::{FileExtract, add_ref_edge, parent_dir};
use crate::graph_command::model::{GraphDiagnostic, GraphNode, data_edge};
use crate::graph_command::scan::{ScannedFile, normalize_lf};

/// Extract scene, entity, prefab, instance, and asset-ref graph records.
pub(crate) fn extract_scene(file: &ScannedFile, out: &mut FileExtract) -> bool {
    let rel = file.rel_path.as_str();
    let scene_id = format!("scene:{rel}");
    let scene_dir = parent_dir(rel);
    let Ok(raw) = std::fs::read(&file.abs_path) else {
        push_unparsed(rel, &scene_id, "could not read scene file", out);
        return false;
    };
    let lf = normalize_lf(&raw);
    let Ok(scene) = serde_json::from_slice::<mp_schema::Scene>(&lf) else {
        push_unparsed(rel, &scene_id, "invalid scene JSON", out);
        return false;
    };

    let rev = crate::scene_command::scene_rev(&lf);
    let meta = BTreeMap::from([
        ("entities".to_owned(), json!(scene.root_entities.len())),
        (
            "canvas".to_owned(),
            json!([scene.canvas.width, scene.canvas.height]),
        ),
        ("scene_rev".to_owned(), json!(rev)),
        ("prefabs".to_owned(), json!(scene.prefabs.len())),
        ("parsed".to_owned(), json!(true)),
    ]);
    out.nodes.push(GraphNode {
        id: scene_id.clone(),
        kind: "scene".to_owned(),
        name: scene.name.clone(),
        file: Some(rel.to_owned()),
        span: None,
        meta,
    });
    out.edges.push(data_edge(
        "contains",
        format!("file:{rel}"),
        Some(scene_id.clone()),
        scene_id.clone(),
        rel,
        Some("$".to_owned()),
    ));

    extract_entities(&scene, &scene_id, rel, scene_dir, out);
    extract_prefabs(&scene, &scene_id, rel, scene_dir, out);
    for (t_idx, table) in scene.instances.iter().enumerate() {
        let target_id = scene
            .prefabs
            .contains_key(&table.prefab)
            .then(|| format!("prefab:{rel}#{}", table.prefab));
        out.edges.push(data_edge(
            "instantiates",
            scene_id.clone(),
            target_id,
            table.prefab.clone(),
            rel,
            Some(format!("$.instances[{t_idx}].prefab")),
        ));
    }
    if let Some(ui) = &scene.ui {
        walk_ui_assets(&scene_id, rel, scene_dir, "$", &ui.root, out);
    }
    true
}

fn push_unparsed(rel: &str, scene_id: &str, msg: &str, out: &mut FileExtract) {
    out.diagnostics.push(GraphDiagnostic {
        file: rel.to_owned(),
        code: "GRAPH_PARSE_FAILED".to_owned(),
        message: msg.to_owned(),
    });
    out.nodes.push(GraphNode {
        id: scene_id.to_owned(),
        kind: "scene".to_owned(),
        name: rel.rsplit('/').next().unwrap_or(rel).to_owned(),
        file: Some(rel.to_owned()),
        span: None,
        meta: BTreeMap::from([("parsed".to_owned(), json!(false))]),
    });
}

fn extract_entities(
    scene: &mp_schema::Scene,
    scene_id: &str,
    rel: &str,
    scene_dir: &str,
    out: &mut FileExtract,
) {
    let ids = mp_schema::assign_ids(&scene.root_entities);
    for (idx, (entity_id, entity)) in ids.into_iter().zip(&scene.root_entities).enumerate() {
        let label = entity
            .name
            .clone()
            .unwrap_or_else(|| format!("id_{entity_id}"));
        let eid = format!("entity:{rel}#{label}");
        let comps = component_names(&entity.components);
        let ptr = format!("$.root_entities[{idx}]");
        out.nodes.push(GraphNode {
            id: eid.clone(),
            kind: "entity".to_owned(),
            name: label,
            file: Some(rel.to_owned()),
            span: None,
            meta: BTreeMap::from([
                ("entity_id".to_owned(), json!(entity_id)),
                ("components".to_owned(), json!(comps.len())),
            ]),
        });
        out.edges.push(data_edge(
            "contains",
            scene_id.to_owned(),
            Some(eid.clone()),
            eid.clone(),
            rel,
            Some(ptr.clone()),
        ));
        for comp in comps {
            *out.component_usages.entry(comp.to_owned()).or_default() += 1;
            out.edges.push(data_edge(
                "uses_component",
                eid.clone(),
                Some(format!("component:{comp}")),
                comp.to_owned(),
                rel,
                Some(format!("{ptr}.components.{comp}")),
            ));
        }
        extract_component_assets(&eid, rel, scene_dir, &ptr, &entity.components, out);
    }
}

fn extract_prefabs(
    scene: &mp_schema::Scene,
    scene_id: &str,
    rel: &str,
    scene_dir: &str,
    out: &mut FileExtract,
) {
    for (pname, prefab) in &scene.prefabs {
        let pid = format!("prefab:{rel}#{pname}");
        let ptr = format!("$.prefabs.{pname}");
        let comps = component_names(&prefab.components);
        out.nodes.push(GraphNode {
            id: pid.clone(),
            kind: "prefab".to_owned(),
            name: pname.clone(),
            file: Some(rel.to_owned()),
            span: None,
            meta: BTreeMap::from([("components".to_owned(), json!(comps.len()))]),
        });
        out.edges.push(data_edge(
            "contains",
            scene_id.to_owned(),
            Some(pid.clone()),
            pid.clone(),
            rel,
            Some(ptr.clone()),
        ));
        for comp in comps {
            *out.component_usages.entry(comp.to_owned()).or_default() += 1;
            for kind in ["contains", "uses_component"] {
                out.edges.push(data_edge(
                    kind,
                    pid.clone(),
                    Some(format!("component:{comp}")),
                    comp.to_owned(),
                    rel,
                    Some(format!("{ptr}.components.{comp}")),
                ));
            }
        }
        extract_component_assets(&pid, rel, scene_dir, &ptr, &prefab.components, out);
    }
}

fn extract_component_assets(
    owner: &str,
    file_rel: &str,
    scene_dir: &str,
    ptr: &str,
    c: &mp_schema::Components,
    out: &mut FileExtract,
) {
    let refs = [
        (
            c.sprite_renderer.as_ref().map(|s| s.atlas.as_str()),
            "SpriteRenderer.atlas",
        ),
        (
            c.nine_slice.as_ref().map(|n| n.atlas.as_str()),
            "NineSlice.atlas",
        ),
        (
            c.text_msdf.as_ref().map(|t| t.font.as_str()),
            "TextMsdf.font",
        ),
        (
            c.material_2d.as_ref().map(|m| m.shader.as_str()),
            "Material2d.shader",
        ),
    ];
    for (asset, field) in refs {
        if let Some(target) = asset {
            add_ref_edge(
                owner,
                file_rel,
                scene_dir,
                target,
                "asset",
                &format!("{ptr}.components.{field}"),
                out,
            );
        }
    }
}

fn walk_ui_assets(
    scene_id: &str,
    file_rel: &str,
    scene_dir: &str,
    ptr: &str,
    widget: &mp_schema::WidgetDef,
    out: &mut FileExtract,
) {
    use mp_schema::WidgetDef;
    let children: &[WidgetDef] = match widget {
        WidgetDef::Stack(s) => &s.children,
        WidgetDef::Scroll(s) => &s.children,
        WidgetDef::Modal(m) => &m.children,
        WidgetDef::GridLayout(g) => &g.children,
        WidgetDef::Image(img) => {
            if let Some(atlas) = img.atlas.as_deref() {
                add_ref_edge(scene_id, file_rel, scene_dir, atlas, "asset", ptr, out);
            }
            return;
        }
        _ => return,
    };
    for (i, child) in children.iter().enumerate() {
        walk_ui_assets(
            scene_id,
            file_rel,
            scene_dir,
            &format!("{ptr}.children[{i}]"),
            child,
            out,
        );
    }
}

fn component_names(c: &mp_schema::Components) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (present, label) in [
        (c.parent.is_some(), "Parent"),
        (c.transform.is_some(), "Transform"),
        (c.camera_2d.is_some(), "Camera2D"),
        (c.shape_sdf.is_some(), "ShapeSdf"),
        (c.sprite_renderer.is_some(), "SpriteRenderer"),
        (c.nine_slice.is_some(), "NineSlice"),
        (c.text_msdf.is_some(), "TextMsdf"),
        (c.screen_space.is_some(), "ScreenSpace"),
        (c.collider.is_some(), "Collider2d"),
        (c.tilemap.is_some(), "Tilemap"),
        (c.material_2d.is_some(), "Material2d"),
        (c.visible.is_some(), "Visible"),
        (c.mesh_3d.is_some(), "Mesh3D"),
        (c.camera_3d.is_some(), "Camera3D"),
        (c.custom.is_some(), "Custom"),
    ] {
        if present {
            names.push(label);
        }
    }
    names.sort_unstable();
    names
}
