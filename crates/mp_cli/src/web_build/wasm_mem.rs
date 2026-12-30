//! Pure-Rust WebAssembly Memory section (section ID 5) limits parser.

/// Initial and optional maximum linear memory sizes in bytes (64 KiB pages).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WasmMemoryLimits {
    pub(crate) initial_bytes: u64,
    pub(crate) max_bytes: Option<u64>,
}

const WASM_PAGE_BYTES: u64 = 65_536;
const WASM_MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
/// Soft warning threshold for initial WASM linear memory (`64 MiB`).
pub(crate) const WASM_INITIAL_MEM_WARN_BYTES: u64 = 64 * 1024 * 1024;

/// Parse the first memory entry's initial/max limits from a WebAssembly binary.
pub(crate) fn parse_wasm_memory_limits(bytes: &[u8]) -> Option<WasmMemoryLimits> {
    if bytes.len() < WASM_MAGIC.len() || bytes[..8] != WASM_MAGIC {
        return None;
    }
    let mut pos = 8usize;
    while pos < bytes.len() {
        let section_id = *bytes.get(pos)?;
        pos += 1;
        let section_len = read_u32_leb(bytes, &mut pos)? as usize;
        let end = pos.checked_add(section_len)?;
        if end > bytes.len() {
            return None;
        }
        if section_id == 5 {
            let mut sp = pos;
            let count = read_u32_leb(bytes, &mut sp)?;
            if count == 0 || sp >= end {
                return None;
            }
            let flags = *bytes.get(sp)?;
            sp += 1;
            let initial_pages = read_u32_leb(bytes, &mut sp)?;
            let max_pages = if (flags & 0x01) != 0 {
                Some(read_u32_leb(bytes, &mut sp)?)
            } else {
                None
            };
            return Some(WasmMemoryLimits {
                initial_bytes: u64::from(initial_pages).saturating_mul(WASM_PAGE_BYTES),
                max_bytes: max_pages.map(|p| u64::from(p).saturating_mul(WASM_PAGE_BYTES)),
            });
        }
        pos = end;
    }
    None
}

fn read_u32_leb(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        result |= u32::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

#[cfg(test)]
#[path = "wasm_mem_tests.rs"]
mod tests;
