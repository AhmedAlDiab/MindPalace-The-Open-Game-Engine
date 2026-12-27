//! Spine animation timeline and curve parser (v3.8 & v4.x).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use crate::bake_spine::parse::{
    AttachKey, Curve, ParsedAnimation, ScalarKey, Vec2Key, finite_field,
};

pub fn parse_animations(
    raw: Option<&Value>,
    bone_index: &HashMap<String, usize>,
    slot_index: &HashMap<String, usize>,
    warnings: &mut BTreeSet<String>,
) -> Result<BTreeMap<String, ParsedAnimation>, String> {
    let mut out = BTreeMap::new();
    let Some(map) = raw.and_then(Value::as_object) else {
        return Ok(out);
    };
    for (anim_name, anim_val) in map {
        let Some(anim_obj) = anim_val.as_object() else {
            continue;
        };
        for k in anim_obj.keys() {
            if !matches!(k.as_str(), "bones" | "slots") {
                warnings.insert(format!("unsupported animation track: {k}"));
            }
        }
        let mut parsed = ParsedAnimation::default();
        if let Some(bones_map) = anim_obj.get("bones").and_then(Value::as_object) {
            for (bname, btracks) in bones_map {
                let Some(&bidx) = bone_index.get(bname) else {
                    continue;
                };
                let Some(tobj) = btracks.as_object() else {
                    continue;
                };
                for (tk, tv) in tobj {
                    match tk.as_str() {
                        "rotate" => {
                            parsed
                                .rotate
                                .insert(bidx, parse_scalar_keys(tv, "angle", "value")?);
                        }
                        "translate" => {
                            parsed.translate.insert(bidx, parse_vec2_keys(tv, 0.0)?);
                        }
                        "scale" => {
                            parsed.scale.insert(bidx, parse_vec2_keys(tv, 1.0)?);
                        }
                        "shear" => {
                            warnings.insert("unsupported bone track: shear".to_owned());
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(slots_map) = anim_obj.get("slots").and_then(Value::as_object) {
            for (sname, stracks) in slots_map {
                let Some(&sidx) = slot_index.get(sname) else {
                    continue;
                };
                let Some(sobj) = stracks.as_object() else {
                    continue;
                };
                for tk in sobj.keys() {
                    if tk != "attachment" {
                        warnings.insert(format!("unsupported slot track: {tk}"));
                    }
                }
                if let Some(arr) = sobj.get("attachment").and_then(Value::as_array) {
                    let mut keys = Vec::with_capacity(arr.len());
                    for item in arr {
                        let obj = item.as_object().ok_or("attachment key must be object")?;
                        let time = parse_time(obj)?;
                        let name = obj.get("name").and_then(Value::as_str).map(str::to_owned);
                        keys.push(AttachKey { time, name });
                    }
                    parsed.attachment.insert(sidx, keys);
                }
            }
        }
        out.insert(anim_name.clone(), parsed);
    }
    Ok(out)
}

fn parse_time(obj: &serde_json::Map<String, Value>) -> Result<f32, String> {
    let time = finite_field(obj, "time", 0.0)?;
    if time < 0.0 {
        return Err(format!("negative keyframe time {time}"));
    }
    Ok(time)
}

fn parse_curve(obj: &serde_json::Map<String, Value>) -> Result<Curve, String> {
    let Some(curve) = obj.get("curve") else {
        return Ok(Curve::Linear);
    };
    if curve.as_str() == Some("stepped") {
        return Ok(Curve::Stepped);
    }
    if let Some(cx1) = curve.as_f64() {
        let cy1 = finite_field(obj, "c2", 0.0)?;
        let cx2 = finite_field(obj, "c3", 1.0)?;
        let cy2 = finite_field(obj, "c4", 1.0)?;
        let cx1 = cx1 as f32;
        if !cx1.is_finite() {
            return Err("non-finite Bezier curve control point".to_owned());
        }
        return Ok(Curve::Bezier([cx1, cy1, cx2, cy2]));
    }
    if let Some(arr) = curve.as_array() {
        let vals: Result<Vec<f32>, String> = arr
            .iter()
            .map(|v| {
                let f = v.as_f64().ok_or("curve array entry must be number")? as f32;
                if f.is_finite() {
                    Ok(f)
                } else {
                    Err("non-finite curve value".to_owned())
                }
            })
            .collect();
        let vals = vals?;
        if vals.len() == 4 {
            return Ok(Curve::Bezier([vals[0], vals[1], vals[2], vals[3]]));
        }
        if vals.len() == 8 {
            return Ok(Curve::Bezier2(
                [vals[0], vals[1], vals[2], vals[3]],
                [vals[4], vals[5], vals[6], vals[7]],
            ));
        }
    }
    Ok(Curve::Linear)
}

fn parse_scalar_keys(val: &Value, k_v3: &str, k_v4: &str) -> Result<Vec<ScalarKey>, String> {
    let Some(arr) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item.as_object().ok_or("rotate key must be object")?;
        let value = if obj.contains_key(k_v4) {
            finite_field(obj, k_v4, 0.0)?
        } else {
            finite_field(obj, k_v3, 0.0)?
        };
        keys.push(ScalarKey {
            time: parse_time(obj)?,
            value,
            curve: parse_curve(obj)?,
        });
    }
    Ok(keys)
}

fn parse_vec2_keys(val: &Value, default: f32) -> Result<Vec<Vec2Key>, String> {
    let Some(arr) = val.as_array() else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::with_capacity(arr.len());
    for item in arr {
        let obj = item.as_object().ok_or("vec2 key must be object")?;
        keys.push(Vec2Key {
            time: parse_time(obj)?,
            x: finite_field(obj, "x", default)?,
            y: finite_field(obj, "y", default)?,
            curve: parse_curve(obj)?,
        });
    }
    Ok(keys)
}
