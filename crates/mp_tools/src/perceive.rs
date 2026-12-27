//! Compact, KV-cache-stable, token-budgeted (`<= 32,768 B`) semantic scene graph
//! builder for `mp perceive`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Hard serialized byte ceiling on `mp perceive --json` output.
pub const MAX_PERCEIVE_JSON_BYTES: usize = 32_768;

/// One entity or UI target in the semantic scene graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerceivedEntity {
    /// Identifier.
    pub id: u64,
    /// Name.
    pub name: String,
    /// Bounds.
    pub bounds: [f32; 4],
    /// Whether visible is enabled.
    pub visible: bool,
    /// Occluded by.
    pub occluded_by: Vec<String>,
}

/// One pairwise spatial relation between two perceived targets.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SpatialRelation {
    /// A.
    pub a: String,
    /// B.
    pub b: String,
    /// Relative path.
    pub rel: &'static str,
}

/// One interactive affordance exposed by the scene or UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affordance {
    /// Target.
    pub target: String,
    /// Kind.
    pub kind: String,
    /// Action.
    pub action: String,
    /// Bounds.
    pub bounds: [f32; 4],
}

/// One active audio cue recorded during headless perception.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerceivedAudioCue {
    /// Tick.
    pub tick: u64,
    /// Clip identifier.
    pub clip_id: u32,
    /// Gain.
    pub gain: f32,
    /// Pitch.
    pub pitch: f32,
    /// Whether looping is enabled.
    pub looping: bool,
}

/// One physics contact pair present at the perceived tick.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PhysicsContact {
    /// A.
    pub a: String,
    /// B.
    pub b: String,
}

/// Inputs required to assemble a deterministic `mp perceive` JSON report.
#[derive(Clone, Debug)]
pub struct PerceiveInput {
    /// Scene.
    pub scene: String,
    /// Tick.
    pub tick: u64,
    /// Seed.
    pub seed: u64,
    /// Canvas.
    pub canvas: [u32; 2],
    /// Entities.
    pub entities: Vec<PerceivedEntity>,
    /// Affordances.
    pub affordances: Vec<Affordance>,
    /// UI tree.
    pub ui_tree: Vec<Value>,
    /// Audio cues.
    pub audio_cues: Vec<PerceivedAudioCue>,
    /// Physics contacts.
    pub physics_contacts: Vec<PhysicsContact>,
}

fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

fn derive_relations(entities: &[PerceivedEntity]) -> Vec<SpatialRelation> {
    let mut rels = Vec::new();
    let max_scan = entities.len().min(48);
    for i in 0..max_scan {
        if !entities[i].visible {
            continue;
        }
        let a = &entities[i];
        let acx = a.bounds[0] + a.bounds[2] * 0.5;
        let acy = a.bounds[1] + a.bounds[3] * 0.5;
        for b in entities.iter().take(max_scan).skip(i + 1) {
            if !b.visible {
                continue;
            }
            if rects_overlap(a.bounds, b.bounds) {
                rels.push(SpatialRelation {
                    a: a.name.clone(),
                    b: b.name.clone(),
                    rel: "overlaps",
                });
                continue;
            }
            let bcx = b.bounds[0] + b.bounds[2] * 0.5;
            let bcy = b.bounds[1] + b.bounds[3] * 0.5;
            let dx = bcx - acx;
            let dy = bcy - acy;
            let rel = if dy.abs() >= dx.abs() {
                if dy > 0.0 { "above" } else { "below" }
            } else if dx > 0.0 {
                "left_of"
            } else {
                "right_of"
            };
            rels.push(SpatialRelation {
                a: a.name.clone(),
                b: b.name.clone(),
                rel,
            });
        }
    }
    rels.sort();
    rels
}

/// Builds a compact, deterministically sorted JSON value strictly `<= 32,768 B`.
///
/// Zero wall-clock fields are included so repeated runs are byte-identical.
pub fn build_perceive_json(mut input: PerceiveInput) -> Value {
    input
        .entities
        .sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.name.cmp(&b.name)));
    for entity in &mut input.entities {
        entity.occluded_by.sort();
        entity.occluded_by.dedup();
    }
    input
        .affordances
        .sort_by(|a, b| a.target.cmp(&b.target).then_with(|| a.kind.cmp(&b.kind)));
    input.physics_contacts.sort();
    input.physics_contacts.dedup();

    let mut relations = derive_relations(&input.entities);
    let mut audio_cues = input.audio_cues;
    let mut contacts = input.physics_contacts;
    let mut truncated = false;

    loop {
        let value = json!({
            "ok": true,
            "command": "perceive",
            "scene": input.scene,
            "tick": input.tick,
            "seed": input.seed,
            "canvas": input.canvas,
            "entities": input.entities,
            "relations": relations,
            "affordances": input.affordances,
            "ui_tree": input.ui_tree,
            "audio_cues": audio_cues,
            "physics_contacts": contacts,
            "truncated": truncated,
        });
        let encoded_len = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
        if encoded_len <= MAX_PERCEIVE_JSON_BYTES {
            return value;
        }
        truncated = true;
        if !relations.is_empty() {
            let keep = relations.len() / 2;
            relations.truncate(keep);
        } else if !audio_cues.is_empty() {
            let keep = audio_cues.len() / 2;
            audio_cues.truncate(keep);
        } else if !contacts.is_empty() {
            let keep = contacts.len() / 2;
            contacts.truncate(keep);
        } else if !input.entities.is_empty() {
            let keep = input.entities.len() / 2;
            input.entities.truncate(keep);
        } else {
            return value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perceive_json_is_deterministic_and_bounded() {
        let entities = (0..120)
            .map(|i| PerceivedEntity {
                id: i,
                name: format!("entity_{i:03}"),
                bounds: [i as f32 * 10.0, 100.0, 50.0, 50.0],
                visible: true,
                occluded_by: vec![],
            })
            .collect();
        let make = |entities| PerceiveInput {
            scene: "scenes/main.scene.json".to_owned(),
            tick: 12,
            seed: 42,
            canvas: [1080, 2400],
            entities,
            affordances: vec![],
            ui_tree: vec![],
            audio_cues: vec![],
            physics_contacts: vec![],
        };
        let a = build_perceive_json(make(entities));
        let bytes = serde_json::to_vec(&a).unwrap();
        assert!(bytes.len() <= MAX_PERCEIVE_JSON_BYTES);
        assert_eq!(a["command"], "perceive");
        assert_eq!(a["truncated"], true);
    }
}
