//! Minimal host-only glTF 2.0 / GLB buffer & accessor decoder.

use std::path::{Component, Path};

use serde_json::Value;

const GLB_MAGIC: u32 = 0x4654_6C67;
const GLB_VERSION: u32 = 2;
const GLB_CHUNK_JSON: u32 = 0x4E4F_534A;
const GLB_CHUNK_BIN: u32 = 0x004E_4942;

/// Parsed glTF document and its resolved buffer byte arrays.
pub(crate) struct GltfDoc {
    pub(crate) json: Value,
    pub(crate) buffers: Vec<Vec<u8>>,
}

/// Reject absolute, rooted, drive-prefixed, or traversing URIs across all OSes.
pub(crate) fn is_safe_relative_uri(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    let bytes = raw.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if raw.starts_with('/') || raw.starts_with('\\') || has_drive {
        return false;
    }
    let path = Path::new(raw);
    if path.is_absolute() || path.has_root() {
        return false;
    }
    path.components().all(|c| {
        !matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn read_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let end = off
        .checked_add(4)
        .ok_or_else(|| "GLB offset overflow".to_owned())?;
    let s = bytes
        .get(off..end)
        .ok_or_else(|| "GLB truncated".to_owned())?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Parse a `.glb` or `.gltf` file into JSON + buffer bytes.
pub(crate) fn load_gltf(input: &Path) -> Result<GltfDoc, String> {
    let raw =
        std::fs::read(input).map_err(|e| format!("could not read {}: {e}", input.display()))?;
    let base_dir = input.parent().unwrap_or_else(|| Path::new("."));
    let is_glb = raw.len() >= 4 && read_u32(&raw, 0).ok() == Some(GLB_MAGIC);
    if is_glb {
        return parse_glb(&raw, base_dir);
    }
    let json: Value =
        serde_json::from_slice(&raw).map_err(|e| format!("invalid glTF JSON: {e}"))?;
    let buffers = resolve_buffers(&json, base_dir, None)?;
    Ok(GltfDoc { json, buffers })
}

fn parse_glb(raw: &[u8], base_dir: &Path) -> Result<GltfDoc, String> {
    if raw.len() < 12 {
        return Err("GLB header truncated".to_owned());
    }
    let version = read_u32(raw, 4)?;
    if version != GLB_VERSION {
        return Err(format!("unsupported GLB version {version} (expected 2)"));
    }
    let total_len = read_u32(raw, 8)? as usize;
    if total_len > raw.len() || total_len < 12 {
        return Err("GLB length exceeds file bytes".to_owned());
    }
    let mut off = 12usize;
    let mut json_bytes: Option<&[u8]> = None;
    let mut bin_bytes: Option<&[u8]> = None;
    while off < total_len {
        if off + 8 > total_len {
            return Err("GLB chunk header truncated".to_owned());
        }
        let chunk_len = read_u32(raw, off)? as usize;
        let chunk_type = read_u32(raw, off + 4)?;
        off += 8;
        let end = off
            .checked_add(chunk_len)
            .ok_or_else(|| "GLB chunk length overflow".to_owned())?;
        if end > total_len {
            return Err("GLB chunk exceeds total length".to_owned());
        }
        let data = &raw[off..end];
        if chunk_type == GLB_CHUNK_JSON && json_bytes.is_none() {
            json_bytes = Some(data);
        } else if chunk_type == GLB_CHUNK_BIN && bin_bytes.is_none() {
            bin_bytes = Some(data);
        }
        off = end;
    }
    let json_bytes = json_bytes.ok_or_else(|| "GLB missing JSON chunk".to_owned())?;
    let json: Value =
        serde_json::from_slice(json_bytes).map_err(|e| format!("invalid GLB JSON chunk: {e}"))?;
    let buffers = resolve_buffers(&json, base_dir, bin_bytes)?;
    Ok(GltfDoc { json, buffers })
}

fn resolve_buffers(
    json: &Value,
    base_dir: &Path,
    glb_bin: Option<&[u8]>,
) -> Result<Vec<Vec<u8>>, String> {
    let Some(arr) = json.get("buffers").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, buf) in arr.iter().enumerate() {
        let Some(uri) = buf.get("uri").and_then(Value::as_str) else {
            if idx == 0
                && let Some(bin) = glb_bin
            {
                out.push(bin.to_vec());
                continue;
            }
            return Err(format!("glTF buffer[{idx}] missing uri"));
        };
        if let Some(rest) = uri.strip_prefix("data:") {
            let Some((_, b64)) = rest.split_once(";base64,") else {
                return Err(format!("glTF buffer[{idx}] unsupported data URI"));
            };
            out.push(decode_base64(b64)?);
        } else {
            if !is_safe_relative_uri(uri) {
                return Err(format!(
                    "glTF buffer[{idx}] uri must be a safe relative path: {uri}"
                ));
            }
            let resolved = mp_platform::assets::resolve_within(base_dir, base_dir, uri)
                .map_err(|e| format!("glTF buffer[{idx}] escapes source directory: {e}"))?;
            let full = base_dir.join(resolved);
            let bytes =
                std::fs::read(&full).map_err(|e| format!("could not read buffer {uri}: {e}"))?;
            out.push(bytes);
        }
    }
    Ok(out)
}

/// Self-contained RFC 4648 base64 decoder (zero external crate dependencies).
pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(format!("invalid base64 byte: 0x{b:02x}")),
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("base64 length must be a multiple of 4".to_owned());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        } else if chunk[3] != b'=' {
            return Err("invalid base64 padding".to_owned());
        }
    }
    Ok(out)
}

