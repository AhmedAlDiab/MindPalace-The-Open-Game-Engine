//! Minimal `llvm-readelf -lW` LOAD-segment alignment parser for the 16 KB gate.
//!
//! The gate must read the **`Align` column** (the final whitespace-delimited
//! field of a program-header line), never `contains("0x4000")`: a segment with
//! `FileSiz 0x4000` and `Align 0x1000` contains the substring but is *not*
//! 16 KB aligned.

/// Required LOAD segment alignment for 16 KB page sizes (`16384`).
pub const PAGE_16K_ALIGN: u64 = 0x4000;

/// Parse one readelf numeric field as hex (`0x...`) or plain decimal.
pub fn parse_align_field(field: &str) -> Option<u64> {
    let field = field.trim();
    match field
        .strip_prefix("0x")
        .or_else(|| field.strip_prefix("0X"))
    {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => field.parse::<u64>().ok(),
    }
}

/// Every LOAD segment's parsed `Align` column, in file order.
///
/// `None` marks a line whose final field could not be parsed; callers must
/// treat that as a failure rather than skipping it.
pub fn load_segment_alignments(readelf_output: &str) -> Vec<Option<u64>> {
    readelf_output
        .lines()
        .filter(|line| line.trim_start().starts_with("LOAD"))
        .map(|line| line.split_whitespace().last().and_then(parse_align_field))
        .collect()
}

/// True only when at least one LOAD segment exists and every segment is
/// aligned to a power-of-two multiple of [`PAGE_16K_ALIGN`].
///
/// A 64 KB (`0x10000`) alignment satisfies a 16 KB page size just as well as
/// `0x4000`, and linkers do emit it for larger segments; rejecting it would
/// fail a correctly aligned library.
pub fn all_load_segments_aligned(readelf_output: &str) -> bool {
    let alignments = load_segment_alignments(readelf_output);
    !alignments.is_empty()
        && alignments.iter().all(|align| {
            align.is_some_and(|a| {
                a >= PAGE_16K_ALIGN && a % PAGE_16K_ALIGN == 0 && a.is_power_of_two()
            })
        })
}

#[cfg(test)]
mod tests {
    use super::{all_load_segments_aligned, load_segment_alignments, parse_align_field};

    const HEADER: &str = "Elf file type is DYN (Shared object file)\n\
        Program Headers:\n\
        \x20 Type           Offset   VirtAddr           PhysAddr           FileSiz  MemSiz   Flg Align\n";

    fn readelf(load_rows: &[&str]) -> String {
        let mut text = String::from(HEADER);
        for row in load_rows {
            text.push_str(row);
            text.push('\n');
        }
        text
    }

    #[test]
    fn rejects_file_size_that_merely_contains_0x4000() {
        // FileSiz is 0x4000 but Align is 0x1000: substring matching would pass.
        let text = readelf(&[
            "  LOAD           0x000000 0x0000000000000000 0x0000000000000000 0x000400 0x000400 R   0x1000",
            "  LOAD           0x001000 0x0000000000001000 0x0000000000001000 0x004000 0x004000 R E 0x1000",
        ]);
        let alignments = load_segment_alignments(&text);
        assert_eq!(alignments, vec![Some(0x1000), Some(0x1000)]);
        assert!(!all_load_segments_aligned(&text));
    }

    #[test]
    fn accepts_align_0x4000() {
        let text = readelf(&[
            "  LOAD           0x000000 0x0000000000000000 0x0000000000000000 0x000400 0x000400 R   0x4000",
            "  LOAD           0x001000 0x0000000000001000 0x0000000000001000 0x004000 0x004000 R E 0x4000",
            "  LOAD           0x009000 0x0000000000009000 0x0000000000009000 0x001000 0x001000 RW  0x4000",
            "  LOAD           0x00a000 0x000000000000a000 0x000000000000a000 0x000200 0x000200 RW  0x4000",
        ]);
        assert_eq!(load_segment_alignments(&text).len(), 4);
        assert!(all_load_segments_aligned(&text));
    }

    #[test]
    fn accepts_decimal_16384_and_rejects_unparseable() {
        assert_eq!(parse_align_field("16384"), Some(16384));
        assert_eq!(parse_align_field("0x4000"), Some(16384));
        assert_eq!(parse_align_field("garbage"), None);
        let text = readelf(&["  LOAD  0x0 0x0 0x0 0x0 0x0 R 16384"]);
        assert!(all_load_segments_aligned(&text));
    }

    #[test]
    fn accepts_larger_power_of_two_multiple_alignments() {
        // 64 KB is a valid superset of the 16 KB page size.
        let text = readelf(&[
            "  LOAD           0x000000 0x0000000000000000 0x0000000000000000 0x000400 0x000400 R   0x10000",
            "  LOAD           0x010000 0x0000000000010000 0x0000000000010000 0x004000 0x004000 R E 0x10000",
        ]);
        assert!(all_load_segments_aligned(&text));
        // 0x3000 is below the floor; 0x1000/0x2000 are smaller page sizes;
        // 0xc000/0x14000/49152 are multiples of 0x4000 but not powers of two.
        for align in ["0x3000", "0x1000", "0x2000", "0xc000", "0x14000", "49152"] {
            let text = readelf(&[&format!(
                "  LOAD           0x000000 0x0000000000000000 0x0000000000000000 0x000400 0x000400 R   {align}"
            )]);
            assert!(
                !all_load_segments_aligned(&text),
                "Align {align} must fail the 16 KB gate"
            );
        }
    }

    #[test]
    fn no_load_segments_is_not_a_pass() {
        assert!(!all_load_segments_aligned(HEADER));
    }
}
