//! Deterministic per-frame simulation telemetry (`json | jsonl | csv`).
//!
//! Contains zero wall-clock fields so two runs with the same scene/seed/input
//! always emit byte-identical metrics.

use serde::Serialize;
use serde_json::Value;

/// Output format selected by `mp sim --metrics <FORMAT>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricsFormat {
    /// JSON variant.
    Json,
    /// Jsonl variant.
    Jsonl,
    /// Csv variant.
    Csv,
}

impl MetricsFormat {
    /// Parse.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "jsonl" => Ok(Self::Jsonl),
            "csv" => Ok(Self::Csv),
            other => Err(format!(
                "unknown --metrics format `{other}`; expected `json`, `jsonl`, or `csv`"
            )),
        }
    }

    /// Borrow as string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Jsonl => "jsonl",
            Self::Csv => "csv",
        }
    }
}

/// One deterministic per-tick telemetry record.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrameMetric {
    /// Tick.
    pub tick: u64,
    /// Time seconds.
    pub time_seconds: f64,
    /// Entity count.
    pub entity_count: usize,
    /// Spawned.
    pub spawned: usize,
    /// Despawned.
    pub despawned: usize,
    /// Score.
    pub score: Option<i64>,
    /// Dropped colliders.
    pub dropped_colliders: u32,
    /// State hash.
    pub state_hash: String,
}

/// Format metrics as newline-delimited compact JSON objects.
pub fn format_jsonl(rows: &[FrameMetric]) -> String {
    let mut out = String::new();
    for row in rows {
        out.push_str(&serde_json::to_string(row).expect("FrameMetric serializes"));
        out.push('\n');
    }
    out
}

/// Format metrics as RFC 4180 CSV with a fixed header row.
pub fn format_csv(rows: &[FrameMetric]) -> String {
    let mut out = String::from(
        "tick,time_seconds,entity_count,spawned,despawned,score,dropped_colliders,state_hash\n",
    );
    for r in rows {
        let score = r.score.map_or_else(String::new, |s| s.to_string());
        let state_hash = csv_escape(&r.state_hash);
        out.push_str(&format!(
            "{},{:.6},{},{},{},{},{},{}\n",
            r.tick,
            r.time_seconds,
            r.entity_count,
            r.spawned,
            r.despawned,
            score,
            r.dropped_colliders,
            state_hash
        ));
    }
    out
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// Convert metrics rows into a `serde_json::Value` array.
pub fn to_json_value(rows: &[FrameMetric]) -> Value {
    serde_json::to_value(rows).expect("FrameMetric slice serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_formats_and_renders_csv_jsonl() {
        assert_eq!(MetricsFormat::parse("json").unwrap(), MetricsFormat::Json);
        assert_eq!(MetricsFormat::parse("JSONL").unwrap(), MetricsFormat::Jsonl);
        assert_eq!(MetricsFormat::parse("csv").unwrap(), MetricsFormat::Csv);
        assert!(MetricsFormat::parse("xml").is_err());

        let rows = vec![FrameMetric {
            tick: 1,
            time_seconds: 1.0 / 60.0,
            entity_count: 3,
            spawned: 1,
            despawned: 0,
            score: Some(10),
            dropped_colliders: 0,
            state_hash: "0123456789abcdef".to_owned(),
        }];
        let jsonl = format_jsonl(&rows);
        assert!(jsonl.ends_with('\n'));
        let parsed: Value = serde_json::from_str(jsonl.trim()).unwrap();
        assert_eq!(parsed["tick"], 1);
        assert_eq!(parsed["score"], 10);

        let csv = format_csv(&rows);
        assert!(csv.starts_with(
            "tick,time_seconds,entity_count,spawned,despawned,score,dropped_colliders,state_hash\n"
        ));
        assert!(csv.contains(",3,1,0,10,0,0123456789abcdef\n"));
    }

    #[test]
    fn format_csv_escapes_commas_quotes_and_newlines_per_rfc4180() {
        let rows = vec![FrameMetric {
            tick: 2,
            time_seconds: 2.0 / 60.0,
            entity_count: 1,
            spawned: 0,
            despawned: 0,
            score: None,
            dropped_colliders: 0,
            state_hash: "a,b\"c\nd\re".to_owned(),
        }];
        let csv = format_csv(&rows);
        assert!(
            csv.ends_with(",1,0,0,,0,\"a,b\"\"c\nd\re\"\n"),
            "unexpected CSV output: {csv:?}"
        );
    }
}
