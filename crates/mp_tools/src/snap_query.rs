//! Pure host-side spatial query parser and evaluator (`mp snap --query`).

use serde::Serialize;

const ALIGN_TOL: f32 = 2.0;
const QUERY_USAGE: &str = "usage: NAME visible|hidden|inside_canvas; A above|below|left_of|right_of|inside|overlaps|disjoint|aligned_x|aligned_y|min_gap:N B; N must be finite and >= 0";

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Spatial box.
pub struct SpatialBox {
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: String,
    /// `[x, y, width, height]` in canvas coordinates.
    pub rect: [f32; 4],
    /// Whether visible is enabled.
    pub visible: bool,
    /// Optional label or displayed text (omitted from JSON when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Query result.
pub struct QueryResult {
    /// Query.
    pub query: String,
    /// Whether passed is enabled.
    pub passed: bool,
    /// Detail.
    pub detail: String,
}

/// Parse and evaluate every query against `boxes` and `canvas`.
/// Returns `Err` on malformed syntax or unknown target names.
pub fn parse_and_eval_queries(
    queries: &[String],
    boxes: &[SpatialBox],
    canvas: [f32; 2],
) -> Result<Vec<QueryResult>, String> {
    let mut results = Vec::with_capacity(queries.len());
    for raw in queries {
        results.push(eval_one(raw.trim(), boxes, canvas)?);
    }
    Ok(results)
}

fn find_box<'a>(boxes: &'a [SpatialBox], name: &str) -> Result<&'a SpatialBox, String> {
    boxes
        .iter()
        .find(|b| b.name == name)
        .ok_or_else(|| format!("unknown query target `{name}`"))
}

fn eval_one(raw: &str, boxes: &[SpatialBox], canvas: [f32; 2]) -> Result<QueryResult, String> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    let (passed, detail) = match parts.as_slice() {
        [name, pred] => {
            let b = find_box(boxes, name)?;
            match *pred {
                "visible" => (b.visible, format!("visible={}", b.visible)),
                "hidden" => (!b.visible, format!("visible={}", b.visible)),
                "inside_canvas" => {
                    let ok = b.rect[0] >= -0.5
                        && b.rect[1] >= -0.5
                        && b.rect[0] + b.rect[2] <= canvas[0] + 0.5
                        && b.rect[1] + b.rect[3] <= canvas[1] + 0.5;
                    (ok, format!("rect={:?} canvas={canvas:?}", b.rect))
                }
                _ => {
                    return Err(format!(
                        "unknown unary predicate `{pred}` in `{raw}`; {QUERY_USAGE}"
                    ));
                }
            }
        }
        [a_name, op, b_name] => {
            let a = find_box(boxes, a_name)?;
            let b = find_box(boxes, b_name)?;
            eval_binary(a.rect, b.rect, op, raw)?
        }
        _ => {
            return Err(format!(
                "malformed query `{raw}` (expected `<name> <pred>` or `<a> <op> <b>`); {QUERY_USAGE}"
            ));
        }
    };
    Ok(QueryResult {
        query: raw.to_owned(),
        passed,
        detail,
    })
}

fn eval_binary(a: [f32; 4], b: [f32; 4], op: &str, raw: &str) -> Result<(bool, String), String> {
    let (a_r, a_b) = (a[0] + a[2], a[1] + a[3]);
    let (b_r, b_b) = (b[0] + b[2], b[1] + b[3]);
    let (a_cx, a_cy) = (a[0] + a[2] * 0.5, a[1] + a[3] * 0.5);
    let (b_cx, b_cy) = (b[0] + b[2] * 0.5, b[1] + b[3] * 0.5);
    if let Some(gap_str) = op.strip_prefix("min_gap:") {
        let min_gap: f32 = gap_str
            .parse()
            .ok()
            .filter(|v: &f32| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| {
                format!("invalid min_gap threshold `{gap_str}` in `{raw}`; {QUERY_USAGE}")
            })?;
        let gap = rect_gap(a, b);
        return Ok((
            gap >= min_gap - 1e-3,
            format!("gap={gap:.1} min={min_gap:.1}"),
        ));
    }
    Ok(match op {
        "above" => (
            a_b <= b[1] + 0.5,
            format!("a.bottom={a_b:.1} b.top={:.1}", b[1]),
        ),
        "below" => (
            a[1] >= b_b - 0.5,
            format!("a.top={:.1} b.bottom={b_b:.1}", a[1]),
        ),
        "left_of" => (
            a_r <= b[0] + 0.5,
            format!("a.right={a_r:.1} b.left={:.1}", b[0]),
        ),
        "right_of" => (
            a[0] >= b_r - 0.5,
            format!("a.left={:.1} b.right={b_r:.1}", a[0]),
        ),
        "inside" => {
            let ok =
                a[0] >= b[0] - 0.5 && a[1] >= b[1] - 0.5 && a_r <= b_r + 0.5 && a_b <= b_b + 0.5;
            (ok, format!("a={a:?} b={b:?}"))
        }
        "overlaps" => {
            let ok = rects_overlap(a, b);
            (ok, format!("a={a:?} b={b:?}"))
        }
        "disjoint" => {
            let ok = !rects_overlap(a, b);
            (ok, format!("a={a:?} b={b:?}"))
        }
        "aligned_x" => {
            let d = (a_cx - b_cx).abs();
            (d <= ALIGN_TOL, format!("dx={d:.2}"))
        }
        "aligned_y" => {
            let d = (a_cy - b_cy).abs();
            (d <= ALIGN_TOL, format!("dy={d:.2}"))
        }
        _ => {
            return Err(format!(
                "unknown binary predicate `{op}` in `{raw}`; {QUERY_USAGE}"
            ));
        }
    })
}

fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    let x = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let y = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    x > 0.0 && y > 0.0
}

fn rect_gap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dx = (a[0] - (b[0] + b[2])).max(b[0] - (a[0] + a[2])).max(0.0);
    let dy = (a[1] - (b[1] + b[3])).max(b[1] - (a[1] + a[3])).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<SpatialBox> {
        vec![
            SpatialBox {
                name: "top".into(),
                kind: "button".into(),
                rect: [10.0, 10.0, 100.0, 50.0],
                visible: true,
                text: None,
            },
            SpatialBox {
                name: "bot".into(),
                kind: "button".into(),
                rect: [10.0, 80.0, 100.0, 50.0],
                visible: true,
                text: None,
            },
            SpatialBox {
                name: "hid".into(),
                kind: "button".into(),
                rect: [10.0, 150.0, 40.0, 40.0],
                visible: false,
                text: None,
            },
            SpatialBox {
                name: "side".into(),
                kind: "button".into(),
                rect: [140.0, 10.0, 80.0, 50.0],
                visible: true,
                text: None,
            },
        ]
    }

    #[test]
    fn evaluates_unary_and_binary_predicates() {
        let qs = vec![
            "top visible".into(),
            "hid hidden".into(),
            "top inside_canvas".into(),
            "top above bot".into(),
            "bot below top".into(),
            "top left_of side".into(),
            "side right_of top".into(),
            "top disjoint bot".into(),
            "top aligned_x bot".into(),
            "top aligned_y side".into(),
            "top min_gap:20 bot".into(),
            "top inside top".into(),
            "top overlaps top".into(),
            "top min_gap:0 bot".into(),
        ];
        let res = parse_and_eval_queries(&qs, &sample(), [300.0, 300.0]).unwrap();
        for r in &res {
            assert!(r.passed, "expected pass for {r:?}");
        }
        for query in ["top min_gap:21 bot", "top inside bot", "top overlaps bot"] {
            let res = parse_and_eval_queries(&[query.into()], &sample(), [300.0, 300.0]).unwrap();
            assert!(!res[0].passed);
        }
    }

    #[test]
    fn rejects_malformed_and_unknown_queries() {
        let boxes = sample();
        for query in [
            "",
            "onlyone",
            "top above bot extra",
            "top bogus",
            "top bogus bot",
        ] {
            let error =
                parse_and_eval_queries(&[query.into()], &boxes, [300.0, 300.0]).unwrap_err();
            assert!(error.ends_with(QUERY_USAGE), "{error}");
        }
        let error = parse_and_eval_queries(&["missing visible".into()], &boxes, [300.0, 300.0])
            .unwrap_err();
        assert_eq!(error, "unknown query target `missing`");
    }

    #[test]
    fn rejects_invalid_gap_thresholds_with_usage() {
        for threshold in ["-1", "NaN", "inf", "-inf", "infinity", "1e99", "", "nope"] {
            let query = format!("top min_gap:{threshold} bot");
            let error = parse_and_eval_queries(&[query], &sample(), [300.0, 300.0]).unwrap_err();
            assert!(error.starts_with("invalid min_gap threshold"), "{error}");
            assert!(error.ends_with(QUERY_USAGE), "{error}");
        }
    }
}
