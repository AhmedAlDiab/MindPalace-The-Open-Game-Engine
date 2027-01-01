use super::*;

fn fixture(n: usize, noisy: bool) -> Vec<u8> {
    let mut bytes = vec![0x61; n];
    let mut state = 0x1234_5678u32;
    if noisy {
        for byte in &mut bytes {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
    }
    bytes[..8].copy_from_slice(MAGIC);
    bytes
}

fn stored_gzip(bytes: &[u8]) -> Vec<u8> {
    let len = u16::try_from(bytes.len()).unwrap();
    let mut gzip = HEADER.to_vec();
    gzip.push(1);
    gzip.extend_from_slice(&len.to_le_bytes());
    gzip.extend_from_slice(&(!len).to_le_bytes());
    gzip.extend_from_slice(bytes);
    gzip.extend_from_slice(&crc32(bytes).to_le_bytes());
    gzip.extend_from_slice(&u32::from(len).to_le_bytes());
    gzip
}

#[test]
fn minimum_wasm_roundtrips_with_exact_deterministic_header() {
    let gzip = encode(MAGIC).unwrap();
    assert_eq!(&gzip[..10], &HEADER);
    assert_eq!(gzip, encode(MAGIC).unwrap());
    assert_eq!(decode(&gzip, 8).unwrap(), MAGIC);
    assert_eq!(&gzip[gzip.len() - 4..], &8u32.to_le_bytes());
}

#[test]
fn repetitive_wasm_compresses_below_four_kibibytes() {
    let wasm = fixture(64 * 1024, false);
    let gzip = encode(&wasm).unwrap();
    assert!(gzip.len() < 4096, "{}", gzip.len());
    assert_eq!(gzip, encode(&wasm).unwrap());
    assert_eq!(decode(&gzip, wasm.len()).unwrap(), wasm);
}

#[test]
fn deterministic_noise_roundtrips_around_block_boundaries() {
    for n in [8191, 8192, 8193, 32767, 32768, 32769] {
        let wasm = fixture(n, true);
        let gzip = encode(&wasm).unwrap();
        assert_eq!(gzip, encode(&wasm).unwrap());
        assert_eq!(decode(&gzip, n).unwrap(), wasm);
    }
}

#[test]
fn exact_cap_succeeds_and_one_under_fails() {
    for n in [8, 8192, 32768, 65536] {
        let wasm = fixture(n, false);
        let gzip = encode(&wasm).unwrap();
        assert_eq!(decode(&gzip, n).unwrap(), wasm);
        assert!(decode(&gzip, n - 1).is_err());
        assert!(decode(&gzip, 0).is_err());
    }
}

#[test]
fn rejects_header_crc_and_isize_mutations() {
    let wasm = fixture(8192, true);
    let gzip = encode(&wasm).unwrap();
    for index in (0..10).chain(gzip.len() - 8..gzip.len()) {
        let mut broken = gzip.clone();
        broken[index] ^= 1;
        assert!(decode(&broken, wasm.len()).is_err(), "index={index}");
    }
}

#[test]
fn rejects_bad_wasm_magic_and_short_inputs() {
    for n in 0..8 {
        assert!(encode(&MAGIC[..n]).is_err());
    }
    for index in 0..8 {
        let mut wasm = fixture(64, false);
        wasm[index] ^= 1;
        assert!(encode(&wasm).is_err());
        let gzip = stored_gzip(&wasm);
        assert!(decode(&gzip, wasm.len()).is_err());
    }
}

#[test]
fn rejects_every_truncated_prefix() {
    let gzip = encode(&fixture(256, false)).unwrap();
    for n in 0..gzip.len() {
        assert!(decode(&gzip[..n], 256).is_err(), "prefix={n}");
    }
}

#[test]
fn rejects_tiny_forged_isize_with_larger_expansion() {
    let mut gzip = encode(&fixture(65536, false)).unwrap();
    let trailer = gzip.len() - 4;
    for n in [0u32, 7, 8, 9, 64] {
        gzip[trailer..].copy_from_slice(&n.to_le_bytes());
        assert!(decode(&gzip, 65536).is_err(), "isize={n}");
    }
}

#[test]
fn rejects_trailing_compressed_bytes_and_concatenated_members() {
    let gzip = encode(&fixture(8192, false)).unwrap();
    for extra in [&[0u8][..], &[3, 0][..], &[1, 2, 3, 4][..]] {
        let trailer = gzip.len() - 8;
        let mut broken = gzip[..trailer].to_vec();
        broken.extend_from_slice(extra);
        broken.extend_from_slice(&gzip[trailer..]);
        assert!(decode(&broken, 8192).is_err());
    }
    let mut concatenated = gzip.clone();
    concatenated.extend_from_slice(&gzip);
    assert!(decode(&concatenated, 16384).is_err());
    let mut trailing = gzip;
    trailing.push(0);
    assert!(decode(&trailing, 8192).is_err());
}

#[test]
fn rejects_noncanonical_framing_with_valid_payload_checksums() {
    let wasm = fixture(128, false);
    let stored = stored_gzip(&wasm);
    assert_ne!(stored, encode(&wasm).unwrap());
    assert_eq!(
        decode(&stored, wasm.len()).unwrap_err(),
        "noncanonical or trailing gzip data"
    );
    let gzip = encode(&wasm).unwrap();
    for index in [4, 8, 9] {
        let mut broken = gzip.clone();
        broken[index] ^= 1;
        assert!(decode(&broken, wasm.len()).is_err());
    }
}

#[test]
fn ieee_crc_matches_known_vector_and_split_input() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32_parts(&[b"123", b"456", b"789"]), 0xcbf4_3926);
}

#[test]
fn png_extraction_checks_crc_chunk_order_and_remainder() {
    let width = 7;
    let mut image = PNG_SIGNATURE.to_vec();
    image.extend_from_slice(&png_chunk(b"IHDR", &row_header(width)).unwrap());
    image.extend_from_slice(&png_chunk(b"IDAT", &[0x78, 0xda]).unwrap());
    image.extend_from_slice(&png_chunk(b"IEND", &[]).unwrap());
    assert_eq!(extract_zlib(&image, width).unwrap(), [0x78, 0xda]);
    let mut bad_crc = image.clone();
    bad_crc[29] ^= 1;
    assert!(extract_zlib(&bad_crc, width).is_err());
    let mut remainder = image.clone();
    remainder.push(0);
    assert!(extract_zlib(&remainder, width).is_err());
    let mut interleaved = image[..47].to_vec();
    interleaved.extend_from_slice(&png_chunk(b"tEXt", &[]).unwrap());
    interleaved.extend_from_slice(&png_chunk(b"IDAT", &[]).unwrap());
    interleaved.extend_from_slice(&image[47..]);
    assert!(extract_zlib(&interleaved, width).is_err());
    assert!(extract_zlib(&image[..image.len() - 1], width).is_err());
}
