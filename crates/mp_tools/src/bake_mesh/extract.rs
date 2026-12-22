//! Primitive attribute readers and material extraction for glTF 2.0 baking.

use serde_json::Value;

use super::gltf::{GltfDoc, accessor_slice};

pub(super) fn read_f32(b: &[u8], off: usize, label: &str) -> Result<f32, String> {
    let v = f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
    if !v.is_finite() {
        return Err(format!("{label} contains non-finite float"));
    }
    Ok(v)
}

pub(super) fn read_vec3(doc: &GltfDoc, acc: usize, label: &str) -> Result<Vec<[f32; 3]>, String> {
    let s = accessor_slice(doc, acc)?;
    if s.kind != "VEC3" || s.component_type != 5126 {
        return Err(format!("{label} must be VEC3 float (5126)"));
    }
    let mut out = Vec::with_capacity(s.count);
    for i in 0..s.count {
        let e = s.elem(i)?;
        out.push([
            read_f32(e, 0, label)?,
            read_f32(e, 4, label)?,
            read_f32(e, 8, label)?,
        ]);
    }
    Ok(out)
}

pub(super) fn read_vec2(doc: &GltfDoc, acc: usize, label: &str) -> Result<Vec<[f32; 2]>, String> {
    let s = accessor_slice(doc, acc)?;
    if s.kind != "VEC2" || s.component_type != 5126 {
        return Err(format!("{label} must be VEC2 float (5126)"));
    }
    let mut out = Vec::with_capacity(s.count);
    for i in 0..s.count {
        let e = s.elem(i)?;
        out.push([read_f32(e, 0, label)?, read_f32(e, 4, label)?]);
    }
    Ok(out)
}

pub(super) fn read_colors(doc: &GltfDoc, acc: usize) -> Result<Vec<[u8; 4]>, String> {
    let s = accessor_slice(doc, acc)?;
    let n = match s.kind {
        "VEC3" => 3usize,
        "VEC4" => 4usize,
        _ => return Err("COLOR_0 must be VEC3 or VEC4".to_owned()),
    };
    let mut out = Vec::with_capacity(s.count);
    for i in 0..s.count {
        let e = s.elem(i)?;
        let mut c = [255u8; 4];
        for (k, slot) in c.iter_mut().take(n).enumerate() {
            *slot = match s.component_type {
                5121 => e[k],
                5123 => (u16::from_le_bytes([e[k * 2], e[k * 2 + 1]]) >> 8) as u8,
                5126 => {
                    let f = read_f32(e, k * 4, "COLOR_0")?;
                    (f.clamp(0.0, 1.0) * 255.0).round() as u8
                }
                t => return Err(format!("unsupported COLOR_0 componentType {t}")),
            };
        }
        out.push(c);
    }
    Ok(out)
}

pub(super) fn read_indices(doc: &GltfDoc, acc: usize, vcount: usize) -> Result<Vec<u32>, String> {
    let s = accessor_slice(doc, acc)?;
    if s.kind != "SCALAR" {
        return Err("indices accessor must be SCALAR".to_owned());
    }
    let mut out = Vec::with_capacity(s.count);
    for i in 0..s.count {
        let e = s.elem(i)?;
        let idx = match s.component_type {
            5121 => u32::from(e[0]),
            5123 => u32::from(u16::from_le_bytes([e[0], e[1]])),
            5125 => u32::from_le_bytes([e[0], e[1], e[2], e[3]]),
            t => return Err(format!("unsupported indices componentType {t}")),
        };
        if idx as usize >= vcount {
            return Err(format!("index {idx} out of bounds for {vcount} vertices"));
        }
        out.push(idx);
    }
    Ok(out)
}

pub(super) fn compute_flat_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (
            positions[tri[0] as usize],
            positions[tri[1] as usize],
            positions[tri[2] as usize],
        );
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let unit = if len > 1e-8 && len.is_finite() {
            [n[0] / len, n[1] / len, n[2] / len]
        } else {
            [0.0, 1.0, 0.0]
        };
        for &i in tri {
            normals[i as usize] = unit;
        }
    }
    normals
}

pub(super) fn compute_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

pub(super) fn extract_material(
    doc: &GltfDoc,
    material_index: Option<usize>,
) -> ([f32; 4], Option<String>) {
    let mat = material_index.and_then(|idx| {
        doc.json
            .get("materials")
            .and_then(Value::as_array)
            .and_then(|m| m.get(idx))
    });
    let pbr = mat.and_then(|m| m.get("pbrMetallicRoughness"));
    let base_color = pbr
        .and_then(|p| p.get("baseColorFactor"))
        .and_then(Value::as_array)
        .and_then(|a| {
            if a.len() == 4 {
                Some([
                    a[0].as_f64()? as f32,
                    a[1].as_f64()? as f32,
                    a[2].as_f64()? as f32,
                    a[3].as_f64()? as f32,
                ])
            } else {
                None
            }
        })
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let tex_ref = pbr
        .and_then(|p| p.get("baseColorTexture"))
        .and_then(|t| t.get("index"))
        .and_then(Value::as_u64)
        .and_then(|i| doc.json.get("textures")?.as_array()?.get(i as usize))
        .and_then(|t| t.get("source"))
        .and_then(Value::as_u64)
        .and_then(|i| doc.json.get("images")?.as_array()?.get(i as usize))
        .and_then(|img| img.get("uri"))
        .and_then(Value::as_str)
        .filter(|u| !u.starts_with("data:"))
        .map(str::to_owned);
    (base_color, tex_ref)
}
