use super::{WasmMemoryLimits, parse_wasm_memory_limits};

#[test]
fn parses_memory_section_with_and_without_max() {
    // Minimal wasm with memory section: count=1, flags=0x00, initial=17 pages
    let no_max = [
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic+version
        0x05, 0x03, 0x01, 0x00, 0x11, // Memory section
    ];
    assert_eq!(
        parse_wasm_memory_limits(&no_max),
        Some(WasmMemoryLimits {
            initial_bytes: 17 * 65_536,
            max_bytes: None,
        })
    );

    // count=1, flags=0x01, initial=256 pages (16 MiB), max=1024 pages (64 MiB)
    let with_max = [
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic+version
        0x05, 0x06, 0x01, 0x01, 0x80, 0x02, 0x80, 0x08, // Memory section
    ];
    assert_eq!(
        parse_wasm_memory_limits(&with_max),
        Some(WasmMemoryLimits {
            initial_bytes: 256 * 65_536,
            max_bytes: Some(1024 * 65_536),
        })
    );
}

#[test]
fn rejects_non_wasm_and_missing_section() {
    assert_eq!(parse_wasm_memory_limits(b"not-wasm"), None);
    let empty = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    assert_eq!(parse_wasm_memory_limits(&empty), None);
}
