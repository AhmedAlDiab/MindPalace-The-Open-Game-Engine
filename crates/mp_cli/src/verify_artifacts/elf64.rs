//! Pure-Rust ELF64 `PT_LOAD` 16 KB page-alignment checker.

/// Minimum required `PT_LOAD` alignment (`16,384` bytes).
pub const PAGE_16K: u64 = 0x4000;

/// Result of inspecting one ELF64 shared object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfReport {
    pub load_segments: usize,
    pub misaligned: Vec<u64>,
    pub aligned: bool,
}

/// Inspect raw ELF64 little-endian bytes for `PT_LOAD` alignment `>= 0x4000`.
pub fn check_elf64_16kb(bytes: &[u8]) -> Result<ElfReport, String> {
    if bytes.len() < 64 {
        return Err("file too short to be an ELF64 header".to_owned());
    }
    if &bytes[0..4] != b"\x7fELF" {
        return Err("missing ELF magic".to_owned());
    }
    if bytes[4] != 2 {
        return Err("only 64-bit ELF64 objects are supported".to_owned());
    }
    if bytes[5] != 1 {
        return Err("only little-endian ELF64 objects are supported".to_owned());
    }
    let e_phoff = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
    let e_shoff = u64::from_le_bytes(bytes[40..48].try_into().unwrap());
    let e_phentsize = u16::from_le_bytes(bytes[54..56].try_into().unwrap()) as u64;
    let e_phnum = u16::from_le_bytes(bytes[56..58].try_into().unwrap()) as u64;
    let e_shentsize = u16::from_le_bytes(bytes[58..60].try_into().unwrap()) as u64;
    let e_shnum = u16::from_le_bytes(bytes[60..62].try_into().unwrap()) as u64;
    if e_phentsize < 56 {
        return Err(format!("invalid e_phentsize {e_phentsize} (< 56)"));
    }
    if e_shnum > 0 {
        if e_shentsize < 64 {
            return Err(format!(
                "invalid e_shentsize {e_shentsize} (< 64) with e_shnum {e_shnum}"
            ));
        }
        let sh_table_size = e_shnum
            .checked_mul(e_shentsize)
            .ok_or("section header table size overflow")?;
        let sh_end = e_shoff
            .checked_add(sh_table_size)
            .ok_or("section header table offset overflow")?;
        if sh_end > bytes.len() as u64 {
            return Err("section headers extend past EOF".to_owned());
        }
    }

    let mut load_segments = 0usize;
    let mut misaligned = Vec::new();
    for idx in 0..e_phnum {
        let start = e_phoff
            .checked_add(idx.checked_mul(e_phentsize).ok_or("phdr offset overflow")?)
            .ok_or("phdr offset overflow")?;
        let end = start.checked_add(56).ok_or("phdr end overflow")?;
        let (start, end) = (start as usize, end as usize);
        if end > bytes.len() {
            return Err(format!("program header {idx} extends past EOF"));
        }
        let p_type = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
        if p_type != 1 {
            continue;
        }
        load_segments += 1;
        let p_align = u64::from_le_bytes(bytes[start + 48..start + 56].try_into().unwrap());
        let ok = p_align >= PAGE_16K && p_align.is_power_of_two() && p_align % PAGE_16K == 0;
        if !ok {
            misaligned.push(p_align);
        }
    }
    if load_segments == 0 {
        return Err("ELF64 image has no PT_LOAD segments".to_owned());
    }
    let aligned = misaligned.is_empty();
    Ok(ElfReport {
        load_segments,
        misaligned,
        aligned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_elf(aligns: &[u64]) -> Vec<u8> {
        let phoff: u64 = 64;
        let phentsize: u16 = 56;
        let mut buf = vec![0u8; 64 + aligns.len() * 56];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2;
        buf[5] = 1;
        buf[32..40].copy_from_slice(&phoff.to_le_bytes());
        buf[54..56].copy_from_slice(&phentsize.to_le_bytes());
        buf[56..58].copy_from_slice(&(aligns.len() as u16).to_le_bytes());
        for (i, &align) in aligns.iter().enumerate() {
            let off = 64 + i * 56;
            buf[off..off + 4].copy_from_slice(&1u32.to_le_bytes());
            buf[off + 48..off + 56].copy_from_slice(&align.to_le_bytes());
        }
        buf
    }

    #[test]
    fn accepts_4_of_4_aligned_at_16kb_or_64kb() {
        let report = check_elf64_16kb(&fake_elf(&[0x4000, 0x4000, 0x10000, 0x4000])).unwrap();
        assert_eq!(report.load_segments, 4);
        assert!(report.aligned);
        assert!(report.misaligned.is_empty());
    }

    #[test]
    fn rejects_4kb_aligned_and_empty_load_segments() {
        let bad = check_elf64_16kb(&fake_elf(&[0x4000, 0x1000])).unwrap();
        assert!(!bad.aligned);
        assert_eq!(bad.misaligned, vec![0x1000]);
        assert!(check_elf64_16kb(&fake_elf(&[])).is_err());
    }

    #[test]
    fn validates_section_header_entry_size_when_present() {
        let mut bad_shent = fake_elf(&[0x4000]);
        bad_shent[58..60].copy_from_slice(&32u16.to_le_bytes());
        bad_shent[60..62].copy_from_slice(&1u16.to_le_bytes());
        let err = check_elf64_16kb(&bad_shent).unwrap_err();
        assert!(err.contains("e_shentsize 32 (< 64)"), "{err}");

        let mut good_sh = fake_elf(&[0x4000]);
        let shoff = good_sh.len() as u64;
        good_sh.extend_from_slice(&[0u8; 64]);
        good_sh[40..48].copy_from_slice(&shoff.to_le_bytes());
        good_sh[58..60].copy_from_slice(&64u16.to_le_bytes());
        good_sh[60..62].copy_from_slice(&1u16.to_le_bytes());
        let report = check_elf64_16kb(&good_sh).unwrap();
        assert!(report.aligned);
        assert_eq!(report.load_segments, 1);
    }
}
