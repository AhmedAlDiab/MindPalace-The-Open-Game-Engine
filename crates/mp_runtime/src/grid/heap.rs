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