pub(crate) struct AccessorSlice<'a> {
    pub(crate) data: &'a [u8],
    pub(crate) stride: usize,
    pub(crate) count: usize,
    pub(crate) component_type: u32,
    pub(crate) kind: &'a str,
}

impl<'a> AccessorSlice<'a> {
    pub(crate) fn elem(&self, index: usize) -> Result<&'a [u8], String> {
        let off = index
            .checked_mul(self.stride)
            .ok_or_else(|| "accessor offset overflow".to_owned())?;
        let end = off
            .checked_add(self.stride)
            .ok_or_else(|| "accessor end overflow".to_owned())?;
        self.data
            .get(off..end)
            .ok_or_else(|| "accessor element out of bounds".to_owned())
    }
}

pub(crate) fn accessor_slice(doc: &GltfDoc, index: usize) -> Result<AccessorSlice<'_>, String> {
    let acc = doc
        .json
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|a| a.get(index))
        .ok_or_else(|| format!("missing accessor[{index}]"))?;
    let bv_idx = acc
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("accessor[{index}] missing bufferView"))? as usize;
    let bv = doc
        .json
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|a| a.get(bv_idx))
        .ok_or_else(|| format!("missing bufferView[{bv_idx}]"))?;
    let buf_idx = bv
        .get("buffer")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("bufferView[{bv_idx}] missing buffer"))? as usize;
    let buf = doc
        .buffers
        .get(buf_idx)
        .ok_or_else(|| format!("missing buffer[{buf_idx}]"))?;
    let bv_off = bv.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let bv_len =
        bv.get("byteLength")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("bufferView[{bv_idx}] missing byteLength"))? as usize;
    let bv_end = bv_off
        .checked_add(bv_len)
        .ok_or_else(|| format!("bufferView[{bv_idx}] length overflow"))?;
    let view = buf
        .get(bv_off..bv_end)
        .ok_or_else(|| format!("bufferView[{bv_idx}] out of bounds"))?;

    let count = acc
        .get("count")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("accessor[{index}] missing count"))? as usize;
    let component_type =
        acc.get("componentType")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("accessor[{index}] missing componentType"))? as u32;
    let kind = acc
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("accessor[{index}] missing type"))?;
    let comp_size = match component_type {
        5120 | 5121 => 1usize,
        5122 | 5123 => 2usize,
        5125 | 5126 => 4usize,
        _ => return Err(format!("unsupported componentType {component_type}")),
    };
    let num_comp = match kind {
        "SCALAR" => 1usize,
        "VEC2" => 2usize,
        "VEC3" => 3usize,
        "VEC4" => 4usize,
        _ => return Err(format!("unsupported accessor type {kind}")),
    };
    let tight = comp_size * num_comp;
    let stride = bv
        .get("byteStride")
        .and_then(Value::as_u64)
        .map(|s| s as usize)
        .unwrap_or(tight);
    if stride < tight {
        return Err(format!(
            "bufferView[{bv_idx}] byteStride {stride} < {tight}"
        ));
    }
    let acc_off = acc.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let data = view
        .get(acc_off..)
        .ok_or_else(|| format!("accessor[{index}] byteOffset out of bounds"))?;
    if count > 0 {
        let needed = (count - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(tight))
            .ok_or_else(|| format!("accessor[{index}] size overflow"))?;
        if needed > data.len() {
            return Err(format!("accessor[{index}] exceeds bufferView bounds"));
        }
    }
    Ok(AccessorSlice {
        data,
        stride,
        count,
        component_type,
        kind,
    })
}
