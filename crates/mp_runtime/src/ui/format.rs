//! Compact zero-allocation numeric labels for value widgets.

use super::widgets::LabelBuf;

const BUFFER_LEN: usize = 24;

fn write_uint(buf: &mut [u8; BUFFER_LEN], len: &mut usize, mut n: u64) {
    let mut digits = [0u8; 20];
    let mut count = 0;
    loop {
        digits[count] = b'0' + (n % 10) as u8;
        count += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    while count > 0 {
        count -= 1;
        buf[*len] = digits[count];
        *len += 1;
    }
}

fn finish(buf: &[u8; BUFFER_LEN], len: usize, out: &mut LabelBuf) {
    out.set(std::str::from_utf8(&buf[..len]).unwrap_or(""));
}

/// Format a finite/infinite value with one decimal and optional K/M/B/T cap.
pub fn format_compact_into(value: f32, out: &mut LabelBuf) {
    if value.is_nan() {
        out.set("NaN");
        return;
    }
    if value == f32::INFINITY {
        out.set("inf");
        return;
    }
    if value == f32::NEG_INFINITY {
        out.set("-inf");
        return;
    }
    let negative = value < 0.0;
    let abs = value.abs();
    let mut buf = [0u8; BUFFER_LEN];
    let mut len = 0usize;
    if abs < 999.95 {
        let tenths = (abs * 10.0).round() as u64;
        if tenths == 0 {
            out.set("0");
            return;
        }
        if negative {
            buf[len] = b'-';
            len += 1;
        }
        write_uint(&mut buf, &mut len, tenths / 10);
        if !tenths.is_multiple_of(10) {
            buf[len] = b'.';
            len += 1;
            buf[len] = b'0' + (tenths % 10) as u8;
            len += 1;
        }
        finish(&buf, len, out);
        return;
    }
    let (chosen, suffix) = if abs < 999_950.0 {
        (1e3, b'K')
    } else if abs < 999_950_000.0 {
        (1e6, b'M')
    } else if abs < 999_950_000_000.0 {
        (1e9, b'B')
    } else {
        (1e12, b'T')
    };
    let scaled = (abs / chosen) * 10.0;
    let tenths = if scaled >= 9999.0 {
        9999
    } else {
        scaled.round() as u64
    };
    if negative {
        buf[len] = b'-';
        len += 1;
    }
    write_uint(&mut buf, &mut len, tenths / 10);
    buf[len] = b'.';
    len += 1;
    buf[len] = b'0' + (tenths % 10) as u8;
    len += 1;
    buf[len] = suffix;
    len += 1;
    finish(&buf, len, out);
}

/// Compact numeric label for value widgets (no allocation).
pub fn format_compact(value: f32) -> LabelBuf {
    let mut out = LabelBuf::default();
    format_compact_into(value, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_formats_thresholds_and_nonfinite() {
        for (value, expected) in [
            (0.0, "0"),
            (0.04, "0"),
            (-0.04, "0"),
            (0.4, "0.4"),
            (-0.06, "-0.1"),
            (999.0, "999"),
            (999.94, "999.9"),
            (999.95, "1.0K"),
            (1200.0, "1.2K"),
            (999_949.0, "999.9K"),
            (999_950.0, "1.0M"),
            (4_500_000.0, "4.5M"),
            (1_200_000_000.0, "1.2B"),
            (4_500_000_000_000.0, "4.5T"),
            (f32::MAX, "999.9T"),
            (f32::NAN, "NaN"),
            (f32::INFINITY, "inf"),
            (f32::NEG_INFINITY, "-inf"),
        ] {
            assert_eq!(format_compact(value).as_str(), expected, "{value}");
        }
    }

    #[test]
    fn compact_into_reuses_buffer() {
        let mut out = LabelBuf::default();
        format_compact_into(1200.0, &mut out);
        assert_eq!(out.as_str(), "1.2K");
        format_compact_into(-0.06, &mut out);
        assert_eq!(out.as_str(), "-0.1");
    }
}
