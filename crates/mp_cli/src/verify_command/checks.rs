//! Image hashing and log expectation checks for `mp verify`.

use mp_tools::png_ops::PngImage;
use serde_json::{Value, json};

pub(crate) fn fnv1a_image_hex(img: &PngImage) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let feed = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(&mut hash, &img.width.to_le_bytes());
    feed(&mut hash, &img.height.to_le_bytes());
    feed(&mut hash, &img.rgba);
    format!("{hash:016x}")
}

pub(crate) struct LogCheckResult {
    pub ok: bool,
    pub expected_total: usize,
    pub expected_matched: usize,
    pub forbidden_total: usize,
    pub missing: Vec<String>,
    pub forbidden_hits: Vec<String>,
}

impl LogCheckResult {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "ok": self.ok,
            "expected_total": self.expected_total,
            "expected_matched": self.expected_matched,
            "forbidden_total": self.forbidden_total,
            "missing": self.missing,
            "forbidden_hits": self.forbidden_hits,
        })
    }

    pub(crate) fn failure_message(&self) -> String {
        if !self.missing.is_empty() {
            format!("expected log substring missing: `{}`", self.missing[0])
        } else if !self.forbidden_hits.is_empty() {
            format!(
                "forbidden log substring matched: `{}`",
                self.forbidden_hits[0]
            )
        } else {
            "log check failed".to_owned()
        }
    }
}

pub(crate) fn evaluate_logs(
    lines: &[String],
    expected: &[String],
    forbidden: &[String],
) -> LogCheckResult {
    let missing: Vec<String> = expected
        .iter()
        .filter(|needle| !lines.iter().any(|line| line.contains(needle.as_str())))
        .cloned()
        .collect();
    let forbidden_hits: Vec<String> = forbidden
        .iter()
        .filter(|needle| lines.iter().any(|line| line.contains(needle.as_str())))
        .cloned()
        .collect();
    let ok = missing.is_empty() && forbidden_hits.is_empty();
    LogCheckResult {
        ok,
        expected_total: expected.len(),
        expected_matched: expected.len() - missing.len(),
        forbidden_total: forbidden.len(),
        missing,
        forbidden_hits,
    }
}
