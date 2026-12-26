//! Deterministic 2D occlusion analysis for `mp perceive`.

use mp_tools::perceive::PerceivedEntity;

fn overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 - x0).max(0.0) * (y1 - y0).max(0.0)
}

/// Computes `occluded_by` for every visible entity overlapped `>= 50%` by any
/// later-drawn (higher z-order) visible entity. Results are sorted and deduped.
pub(crate) fn compute_occluded_by(entities: &mut [PerceivedEntity]) {
    let snapshot: Vec<(String, [f32; 4], bool)> = entities
        .iter()
        .map(|e| (e.name.clone(), e.bounds, e.visible))
        .collect();
    for i in 0..entities.len() {
        let (_, a, vis_a) = &snapshot[i];
        let area_a = a[2].max(0.0) * a[3].max(0.0);
        if !*vis_a || area_a <= 0.0 {
            continue;
        }
        let mut occluders = Vec::new();
        for (name_b, b, vis_b) in snapshot.iter().skip(i + 1) {
            if !*vis_b {
                continue;
            }
            if overlap_area(*a, *b) / area_a >= 0.5 {
                occluders.push(name_b.clone());
            }
        }
        occluders.sort();
        occluders.dedup();
        entities[i].occluded_by = occluders;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_occluded_by_detects_later_overlapping_entity() {
        let mut entities = vec![
            PerceivedEntity {
                id: 1,
                name: "back".to_owned(),
                bounds: [0.0, 0.0, 100.0, 100.0],
                visible: true,
                occluded_by: Vec::new(),
            },
            PerceivedEntity {
                id: 2,
                name: "front".to_owned(),
                bounds: [10.0, 10.0, 100.0, 100.0],
                visible: true,
                occluded_by: Vec::new(),
            },
        ];
        compute_occluded_by(&mut entities);
        assert_eq!(entities[0].occluded_by, vec!["front".to_owned()]);
        assert!(entities[1].occluded_by.is_empty());
    }
}
