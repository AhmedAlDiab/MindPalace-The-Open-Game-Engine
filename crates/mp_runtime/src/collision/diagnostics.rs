use crate::GameApp;

impl GameApp {
    /// Colliders omitted by the fixed-capacity broadphase in the current world.
    /// Rebuilds a private diagnostic grid using buffers allocated at app creation;
    /// does not consume events or change simulation state.
    pub fn dropped_colliders(&self) -> u32 {
        let mut grid = self.collision_diagnostics.borrow_mut();
        grid.rebuild(&self.world);
        grid.dropped()
    }
}
