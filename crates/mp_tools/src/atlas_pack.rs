//! Deterministic MaxRects bin packing for `mp bake atlas <dir>`.
//!
//! Host-only: this module never reaches an Android build. It is pure (no IO,
//! no clock, no randomness) so the same input always produces the same
//! placements, and therefore byte-identical `.atlas.json` and `.rgba` output.

/// One rectangle to pack. `w`/`h` already include the bleed and padding ring.
#[derive(Clone, Debug, PartialEq)]
pub struct PackRect {
    /// Name.
    pub name: String,
    /// W component (or width where applicable).
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// One placed rectangle, in atlas pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedRect {
    /// Name.
    pub name: String,
    /// X component.
    pub x: u32,
    /// Y component.
    pub y: u32,
    /// W component (or width where applicable).
    pub w: u32,
    /// Height.
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Free {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Pack `rects` into the smallest candidate bin that fits, at most
/// `max_size x max_size`.
///
/// The search starts from a tight power-of-two square around the total area
/// and grows width and height alternately, so a handful of small sprites never
/// end up sprawled across a full `max_size` sheet.
///
/// `pot` keeps the atlas dimensions as powers of two (the effective maximum
/// becomes the largest power of two that is `<= max_size`). Returns
/// `(width, height, placements)`.
pub fn pack(
    rects: &[PackRect],
    max_size: u32,
    pot: bool,
) -> Result<(u32, u32, Vec<PlacedRect>), String> {
    if rects.is_empty() {
        return Err("no rectangles to pack".to_owned());
    }
    if max_size == 0 {
        return Err("--max-size must be greater than 0".to_owned());
    }
    let limit = if pot {
        largest_power_of_two(max_size)
    } else {
        max_size
    };
    if limit < 16 {
        return Err(format!(
            "--max-size {max_size} is too small for a {}-power-of-two atlas",
            if pot { "two" } else { "size" }
        ));
    }

    let mut sorted: Vec<&PackRect> = rects.iter().collect();
    sorted.sort_by(|a, b| {
        b.h.cmp(&a.h)
            .then_with(|| b.w.cmp(&a.w))
            .then_with(|| a.name.cmp(&b.name))
    });
    for rect in &sorted {
        if rect.w == 0 || rect.h == 0 {
            return Err(format!("sprite '{}' has a zero-sized cell", rect.name));
        }
        if rect.w > limit || rect.h > limit {
            return Err(format!(
                "sprite '{}' ({}x{}) does not fit in --max-size {limit}",
                rect.name, rect.w, rect.h
            ));
        }
    }

    let area: u64 = sorted
        .iter()
        .map(|rect| u64::from(rect.w) * u64::from(rect.h))
        .sum();
    let start = (isqrt_ceil(area) as u32)
        .max(64)
        .next_power_of_two()
        .min(limit);

    let mut width = start;
    let mut height = start;
    let mut grow_width = true;
    loop {
        if let Some(placements) = try_pack(&sorted, width, height) {
            return Ok((width, height, placements));
        }
        if width >= limit && height >= limit {
            let first = &sorted[0];
            return Err(format!(
                "sprite '{}' ({}x{}) does not fit: {} rects need {area} px but the sheet \
                 is capped at {limit}x{limit}",
                first.name,
                first.w,
                first.h,
                sorted.len()
            ));
        }
        if grow_width {
            width = width.saturating_mul(2).min(limit);
        } else {
            height = height.saturating_mul(2).min(limit);
        }
        grow_width = !grow_width;
    }
}

fn try_pack(sorted: &[&PackRect], width: u32, height: u32) -> Option<Vec<PlacedRect>> {
    let mut free = vec![Free {
        x: 0,
        y: 0,
        w: width,
        h: height,
    }];
    let mut placements = Vec::with_capacity(sorted.len());
    for rect in sorted {
        let mut best: Option<(u64, u64, u32, u32, usize)> = None;
        for (index, slot) in free.iter().enumerate() {
            if slot.w < rect.w || slot.h < rect.h {
                continue;
            }
            let leftover_x = u64::from(slot.w - rect.w);
            let leftover_y = u64::from(slot.h - rect.h);
            let key = (
                leftover_x.min(leftover_y),
                leftover_x.max(leftover_y),
                slot.y,
                slot.x,
            );
            let better = match best {
                None => true,
                Some((short, long, y, x, _)) => {
                    key.0 < short || (key.0 == short && (key.1, key.2, key.3) < (long, y, x))
                }
            };
            if better {
                best = Some((key.0, key.1, key.2, key.3, index));
            }
        }
        let (_, _, _, _, index) = best?;
        let slot = free[index];
        let placed = Free {
            x: slot.x,
            y: slot.y,
            w: rect.w,
            h: rect.h,
        };
        split_free(&mut free, &placed);
        placements.push(PlacedRect {
            name: rect.name.clone(),
            x: placed.x,
            y: placed.y,
            w: placed.w,
            h: placed.h,
        });
    }
    placements.sort_by(|a, b| a.name.cmp(&b.name));
    Some(placements)
}

/// MaxRects split: every free rect that intersects `placed` yields the
/// remainder on its four sides.
fn split_free(free: &mut Vec<Free>, placed: &Free) {
    let mut next = Vec::with_capacity(free.len() + 4);
    for slot in free.iter() {
        if !intersects(slot, placed) {
            next.push(*slot);
            continue;
        }
        if placed.x > slot.x {
            next.push(Free {
                x: slot.x,
                y: slot.y,
                w: placed.x - slot.x,
                h: slot.h,
            });
        }
        if placed.x + placed.w < slot.x + slot.w {
            next.push(Free {
                x: placed.x + placed.w,
                y: slot.y,
                w: slot.x + slot.w - (placed.x + placed.w),
                h: slot.h,
            });
        }
        let mid_x0 = slot.x.max(placed.x);
        let mid_x1 = (slot.x + slot.w).min(placed.x + placed.w);
        if placed.y > slot.y {
            next.push(Free {
                x: mid_x0,
                y: slot.y,
                w: mid_x1 - mid_x0,
                h: placed.y - slot.y,
            });
        }
        if placed.y + placed.h < slot.y + slot.h {
            next.push(Free {
                x: mid_x0,
                y: placed.y + placed.h,
                w: mid_x1 - mid_x0,
                h: slot.y + slot.h - (placed.y + placed.h),
            });
        }
    }
    next.retain(|slot| slot.w > 0 && slot.h > 0);
    *free = next;
}

fn intersects(a: &Free, b: &Free) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn largest_power_of_two(value: u32) -> u32 {
    if value == 0 {
        return 0;
    }
    1 << (31 - value.leading_zeros())
}

fn isqrt_ceil(area: u64) -> u64 {
    let mut root = (area as f64).sqrt() as u64;
    while root * root < area {
        root += 1;
    }
    while root > 0 && (root - 1) * (root - 1) >= area {
        root -= 1;
    }
    root
}

#[cfg(test)]
#[path = "atlas_pack_tests.rs"]
mod tests;
