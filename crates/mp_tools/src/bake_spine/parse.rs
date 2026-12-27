//! Strict Spine JSON (v3.8 & v4.x) parser with cycle and finiteness checks.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use crate::bake_spine::parse_anim::parse_animations;

#[derive(Clone, Debug)]
/// Parsed spine.
pub struct ParsedSpine {
    /// Skeleton name.
    pub skeleton_name: String,
    /// Bones.
    pub bones: Vec<BoneSetup>,
    /// Bone order.
    pub bone_order: Vec<usize>,
    /// Slots.
    pub slots: Vec<SlotSetup>,
    /// Animations.
    pub animations: BTreeMap<String, ParsedAnimation>,
    /// Warnings.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
/// Bone setup.
pub struct BoneSetup {
    /// Name.
    pub name: String,
    /// Parent.
    pub parent: Option<usize>,
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Rotation in degrees.
    pub rot_deg: f32,
    /// Scale X.
    pub scale_x: f32,
    /// Scale Y.
    pub scale_y: f32,
}

#[derive(Clone, Debug)]
/// Slot setup.
pub struct SlotSetup {
    /// Name.
    pub name: String,
    /// Bone.
    pub bone: usize,
    /// Attachment.
    pub attachment: Option<String>,
}

#[derive(Clone, Debug, Default)]
/// Parsed animation.
pub struct ParsedAnimation {
    /// Rotate.
    pub rotate: HashMap<usize, Vec<ScalarKey>>,
    /// Translate.
    pub translate: HashMap<usize, Vec<Vec2Key>>,
    /// Scale.
    pub scale: HashMap<usize, Vec<Vec2Key>>,
    /// Attachment.
    pub attachment: HashMap<usize, Vec<AttachKey>>,
}

#[derive(Clone, Copy, Debug)]
/// Curve enumeration.
pub enum Curve {
    /// Linear variant.
    Linear,
    /// Stepped variant.
    Stepped,
    /// Bezier variant.
    Bezier([f32; 4]),
    /// Bezier2 variant.
    Bezier2([f32; 4], [f32; 4]),
}

#[derive(Clone, Copy, Debug)]
/// Scalar key.
pub struct ScalarKey {
    /// Time.
    pub time: f32,
    /// Value.
    pub value: f32,
    /// Curve.
    pub curve: Curve,
}

#[derive(Clone, Copy, Debug)]
/// 2D vector key.
pub struct Vec2Key {
    /// Time.
    pub time: f32,
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Curve.
    pub curve: Curve,
}

#[derive(Clone, Debug)]
/// Attach key.
pub struct AttachKey {
    /// Time.
    pub time: f32,
    /// Name.
    pub name: Option<String>,
}

/// Parse spine JSON.
pub fn parse_spine_json(text: &str) -> Result<ParsedSpine, String> {
    let root: Value =
        serde_json::from_str(text).map_err(|err| format!("invalid Spine JSON: {err}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| "Spine JSON root must be an object".to_owned())?;

    let mut warnings = BTreeSet::new();
    for key in ["ik", "transform", "path", "physics", "events"] {
        if obj.get(key).is_some_and(|v| !is_empty_container(v)) {
            warnings.insert(format!("unsupported top-level Spine section: {key}"));
        }
    }

    let skeleton_name = obj
        .get("skeleton")
        .and_then(|s| s.get("spine"))
        .and_then(Value::as_str)
        .unwrap_or("spine")
        .to_owned();

    let (bones, bone_index, bone_order) = parse_bones(obj.get("bones"))?;
    let (slots, slot_index) = parse_slots(obj.get("slots"), &bone_index)?;
    inspect_skins(obj.get("skins"), &mut warnings);
    let animations = parse_animations(
        obj.get("animations"),
        &bone_index,
        &slot_index,
        &mut warnings,
    )?;

    Ok(ParsedSpine {
        skeleton_name,
        bones,
        bone_order,
        slots,
        animations,
        warnings: warnings.into_iter().collect(),
    })
}

fn is_empty_container(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object(m) => m.is_empty(),
        Value::Null => true,
        _ => false,
    }
}

pub(crate) fn finite_field(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    default: f32,
) -> Result<f32, String> {
    let Some(val) = obj.get(key) else {
        return Ok(default);
    };
    let num = val
        .as_f64()
        .ok_or_else(|| format!("field '{key}' must be a finite number"))? as f32;
    if !num.is_finite() {
        return Err(format!("field '{key}' is non-finite"));
    }
    Ok(num)
}

type ParsedBones = (Vec<BoneSetup>, HashMap<String, usize>, Vec<usize>);

fn parse_bones(raw: Option<&Value>) -> Result<ParsedBones, String> {
    let list = raw
        .and_then(Value::as_array)
        .ok_or_else(|| "Spine JSON missing 'bones' array".to_owned())?;
    let mut name_to_idx = HashMap::new();
    let mut parent_names: Vec<Option<String>> = Vec::with_capacity(list.len());
    let mut bones = Vec::with_capacity(list.len());

    for (idx, item) in list.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("bones[{idx}] must be an object"))?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("bones[{idx}] missing 'name'"))?
            .to_owned();
        if name_to_idx.insert(name.clone(), idx).is_some() {
            return Err(format!("duplicate bone name '{name}'"));
        }
        let parent = obj.get("parent").and_then(Value::as_str).map(str::to_owned);
        parent_names.push(parent);
        bones.push(BoneSetup {
            name,
            parent: None,
            x: finite_field(obj, "x", 0.0)?,
            y: finite_field(obj, "y", 0.0)?,
            rot_deg: finite_field(obj, "rotation", 0.0)?,
            scale_x: finite_field(obj, "scaleX", 1.0)?,
            scale_y: finite_field(obj, "scaleY", 1.0)?,
        });
    }

    for (idx, parent_name) in parent_names.into_iter().enumerate() {
        if let Some(pname) = parent_name {
            let pidx = *name_to_idx.get(&pname).ok_or_else(|| {
                format!(
                    "bone '{}' references missing parent '{pname}'",
                    bones[idx].name
                )
            })?;
            if pidx == idx {
                return Err(format!("bone '{}' cannot parent itself", bones[idx].name));
            }
            bones[idx].parent = Some(pidx);
        }
    }

    let mut state = vec![0u8; bones.len()];
    let mut order = Vec::with_capacity(bones.len());
    for i in 0..bones.len() {
        visit_bone(i, &bones, &mut state, &mut order)?;
    }
    Ok((bones, name_to_idx, order))
}

