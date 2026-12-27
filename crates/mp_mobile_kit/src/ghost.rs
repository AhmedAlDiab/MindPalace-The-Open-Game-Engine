//! Fixed-capacity ghost/trail ring buffer and multi-agent handoff container.

/// Fixed-capacity ring buffer for visual-slip replay trails and beat overlays.
#[derive(Clone, Copy, Debug)]
pub struct GhostRecorder<T: Copy + Default, const N: usize> {
    slots: [T; N],
    head: usize,
    len: usize,
}

impl<T: Copy + Default, const N: usize> Default for GhostRecorder<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default, const N: usize> GhostRecorder<T, N> {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            slots: [T::default(); N],
            head: 0,
            len: 0,
        }
    }

    /// Capacity.
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Push a sample, overwriting the oldest sample when full.
    pub fn push(&mut self, sample: T) {
        if N == 0 {
            return;
        }
        let idx = (self.head + self.len) % N;
        self.slots[idx] = sample;
        if self.len < N {
            self.len += 1;
        } else {
            self.head = (self.head + 1) % N;
        }
    }

    /// Read sample at chronological offset (`0` = oldest, `len - 1` = latest).
    pub fn get_oldest(&self, index: usize) -> Option<T> {
        if index >= self.len || N == 0 {
            return None;
        }
        Some(self.slots[(self.head + index) % N])
    }

    /// Latest.
    pub fn latest(&self) -> Option<T> {
        if self.len == 0 {
            None
        } else {
            self.get_oldest(self.len - 1)
        }
    }

    /// Iterate chronologically from oldest to newest (zero heap allocations).
    pub fn iter_chronological(&self) -> impl Iterator<Item = T> + '_ {
        (0..self.len).filter_map(|i| self.get_oldest(i))
    }

    /// Copy up to `out.len()` newest samples chronologically into `out` for ghost handoff.
    pub fn handoff_slice(&self, out: &mut [T]) -> usize {
        let count = self.len.min(out.len());
        let start = self.len - count;
        for (i, dst) in out[..count].iter_mut().enumerate() {
            *dst = self.slots[(self.head + start + i) % N];
        }
        count
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }
}

/// Synchronized multi-agent trail container (e.g. 3-agent ghost handoffs).
#[derive(Clone, Copy, Debug)]
pub struct MultiAgentTrail<T: Copy + Default, const AGENTS: usize, const N: usize> {
    agents: [GhostRecorder<T, N>; AGENTS],
}

impl<T: Copy + Default, const AGENTS: usize, const N: usize> Default
    for MultiAgentTrail<T, AGENTS, N>
{
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default, const AGENTS: usize, const N: usize> MultiAgentTrail<T, AGENTS, N> {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            agents: core::array::from_fn(|_| GhostRecorder::new()),
        }
    }

    /// Record.
    pub fn record(&mut self, agent: usize, sample: T) -> bool {
        let Some(rec) = self.agents.get_mut(agent) else {
            return false;
        };
        rec.push(sample);
        true
    }

    /// Agent.
    pub fn agent(&self, agent: usize) -> Option<&GhostRecorder<T, N>> {
        self.agents.get(agent)
    }

    /// Synchronously push one sample per agent in lockstep.
    pub fn push_frame(&mut self, samples: [T; AGENTS]) {
        for (rec, sample) in self.agents.iter_mut().zip(samples) {
            rec.push(sample);
        }
    }

    /// Clear all.
    pub fn clear_all(&mut self) {
        for rec in &mut self.agents {
            rec.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_wraparound_and_three_agent_handoff() {
        let mut rec: GhostRecorder<u16, 4> = GhostRecorder::new();
        for v in 1..=6 {
            rec.push(v);
        }
        assert_eq!(rec.len(), 4);
        assert_eq!(rec.latest(), Some(6));
        let ordered: Vec<u16> = rec.iter_chronological().collect();
        assert_eq!(ordered, vec![3, 4, 5, 6]);
        let mut handoff = [0u16; 2];
        assert_eq!(rec.handoff_slice(&mut handoff), 2);
        assert_eq!(handoff, [5, 6]);

        let mut trio: MultiAgentTrail<u8, 3, 4> = MultiAgentTrail::new();
        trio.push_frame([1, 2, 3]);
        trio.push_frame([4, 5, 6]);
        assert_eq!(trio.agent(0).unwrap().latest(), Some(4));
        assert_eq!(trio.agent(1).unwrap().latest(), Some(5));
        assert_eq!(trio.agent(2).unwrap().latest(), Some(6));
        trio.clear_all();
        assert!(trio.agent(0).unwrap().is_empty());
    }
}
