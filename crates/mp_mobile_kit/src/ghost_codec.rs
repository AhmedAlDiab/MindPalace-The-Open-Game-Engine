//! Compact zero-allocation ghost snapshot codec with magic, version, and CRC32.

/// 4-byte format magic (`"MPGH"`).
pub const GHOST_MAGIC: [u8; 4] = *b"MPGH";
/// Fixed header size: 4B magic + 2B version + 2B payload_len + 4B CRC32.
pub const GHOST_HEADER_BYTES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Ghost header.
pub struct GhostHeader {
    /// Version.
    pub version: u16,
    /// Payload length.
    pub payload_len: u16,
    /// Crc32.
    pub crc32: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Ghost codec error enumeration.
pub enum GhostCodecError {
    /// Buffer too small variant.
    BufferTooSmall,
    /// Payload too large variant.
    PayloadTooLarge,
    /// Truncated header variant.
    TruncatedHeader,
    /// Bad magic variant.
    BadMagic,
    /// Truncated payload variant.
    TruncatedPayload,
    /// Checksum mismatch variant.
    ChecksumMismatch,
}

/// Tableless IEEE 802.3 CRC32 (zero dependencies, zero heap allocations).
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

/// Encode `payload` with a 12-byte header into `out`. Returns total bytes written.
pub fn encode_ghost_into(
    payload: &[u8],
    version: u16,
    out: &mut [u8],
) -> Result<usize, GhostCodecError> {
    if payload.len() > u16::MAX as usize {
        return Err(GhostCodecError::PayloadTooLarge);
    }
    let total = GHOST_HEADER_BYTES + payload.len();
    if out.len() < total {
        return Err(GhostCodecError::BufferTooSmall);
    }
    let crc = crc32_ieee(payload);
    out[0..4].copy_from_slice(&GHOST_MAGIC);
    out[4..6].copy_from_slice(&version.to_le_bytes());
    out[6..8].copy_from_slice(&(payload.len() as u16).to_le_bytes());
    out[8..12].copy_from_slice(&crc.to_le_bytes());
    out[12..total].copy_from_slice(payload);
    Ok(total)
}

/// Decode and validate header + CRC32 checksum, returning a slice into `buf`.
pub fn decode_ghost(buf: &[u8]) -> Result<(GhostHeader, &[u8]), GhostCodecError> {
    if buf.len() < GHOST_HEADER_BYTES {
        return Err(GhostCodecError::TruncatedHeader);
    }
    if buf[0..4] != GHOST_MAGIC {
        return Err(GhostCodecError::BadMagic);
    }
    let version = u16::from_le_bytes([buf[4], buf[5]]);
    let payload_len = u16::from_le_bytes([buf[6], buf[7]]);
    let crc32 = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let end = GHOST_HEADER_BYTES + payload_len as usize;
    if buf.len() < end {
        return Err(GhostCodecError::TruncatedPayload);
    }
    let payload = &buf[GHOST_HEADER_BYTES..end];
    if crc32_ieee(payload) != crc32 {
        return Err(GhostCodecError::ChecksumMismatch);
    }
    Ok((
        GhostHeader {
            version,
            payload_len,
            crc32,
        },
        payload,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejects_corruption_and_truncation() {
        let payload = b"ghost-frame-123";
        let mut buf = [0u8; 64];
        let n = encode_ghost_into(payload, 2, &mut buf).unwrap();
        let (hdr, body) = decode_ghost(&buf[..n]).unwrap();
        assert_eq!(hdr.version, 2);
        assert_eq!(hdr.payload_len as usize, payload.len());
        assert_eq!(body, payload);

        assert_eq!(
            encode_ghost_into(payload, 1, &mut [0u8; 8]),
            Err(GhostCodecError::BufferTooSmall)
        );
        assert_eq!(
            decode_ghost(&buf[..4]),
            Err(GhostCodecError::TruncatedHeader)
        );
        assert_eq!(
            decode_ghost(&buf[..n - 1]),
            Err(GhostCodecError::TruncatedPayload)
        );

        let mut bad_magic = buf;
        bad_magic[0] = b'X';
        assert_eq!(
            decode_ghost(&bad_magic[..n]),
            Err(GhostCodecError::BadMagic)
        );

        let mut bad_crc = buf;
        bad_crc[GHOST_HEADER_BYTES] ^= 0xFF;
        assert_eq!(
            decode_ghost(&bad_crc[..n]),
            Err(GhostCodecError::ChecksumMismatch)
        );
    }
}
