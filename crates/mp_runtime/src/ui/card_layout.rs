//! Card hand layout transforms: straight racks and radial fans.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
/// Card transform.
pub struct CardTransform {
    /// Center.
    pub center: [f32; 2],
    /// Size.
    pub size: [f32; 2],
    /// Rotation.
    pub rotation: f32,
}

/// Lay cards out in a horizontal row centred on `origin`, returning written count.
pub fn card_rack_transforms(
    origin: [f32; 2],
    card_size: [f32; 2],
    count: usize,
    gap: f32,
    out: &mut [CardTransform],
) -> usize {
    let n = count.min(out.len());
    if n == 0 {
        return 0;
    }
    let gaps = n.saturating_sub(1) as f32;
    let total = card_size[0] * n as f32 + gap * gaps;
    let start = origin[0] - total * 0.5;
    for (i, slot) in out.iter_mut().take(n).enumerate() {
        let offset = card_size[0] * (i as f32 + 0.5) + gap * i as f32;
        *slot = CardTransform {
            center: [start + offset, origin[1]],
            size: card_size,
            rotation: 0.0,
        };
    }
    n
}

/// Fan cards around a bottom pivot `origin`, returning written count.
pub fn card_fan_transforms(
    origin: [f32; 2],
    card_size: [f32; 2],
    count: usize,
    radius: f32,
    spread: f32,
    out: &mut [CardTransform],
) -> usize {
    let n = count.min(out.len());
    if n == 0 {
        return 0;
    }
    for (i, slot) in out.iter_mut().take(n).enumerate() {
        let t = if n == 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        let angle = -spread * 0.5 + spread * t;
        let center = [
            origin[0] + angle.sin() * radius,
            origin[1] - angle.cos() * radius,
        ];
        *slot = CardTransform {
            center,
            size: card_size,
            rotation: angle,
        };
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn rack_centers_cards_and_respects_capacity() {
        let mut out = [CardTransform::default(); 4];
        let written = card_rack_transforms([0.0, 10.0], [10.0, 20.0], 3, 5.0, &mut out);
        assert_eq!(written, 3);
        assert!(close(out[0].center[0], -15.0));
        assert_eq!(out[1].center, [0.0, 10.0]);
        assert!(close(out[2].center[0], 15.0));
        assert_eq!(out[2].rotation, 0.0);
        assert_eq!(out[2].size, [10.0, 20.0]);
        assert_eq!(out[3], CardTransform::default());
        let mut one = [CardTransform::default(); 1];
        assert_eq!(
            card_rack_transforms([0.0, 0.0], [10.0, 20.0], 3, 5.0, &mut one),
            1
        );
        assert!(close(one[0].center[0], 0.0));
        assert_eq!(
            card_rack_transforms([0.0, 0.0], [10.0, 20.0], 0, 5.0, &mut out),
            0
        );
    }

    #[test]
    fn fan_is_symmetric_about_vertical_and_handles_single_card() {
        let mut out = [CardTransform::default(); 3];
        let spread = std::f32::consts::FRAC_PI_2;
        assert_eq!(
            card_fan_transforms([0.0, 0.0], [10.0, 14.0], 3, 100.0, spread, &mut out),
            3
        );
        assert!(close(out[0].center[0], -out[2].center[0]));
        assert!(close(out[0].center[1], out[2].center[1]));
        assert!(out[0].center[0] < 0.0 && out[0].center[1] < 0.0);
        assert!(close(out[1].center[0], 0.0));
        assert!(close(out[1].center[1], -100.0));
        assert!(close(out[0].rotation, -out[2].rotation));
        let mut single = [CardTransform::default(); 1];
        assert_eq!(
            card_fan_transforms([5.0, 5.0], [10.0, 14.0], 1, 50.0, spread, &mut single),
            1
        );
        assert_eq!(single[0].rotation, 0.0);
        assert!(close(single[0].center[0], 5.0));
        assert!(close(single[0].center[1], -45.0));
        assert_eq!(
            card_fan_transforms([0.0, 0.0], [10.0, 14.0], 0, 50.0, spread, &mut out),
            0
        );
    }
}