fn visit_bone(
    idx: usize,
    bones: &[BoneSetup],
    state: &mut [u8],
    order: &mut Vec<usize>,
) -> Result<(), String> {
    if state[idx] == 2 {
        return Ok(());
    }
    if state[idx] == 1 {
        return Err(format!(
            "cyclic bone hierarchy involving '{}'",
            bones[idx].name
        ));
    }
    state[idx] = 1;
    if let Some(parent) = bones[idx].parent {
        visit_bone(parent, bones, state, order)?;
    }
    state[idx] = 2;
    order.push(idx);
    Ok(())
}

fn parse_slots(
    raw: Option<&Value>,
    bone_index: &HashMap<String, usize>,
) -> Result<(Vec<SlotSetup>, HashMap<String, usize>), String> {
    let Some(list) = raw.and_then(Value::as_array) else {
        return Ok((Vec::new(), HashMap::new()));
    };
    let mut slots = Vec::with_capacity(list.len());
    let mut slot_index = HashMap::new();
    for (idx, item) in list.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("slots[{idx}] must be an object"))?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("slots[{idx}] missing 'name'"))?
            .to_owned();
        let bone_name = obj
            .get("bone")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("slots[{idx}] missing 'bone'"))?;
        let bone = *bone_index
            .get(bone_name)
            .ok_or_else(|| format!("slot '{name}' references missing bone '{bone_name}'"))?;
        let attachment = obj
            .get("attachment")
            .and_then(Value::as_str)
            .map(str::to_owned);
        slot_index.insert(name.clone(), idx);
        slots.push(SlotSetup {
            name,
            bone,
            attachment,
        });
    }
    Ok((slots, slot_index))
}

fn inspect_skins(raw: Option<&Value>, warnings: &mut BTreeSet<String>) {
    let Some(skins) = raw else { return };
    let scan = |atts: &serde_json::Map<String, Value>, warnings: &mut BTreeSet<String>| {
        for slot_val in atts.values() {
            if let Some(slot_map) = slot_val.as_object() {
                for att in slot_map.values() {
                    if matches!(
                        att.get("type").and_then(Value::as_str),
                        Some("mesh" | "linkedmesh" | "clipping" | "path")
                    ) {
                        warnings.insert(
                            "unsupported attachment type (flattened as transform-only)".to_owned(),
                        );
                    }
                }
            }
        }
    };
    if let Some(arr) = skins.as_array() {
        for skin in arr {
            if let Some(atts) = skin.get("attachments").and_then(Value::as_object) {
                scan(atts, warnings);
            }
        }
    } else if let Some(obj) = skins.as_object() {
        for skin in obj.values() {
            if let Some(atts) = skin.as_object() {
                scan(atts, warnings);
            }
        }
    }
}
