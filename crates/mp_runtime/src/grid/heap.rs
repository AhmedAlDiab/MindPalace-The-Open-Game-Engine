//! Fixed-capacity binary min-heap helpers for deterministic search ordering.

pub(crate) fn heap_push<T: Ord>(heap: &mut [T], len: &mut usize, item: T) {
    if *len >= heap.len() {
        return;
    }
    let mut i = *len;
    heap[i] = item;
    *len += 1;
    while i > 0 {
        let parent = (i - 1) / 2;
        if heap[i] >= heap[parent] {
            break;
        }
        heap.swap(i, parent);
        i = parent;
    }
}

pub(crate) fn heap_pop<T: Ord + Copy>(heap: &mut [T], len: &mut usize) -> Option<T> {
    if *len == 0 {
        return None;
    }
    let top = heap[0];
    *len -= 1;
    if *len > 0 {
        heap[0] = heap[*len];
        let mut i = 0;
        loop {
            let (left, right, mut best) = (i * 2 + 1, i * 2 + 2, i);
            if left < *len && heap[left] < heap[best] {
                best = left;
            }
            if right < *len && heap[right] < heap[best] {
                best = right;
            }
            if best == i {
                break;
            }
            heap.swap(i, best);
            i = best;
        }
    }
    Some(top)
}

/// Sentinel stored in `pos[node]` when `node` is not currently in the heap.
pub(crate) const HEAP_NONE: u32 = u32::MAX;

/// Push `(f, g, node)` or decrease its priority in place if `node` is already open.
/// Each node occupies at most one slot, so the heap can never overflow `N`.
pub(crate) fn indexed_push_or_decrease(
    heap: &mut [(u32, u32, u32)],
    pos: &mut [u32],
    len: &mut usize,
    item: (u32, u32, u32),
) {
    let node = item.2 as usize;
    let existing = pos[node];
    let mut i = if existing != HEAP_NONE && (existing as usize) < *len {
        let idx = existing as usize;
        heap[idx] = item;
        idx
    } else if *len < heap.len() {
        let idx = *len;
        heap[idx] = item;
        pos[node] = idx as u32;
        *len += 1;
        idx
    } else {
        return;
    };
    while i > 0 {
        let parent = (i - 1) / 2;
        if heap[i] >= heap[parent] {
            break;
        }
        heap.swap(i, parent);
        pos[heap[i].2 as usize] = i as u32;
        pos[heap[parent].2 as usize] = parent as u32;
        i = parent;
    }
}

/// Pop the minimum `(f, g, node)` entry and clear `pos[node]` to [`HEAP_NONE`].
pub(crate) fn indexed_pop(
    heap: &mut [(u32, u32, u32)],
    pos: &mut [u32],
    len: &mut usize,
) -> Option<(u32, u32, u32)> {
    if *len == 0 {
        return None;
    }
    let top = heap[0];
    pos[top.2 as usize] = HEAP_NONE;
    *len -= 1;
    if *len > 0 {
        let last = heap[*len];
        heap[0] = last;
        pos[last.2 as usize] = 0;
        let mut i = 0;
        loop {
            let (left, right, mut best) = (i * 2 + 1, i * 2 + 2, i);
            if left < *len && heap[left] < heap[best] {
                best = left;
            }
            if right < *len && heap[right] < heap[best] {
                best = right;
            }
            if best == i {
                break;
            }
            heap.swap(i, best);
            pos[heap[i].2 as usize] = i as u32;
            pos[heap[best].2 as usize] = best as u32;
            i = best;
        }
    }
    Some(top)
}
