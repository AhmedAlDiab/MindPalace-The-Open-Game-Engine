//! Fixed-stage registration and dispatch.

use crate::{FixedStage, FixedSystem, GameApp};

impl GameApp {
    /// Register a fixed system. Systems run in insertion order per stage.
    /// Systems registered during a tick start on the next tick.
    pub fn add_fixed_system(&mut self, stage: FixedStage, system: FixedSystem) {
        self.fixed_systems.entry(stage).or_default().push(system);
    }

    /// Register a boxed stateful fixed system. Runs after function-pointer systems
    /// in the same stage with zero per-tick heap allocations after registration.
    /// Systems registered during a tick start on the next tick.
    pub fn add_fixed_system_boxed(
        &mut self,
        stage: FixedStage,
        f: Box<dyn FnMut(&mut GameApp) + Send>,
    ) {
        self.fixed_systems_boxed.entry(stage).or_default().push(f);
    }

    /// Whether a compiled plugin registered any fixed systems.
    ///
    /// Declarative scenes have none, so the legacy pointer teleport remains
    /// available to the M1 preview. Compiled games always receive typed
    /// [`TouchEvent`](crate::TouchEvent)s and own their steering.
    pub fn has_fixed_systems(&self) -> bool {
        // Only registration creates a stage. Its vector may be on the stack
        // while a boxed callback queries the app.
        self.runtime_hook.is_some()
            || !self.fixed_systems.is_empty()
            || !self.fixed_systems_boxed.is_empty()
    }

    /// Capture both limits before the tick so later stages also defer additions.
    pub(super) fn fixed_system_counts(&self, stage: FixedStage) -> (usize, usize) {
        (
            self.fixed_systems.get(&stage).map_or(0, Vec::len),
            self.fixed_systems_boxed.get(&stage).map_or(0, Vec::len),
        )
    }

    /// Run the captured prefix of each registration list, pointers first.
    pub(super) fn run_fixed_systems(
        &mut self,
        stage: FixedStage,
        (len, boxed_len): (usize, usize),
    ) {
        for index in 0..len {
            // Copy the next pointer out so the immutable borrow of the table
            // ends before the system runs with `&mut self`. No panicking index:
            // a system that unregisters its stage simply stops the walk.
            let next = if let Some(systems) = self.fixed_systems.get(&stage) {
                systems.get(index).copied()
            } else {
                None
            };
            let Some(system) = next else {
                break;
            };
            system(self);
        }
        if boxed_len == 0 {
            return;
        }
        // Keep the tree node in place and put the original allocation back.
        // Registrations made by these callbacks go after all older entries.
        if let Some(systems) = self.fixed_systems_boxed.get_mut(&stage) {
            let mut boxed = std::mem::take(systems);
            for system in boxed.iter_mut().take(boxed_len) {
                system(self);
            }
            let pending = self.fixed_systems_boxed.entry(stage).or_default();
            boxed.append(pending);
            *pending = boxed;
        }
    }
}
