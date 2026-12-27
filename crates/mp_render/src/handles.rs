//! Generational handle IDs and internal slot arena for backend-agnostic GPU resources.

use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_ARENA_ID: AtomicU32 = AtomicU32::new(1);

/// Allocate a process-unique non-zero device/backend arena identifier.
pub(crate) fn next_arena_id() -> NonZeroU32 {
    loop {
        let id = NEXT_ARENA_ID.fetch_add(1, Ordering::Relaxed);
        if let Some(nz) = NonZeroU32::new(id) {
            return nz;
        }
    }
}

macro_rules! define_handle {
    ($name:ident, $doc:expr) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name {
            arena: NonZeroU32,
            index: u32,
            generation: NonZeroU32,
        }

        impl $name {
            pub(crate) const fn new(arena: NonZeroU32, index: u32, generation: NonZeroU32) -> Self {
                Self {
                    arena,
                    index,
                    generation,
                }
            }

            /// Device or backend arena identifier.
            pub const fn arena(self) -> NonZeroU32 {
                self.arena
            }

            /// Index.
            pub const fn index(self) -> u32 {
                self.index
            }

            /// Generation.
            pub const fn generation(self) -> NonZeroU32 {
                self.generation
            }

            /// Raw `(index, generation)` tuple for diagnostics or tests.
            pub const fn raw(self) -> (u32, u32) {
                (self.index, self.generation.get())
            }
        }
    };
}

define_handle!(
    BufferId,
    "Handle to a vertex, index, uniform, or staging buffer."
);
define_handle!(
    TextureId,
    "Handle to a 2D sampled, offscreen color, or depth/stencil texture."
);
define_handle!(
    SamplerId,
    "Handle to a texture filtering/addressing sampler."
);
define_handle!(
    BindGroupLayoutId,
    "Handle to a resource bind-group layout schema."
);
define_handle!(
    BindGroupId,
    "Handle to a bound set of buffers, textures, and samplers."
);
define_handle!(PipelineId, "Handle to a compiled graphics render pipeline.");
define_handle!(
    RenderTargetId,
    "Handle to an offscreen render target (color + optional depth)."
);

/// Identifier for a `ViewportNode` within a single frame's `RenderGraph`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u16);

/// Color render-pass destination: active surface or an offscreen render target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderTargetRef {
    /// Active swapchain or primary headless output target for the frame.
    Surface,
    /// First-class offscreen target created via `GpuBackend::create_render_target`.
    Offscreen(RenderTargetId),
}

struct SlotEntry<T> {
    generation: NonZeroU32,
    value: Option<T>,
}

/// O(1) generational arena backing handle lookups across backends.
pub(crate) struct SlotArena<T> {
    arena_id: NonZeroU32,
    entries: Vec<SlotEntry<T>>,
    free: Vec<u32>,
    live: usize,
}

impl<T> Default for SlotArena<T> {
    fn default() -> Self {
        Self::with_arena(next_arena_id())
    }
}

#[allow(dead_code)]
impl<T> SlotArena<T> {
    pub(crate) fn with_arena(arena_id: NonZeroU32) -> Self {
        Self {
            arena_id,
            entries: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    pub(crate) fn arena_id(&self) -> NonZeroU32 {
        self.arena_id
    }

    pub(crate) fn insert(&mut self, value: T) -> (u32, NonZeroU32) {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            let entry = &mut self.entries[index as usize];
            debug_assert!(entry.value.is_none());
            entry.value = Some(value);
            (index, entry.generation)
        } else {
            let index = u32::try_from(self.entries.len()).expect("GPU handle arena exhausted");
            let generation = NonZeroU32::MIN;
            self.entries.push(SlotEntry {
                generation,
                value: Some(value),
            });
            (index, generation)
        }
    }

    pub(crate) fn get(&self, arena: NonZeroU32, index: u32, generation: NonZeroU32) -> Option<&T> {
        if arena != self.arena_id {
            return None;
        }
        let entry = self.entries.get(index as usize)?;
        if entry.generation == generation {
            entry.value.as_ref()
        } else {
            None
        }
    }

    pub(crate) fn get_mut(
        &mut self,
        arena: NonZeroU32,
        index: u32,
        generation: NonZeroU32,
    ) -> Option<&mut T> {
        if arena != self.arena_id {
            return None;
        }
        let entry = self.entries.get_mut(index as usize)?;
        if entry.generation == generation {
            entry.value.as_mut()
        } else {
            None
        }
    }

    pub(crate) fn remove(
        &mut self,
        arena: NonZeroU32,
        index: u32,
        generation: NonZeroU32,
    ) -> Option<T> {
        if arena != self.arena_id {
            return None;
        }
        let entry = self.entries.get_mut(index as usize)?;
        if entry.generation != generation {
            return None;
        }
        let value = entry.value.take()?;
        self.live -= 1;
        entry.generation = next_generation(entry.generation);
        self.free.push(index);
        Some(value)
    }

    pub(crate) fn live_count(&self) -> usize {
        self.live
    }
}

fn next_generation(current: NonZeroU32) -> NonZeroU32 {
    NonZeroU32::new(current.get().wrapping_add(1)).unwrap_or(NonZeroU32::MIN)
}
