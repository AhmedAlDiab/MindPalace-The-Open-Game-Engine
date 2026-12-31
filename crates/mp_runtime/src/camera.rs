//! Fixed-step camera follow and an independent deterministic trauma stream.
use mp_core::{DeterministicRng, StableId};
use mp_render_2d::CameraView;
use mp_schema::Camera2D;
mod framing;
pub use mp_schema::{MAX_REASONABLE_ZOOM, MIN_ZOOM};

#[derive(Clone, Copy, Debug, PartialEq)]
/// World-space view-rectangle bounds that the camera's visible viewport is
/// clamped inside.
///
/// The camera's center position is clamped to
/// `[min_x + half_view_w ..= max_x - half_view_w]` and
/// `[min_y + half_view_h ..= max_y - half_view_h]` (or centered when the world
/// is smaller than the viewport).
pub struct CameraBounds {
    /// Minimum X.
    pub min_x: f32,
    /// Maximum X.
    pub max_x: f32,
    /// Minimum Y.
    pub min_y: f32,
    /// Maximum Y.
    pub max_y: f32,
}

impl CameraBounds {
    /// Create view-rectangle bounds spanning `[0..=width, 0..=height]`.
    pub fn from_world_size(width: f32, height: f32) -> Self {
        Self {
            min_x: 0.0,
            max_x: width.max(0.0),
            min_y: 0.0,
            max_y: height.max(0.0),
        }
    }

