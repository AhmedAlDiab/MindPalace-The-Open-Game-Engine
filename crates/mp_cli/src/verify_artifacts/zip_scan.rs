//! Pure-Rust ZIP central-directory scanner (stored entries read directly).

/// One entry parsed from a ZIP central directory.
#[derive(Clone, Debug)]
pub struct ZipEntryMeta {
    pub name: String,
    pub method: u16,
    pub compressed_size: usize,
    pub uncompressed_size: usize,
    pub local_header_offset: usize,
}

impl ZipEntryMeta {
    /// Byte offset of the entry's raw payload inside `archive`, if valid.
    pub fn data_offset(&self, archive: &[u8]) -> Option<usize> {
        let off = self.local_header_offset;
        if off + 30 > archive.len() {
            return None;
        }
        if u32::from_le_bytes(archive[off..off + 4].try_into().ok()?) != 0x0403_4b50 {
            return None;
        }
        let name_len = u16::from_le_bytes(archive[off + 26..off + 28].try_into().ok()?) as usize;
        let extra_len = u16::from_le_bytes(archive[off + 28..off + 30].try_into().ok()?) as usize;
        let name_start = off.checked_add(30)?;
        let name_end = name_start.checked_add(name_len)?;
        if archive.get(name_start..name_end)? != self.name.as_bytes() {
            return None;
        }
        let start = name_end.checked_add(extra_len)?;
        (start <= archive.len()).then_some(start)
    }

    /// Borrow stored (uncompressed, method `0`) payload bytes directly.
    pub fn stored_bytes<'a>(&self, archive: &'a [u8]) -> Option<&'a [u8]> {
        if self.method != 0 {
            return None;
        }
        let start = self.data_offset(archive)?;
        let end = start.checked_add(self.compressed_size)?;
        archive.get(start..end)
    }
}

/// Return the central-directory byte offset from the ZIP EOCD record.
pub fn central_directory_offset(archive: &[u8]) -> Result<usize, String> {
    if archive.len() < 22 {
        return Err("file too short to be a ZIP archive".to_owned());
    }
    let search_start = archive.len().saturating_sub(65_557);
    let eocd = (search_start..=archive.len() - 22)
        .rev()
        .find(|&i| &archive[i..i + 4] == b"PK\x05\x06")
        .ok_or_else(|| "ZIP end-of-central-directory record not found".to_owned())?;
    Ok(u32::from_le_bytes(archive[eocd + 16..eocd + 20].try_into().unwrap()) as usize)
}

/// Parse all central-directory entries from a ZIP/APK/AAB buffer.
pub fn parse_central_directory(archive: &[u8]) -> Result<Vec<ZipEntryMeta>, String> {
    if archive.len() < 22 {
        return Err("file too short to be a ZIP archive".to_owned());
    }
    let search_start = archive.len().saturating_sub(65_557);
    let eocd = (search_start..=archive.len() - 22)
        .rev()
        .find(|&i| &archive[i..i + 4] == b"PK\x05\x06")
        .ok_or_else(|| "ZIP end-of-central-directory record not found".to_owned())?;
    let total = u16::from_le_bytes(archive[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let cd_size = u32::from_le_bytes(archive[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
    let cd_off = u32::from_le_bytes(archive[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    let cd_end = cd_off
        .checked_add(cd_size)
        .filter(|&e| e <= archive.len())
        .ok_or_else(|| "ZIP central directory extends past EOF".to_owned())?;

    let mut out = Vec::with_capacity(total);
    let mut pos = cd_off;
    for _ in 0..total {
        if pos + 46 > cd_end {
            return Err("truncated ZIP central-directory header".to_owned());
        }
        if &archive[pos..pos + 4] != b"PK\x01\x02" {
            return Err("invalid ZIP central-directory signature".to_owned());
        }
        let method = u16::from_le_bytes(archive[pos + 10..pos + 12].try_into().unwrap());
        let comp = u32::from_le_bytes(archive[pos + 20..pos + 24].try_into().unwrap()) as usize;
        let uncomp = u32::from_le_bytes(archive[pos + 24..pos + 28].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(archive[pos + 28..pos + 30].try_into().unwrap()) as usize;
        let extra_len =
            u16::from_le_bytes(archive[pos + 30..pos + 32].try_into().unwrap()) as usize;
        let comment_len =
            u16::from_le_bytes(archive[pos + 32..pos + 34].try_into().unwrap()) as usize;
        let local_off =
            u32::from_le_bytes(archive[pos + 42..pos + 46].try_into().unwrap()) as usize;
        let name_end = pos + 46 + name_len;
        let next = name_end + extra_len + comment_len;
        if next > cd_end {
            return Err("truncated ZIP central-directory entry".to_owned());
        }
        let name = String::from_utf8_lossy(&archive[pos + 46..name_end]).into_owned();
        out.push(ZipEntryMeta {
            name,
            method,
            compressed_size: comp,
            uncompressed_size: uncomp,
            local_header_offset: local_off,
        });
        pos = next;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_local_header(name: &[u8], payload: &[u8]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(payload);
        buf
    }

    #[test]
    fn data_offset_rejects_local_header_name_mismatch() {
        let archive = make_local_header(b"actual.txt", b"hello");
        let matching = ZipEntryMeta {
            name: "actual.txt".to_owned(),
            method: 0,
            compressed_size: 5,
            uncompressed_size: 5,
            local_header_offset: 0,
        };
        assert_eq!(matching.data_offset(&archive), Some(30 + 10));
        assert_eq!(matching.stored_bytes(&archive), Some(b"hello".as_slice()));

        let mismatched = ZipEntryMeta {
            name: "spoofed.txt".to_owned(),
            ..matching
        };
        assert_eq!(mismatched.data_offset(&archive), None);
        assert_eq!(mismatched.stored_bytes(&archive), None);
    }
}
