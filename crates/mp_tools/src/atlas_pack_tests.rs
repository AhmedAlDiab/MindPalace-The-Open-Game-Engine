//! Packer tests: determinism, tight bins and non-overlap.

use super::*;

fn rects(sizes: &[(&str, u32, u32)]) -> Vec<PackRect> {
    sizes
        .iter()
        .map(|(name, w, h)| PackRect {
            name: (*name).to_owned(),
            w: *w,
            h: *h,
        })
        .collect()
}

#[test]
fn a_tight_bin_is_used_instead_of_the_full_limit() {
    let (width, height, placed) =
        pack(&rects(&[("a", 64, 64), ("b", 64, 64)]), 2048, false).expect("two 64x64 cells fit");
    assert_eq!((width, height), (128, 128));
    assert_eq!(placed.len(), 2);
}

#[test]
fn placements_ignore_input_order() {
    let forward = rects(&[("a", 32, 16), ("b", 8, 64), ("c", 48, 48)]);
    let mut reversed = forward.clone();
    reversed.reverse();
    assert_eq!(
        pack(&forward, 512, false).unwrap(),
        pack(&reversed, 512, false).unwrap()
    );
}

#[test]
fn power_of_two_mode_keeps_both_sides_powers_of_two() {
    let (width, height, _) =
        pack(&rects(&[("a", 100, 30), ("b", 40, 90)]), 1000, true).expect("fits under 512");
    assert!(width.is_power_of_two() && height.is_power_of_two());
}

#[test]
fn a_sprite_larger_than_the_limit_is_a_clear_error() {
    let error = pack(&rects(&[("huge", 1500, 1500)]), 1024, false).unwrap_err();
    assert!(error.contains("huge"), "{error}");
    assert!(error.contains("1024"), "{error}");
}

#[test]
fn cells_never_overlap() {
    let input = rects(&[
        ("a", 40, 40),
        ("b", 40, 40),
        ("c", 40, 40),
        ("d", 10, 80),
        ("e", 70, 12),
    ]);
    let (_, _, placed) = pack(&input, 512, false).unwrap();
    for (index, one) in placed.iter().enumerate() {
        for other in &placed[index + 1..] {
            assert!(
                one.x + one.w <= other.x
                    || other.x + other.w <= one.x
                    || one.y + one.h <= other.y
                    || other.y + other.h <= one.y,
                "{} overlaps {}",
                one.name,
                other.name
            );
        }
    }
}