    /// Convert allowed camera-center coordinates into view-rectangle bounds
    /// for a viewport of size `(view_w, view_h)`.
    pub fn from_center_range(
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        view_w: f32,
        view_h: f32,
    ) -> Self {
        let hw = view_w.max(0.0) * 0.5;
        let hh = view_h.max(0.0) * 0.5;
        Self {
            min_x: min_x - hw,
            max_x: max_x + hw,
            min_y: min_y - hh,
            max_y: max_y + hh,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Camera shake config.
pub struct CameraShakeConfig {
    /// Maximum offset in pixels.
    pub max_offset_px: [f32; 2],
    /// Maximum rotation in radians.
    pub max_rotation_rad: f32,
    /// Decay per in seconds.
    pub decay_per_sec: f32,
}
impl Default for CameraShakeConfig {
    fn default() -> Self {
        Self {
            max_offset_px: [8.0; 2],
            max_rotation_rad: 0.04,
            decay_per_sec: 1.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Camera follow enumeration.
pub enum CameraFollow {
    /// Entity variant.
    Entity(StableId),
    /// Point variant.
    Point([f32; 2]),
}

#[derive(Clone, Debug)]
/// Camera rig.
pub struct CameraRig {
    position: [f32; 2],
    zoom: f32,
    min_zoom: f32,
    max_zoom: f32,
    framing: Option<framing::Framing>,
    follow: Option<CameraFollow>,
    smoothing: f32,
    deadzone: [f32; 2],
    bounds: Option<CameraBounds>,
    shake: CameraShakeConfig,
    trauma: f32,
    offset_px: [f32; 2],
    rotation: f32,
    pixel_perfect: bool,
    rng: DeterministicRng,
}

impl CameraRig {
    /// Create a new instance.
    pub fn new(camera: &Camera2D, seed: u64) -> Self {
        let mut rig = Self {
            position: [camera.x, camera.y],
            zoom: 1.,
            min_zoom: MIN_ZOOM,
            max_zoom: MAX_REASONABLE_ZOOM,
            framing: None,
            follow: None,
            smoothing: 1.,
            deadzone: [0.; 2],
            bounds: None,
            shake: CameraShakeConfig::default(),
            trauma: 0.,
            offset_px: [0.; 2],
            rotation: 0.,
            pixel_perfect: camera.pixel_perfect,
            rng: DeterministicRng::new(seed ^ 0x4341_4D45_5241_3244),
        };
        rig.set_zoom(camera.zoom);
        rig
    }
    /// Return whether rendered camera coordinates snap to integer pixels.
    pub fn pixel_perfect(&self) -> bool {
        self.pixel_perfect
    }
    /// Enable or disable integer pixel snapping on rendered camera coordinates.
    pub fn set_pixel_perfect(&mut self, enabled: bool) {
        self.pixel_perfect = enabled;
    }
    /// Set position.
    pub fn set_position(&mut self, position: [f32; 2]) {
        if finite_pair(position) {
            self.framing = None;
            self.position = position;
        }
    }
    /// Set zoom.
    pub fn set_zoom(&mut self, zoom: f32) {
        if zoom.is_finite() {
            self.framing = None;
            self.zoom = zoom.clamp(self.min_zoom, self.max_zoom);
        }
    }
    /// Set follow.
    pub fn set_follow(&mut self, target: Option<CameraFollow>) {
        if matches!(target,Some(CameraFollow::Point(p)) if !finite_pair(p)) {
            return;
        }
        self.follow = target;
        self.framing = None;
    }
    /// Set smoothing.
    pub fn set_smoothing(&mut self, factor: f32) {
        if factor.is_finite() {
            self.smoothing = factor.clamp(0., 1.);
        }
    }
    /// Set deadzone.
    pub fn set_deadzone(&mut self, half_extents: Option<[f32; 2]>) {
        let d = half_extents.unwrap_or([0.; 2]);
        if finite_pair(d) {
            self.deadzone = d.map(|v| v.max(0.));
        }
    }
    /// Set bounds.
    pub fn set_bounds(&mut self, bounds: Option<CameraBounds>) {
        if let Some(b) = bounds
            && (![b.min_x, b.max_x, b.min_y, b.max_y]
                .iter()
                .all(|v| v.is_finite())
                || b.min_x > b.max_x
                || b.min_y > b.max_y)
        {
            return;
        }
        self.bounds = bounds;
    }
    /// Set shake config.
    pub fn set_shake_config(&mut self, config: CameraShakeConfig) {
        if [
            config.max_offset_px[0],
            config.max_offset_px[1],
            config.max_rotation_rad,
            config.decay_per_sec,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
        {
            self.shake = config;
        }
    }
    /// Add trauma.
    pub fn add_trauma(&mut self, amount: f32) {
        if amount.is_finite() {
            self.trauma = (self.trauma + amount.max(0.)).min(1.);
        }
    }
    /// Trauma.
    pub fn trauma(&self) -> f32 {
        self.trauma
    }
    pub(crate) fn follow(&self) -> Option<CameraFollow> {
        self.follow
    }
    pub(crate) fn reload(&mut self, camera: &Camera2D, seed: u64) {
        self.set_position([camera.x, camera.y]);
        self.set_zoom(camera.zoom);
        self.trauma = 0.;
        self.offset_px = [0.; 2];
        self.rotation = 0.;
        self.rng = DeterministicRng::new(seed ^ 0x4341_4D45_5241_3244);
    }
    pub(crate) fn step(&mut self, target: Option<[f32; 2]>, canvas: [f32; 2]) {
        self.step_framing(canvas);
        if let Some(target) = target.filter(|p| finite_pair(*p)) {
            for (i, t) in target.into_iter().enumerate() {
                let delta = t - self.position[i];
                let excess = delta.signum() * (delta.abs() - self.deadzone[i]).max(0.);
                if self.smoothing == 0. {
                    self.position[i] += excess;
                } else {
                    self.position[i] += self.smoothing * excess;
                }
            }
        }
        if self.trauma > 0. {
            let intensity = self.trauma * self.trauma;
            for (i, max) in self.shake.max_offset_px.into_iter().enumerate() {
                self.offset_px[i] = (self.rng.next_f32() * 2. - 1.) * intensity * max;
            }
            self.rotation =
                (self.rng.next_f32() * 2. - 1.) * intensity * self.shake.max_rotation_rad;
            self.trauma = (self.trauma
                - self.shake.decay_per_sec * (mp_core::FIXED_TIMESTEP_SECS as f32))
                .max(0.);
        } else {
            self.offset_px = [0.; 2];
            self.rotation = 0.;
        }
        self.position = self.clamp(self.position, canvas, 0.);
    }
    fn clamp(&self, position: [f32; 2], canvas: [f32; 2], rotation: f32) -> [f32; 2] {
        let Some(b) = self.bounds else {
            return position;
        };
        let (s, c) = mp_core::sin_cos_rad(rotation);
        let h = canvas.map(|v| v.max(1.) * 0.5 / self.zoom);
        let extent = [
            c.abs() * h[0] + s.abs() * h[1],
            s.abs() * h[0] + c.abs() * h[1],
        ];
        let ranges = [(b.min_x, b.max_x), (b.min_y, b.max_y)];
        std::array::from_fn(|i| {
            let (min, max) = ranges[i];
            if extent[i] >= (max - min) * 0.5 {
                min * 0.5 + max * 0.5
            } else {
                position[i].clamp(min + extent[i], max - extent[i])
            }
        })
    }
    /// View.
    pub fn view(&self, canvas_size: [f32; 2]) -> CameraView {
        let (s, c) = mp_core::sin_cos_rad(self.rotation);
        let [x, y] = self.offset_px.map(|v| v / self.zoom);
        let p = self.clamp(
            [
                self.position[0] + c * x - s * y,
                self.position[1] + s * x + c * y,
            ],
            canvas_size,
            self.rotation,
        );
        let [px, py] = if self.pixel_perfect {
            [p[0].round(), p[1].round()]
        } else {
            p
        };
        CameraView {
            x: px,
            y: py,
            zoom: self.zoom,
            rotation_rad: self.rotation,
        }
    }
    /// Screen to world.
    pub fn screen_to_world(&self, screen_px: [f32; 2], canvas_size: [f32; 2]) -> [f32; 2] {
        self.view(canvas_size)
            .screen_to_world(screen_px, canvas_size)
    }
    /// Clamped camera view without presentation-only shake.
    pub fn unshaken_view(&self, canvas_size: [f32; 2]) -> CameraView {
        let [x, y] = self.clamp(self.position, canvas_size, 0.);
        let (x, y) = if self.pixel_perfect {
            (x.round(), y.round())
        } else {
            (x, y)
        };
        CameraView {
            x,
            y,
            zoom: self.zoom,
            rotation_rad: 0.,
        }
    }
    /// Project through the clamped camera without presentation-only shake.
    pub fn screen_to_world_unshaken(&self, screen_px: [f32; 2], canvas_size: [f32; 2]) -> [f32; 2] {
        self.unshaken_view(canvas_size)
            .screen_to_world(screen_px, canvas_size)
    }
    /// Project a world point through the clamped camera without presentation-only shake.
    pub fn world_to_screen_unshaken(&self, world: [f32; 2], canvas_size: [f32; 2]) -> [f32; 2] {
        self.unshaken_view(canvas_size)
            .world_to_screen(world, canvas_size)
    }
    /// World to screen.
    pub fn world_to_screen(&self, world: [f32; 2], canvas_size: [f32; 2]) -> [f32; 2] {
        self.view(canvas_size).world_to_screen(world, canvas_size)
    }
}
fn finite_pair(p: [f32; 2]) -> bool {
    p.iter().all(|v| v.is_finite())
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;
