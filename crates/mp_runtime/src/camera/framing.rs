//! Framing math uses wide intermediates to reject impossible requests atomically.
use super::{CameraBounds, CameraRig, MAX_REASONABLE_ZOOM, MIN_ZOOM};

#[derive(Clone, Copy, Debug)]
pub(super) struct Framing {
    min: [f32; 2],
    max: [f32; 2],
    padding: [f32; 2],
    viewport: [f32; 2],
}
impl CameraRig {
    /// Set zoom limits.
    pub fn set_zoom_limits(&mut self, min_zoom: f32, max_zoom: f32) -> bool {
        if !min_zoom.is_finite()
            || !max_zoom.is_finite()
            || min_zoom < MIN_ZOOM
            || min_zoom > max_zoom
            || max_zoom > MAX_REASONABLE_ZOOM
        {
            return false;
        }
        self.min_zoom = min_zoom;
        self.max_zoom = max_zoom;
        self.zoom = self.zoom.clamp(min_zoom, max_zoom);
        true
    }
    /// Zoom limits.
    pub fn zoom_limits(&self) -> [f32; 2] {
        [self.min_zoom, self.max_zoom]
    }
    /// Fit bounds.
    pub fn fit_bounds(
        &mut self,
        min: [f32; 2],
        max: [f32; 2],
        padding: [f32; 2],
        viewport: [f32; 2],
    ) -> bool {
        let request = Framing {
            min,
            max,
            padding,
            viewport,
        };
        if request.solve(self.bounds, self.zoom_limits()).is_none() {
            return false;
        }
        self.framing = Some(request);
        self.follow = None;
        true
    }
    /// Snap to bounds.
    pub fn snap_to_bounds(
        &mut self,
        min: [f32; 2],
        max: [f32; 2],
        padding: [f32; 2],
        viewport: [f32; 2],
    ) -> bool {
        let request = Framing {
            min,
            max,
            padding,
            viewport,
        };
        let Some((position, zoom)) = request.solve(self.bounds, self.zoom_limits()) else {
            return false;
        };
        self.position = position;
        self.zoom = zoom;
        self.follow = None;
        self.framing = Some(request);
        true
    }
    pub(super) fn step_framing(&mut self, viewport: [f32; 2]) {
        let Some(mut request) = self.framing else {
            return;
        };
        request.viewport = viewport;
        let Some((position, zoom)) = request.solve(self.bounds, self.zoom_limits()) else {
            return;
        };
        self.framing = Some(request);
        for (value, target) in self.position.iter_mut().zip(position) {
            *value = converge(*value, target, self.smoothing);
        }
        self.zoom = converge(self.zoom, zoom, self.smoothing);
    }
}
fn converge(value: f32, target: f32, smoothing: f32) -> f32 {
    if smoothing == 0. || (target - value).abs() < 1e-4 {
        target
    } else {
        (f64::from(value) + f64::from(smoothing) * (f64::from(target) - f64::from(value))) as f32
    }
}
impl Framing {
    fn solve(self, bounds: Option<CameraBounds>, limits: [f32; 2]) -> Option<([f32; 2], f32)> {
        let mut low = f64::from(limits[0]);
        let mut high = f64::from(limits[1].min(MAX_REASONABLE_ZOOM));
        let mut lower = [0.; 2];
        let mut upper = [0.; 2];
        let world = bounds.map(|b| {
            [
                (f64::from(b.min_x), f64::from(b.max_x)),
                (f64::from(b.min_y), f64::from(b.max_y)),
            ]
        });
        for i in 0..2 {
            if ![self.min[i], self.max[i], self.padding[i], self.viewport[i]]
                .iter()
                .all(|v| v.is_finite())
                || self.min[i] > self.max[i]
                || self.padding[i] < 0.
                || self.viewport[i] <= 0.
            {
                return None;
            }
            lower[i] = f64::from(self.min[i]) - f64::from(self.padding[i]);
            upper[i] = f64::from(self.max[i]) + f64::from(self.padding[i]);
            let size = upper[i] - lower[i];
            let size = if size <= 0. { 1. } else { size };
            {
                high = high.min(f64::from(self.viewport[i]) / size);
            }
            if let Some(w) = world {
                let width = w[i].1 - w[i].0;
                if width <= 0. {
                    return None;
                }
                low = low.max(f64::from(self.viewport[i]) / width);
            }
        }
        if low > high {
            return None;
        }
        let zoom = high as f32;
        let mut center = [0.; 2];
        for i in 0..2 {
            let half = f64::from(self.viewport[i]) / (2. * f64::from(zoom));
            let mut a = upper[i] - half;
            let mut b = lower[i] + half;
            if let Some(w) = world {
                a = a.max(w[i].0 + half);
                b = b.min(w[i].1 - half);
            }
            // Allow only the rounding error caused by the final f32 zoom.
            let tolerance = (half.abs() + 1.) * 2e-7;
            if a > b + tolerance {
                return None;
            }
            let midpoint = lower[i] * 0.5 + upper[i] * 0.5;
            center[i] = midpoint.max(a.min(b)).min(b.max(a)) as f32;
            if !center[i].is_finite() {
                return None;
            }
        }
        Some((center, zoom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_and_framed_zoom_share_global_bounds() {
        let mut r = CameraRig::new(&mp_schema::Camera2D::centered_on(200, 100), 42);
        assert_eq!(r.zoom_limits(), [0.01, crate::MAX_REASONABLE_ZOOM]);
        assert!(r.set_zoom_limits(0.01, MAX_REASONABLE_ZOOM));
        r.set_zoom(f32::MAX);
        assert_eq!(r.zoom, MAX_REASONABLE_ZOOM);
        r.set_zoom(f32::NAN);
        assert!(!r.set_zoom_limits(1., MAX_REASONABLE_ZOOM.next_up()));
        assert_eq!(r.zoom_limits(), [0.01, MAX_REASONABLE_ZOOM]);
        assert_eq!(r.zoom, MAX_REASONABLE_ZOOM);
        r.set_zoom(-1.);
        assert_eq!(r.zoom, 0.01);
    }
    #[test]
    fn camera_point_fit_produces_finite_reasonable_zoom() {
        let mut r = CameraRig::new(&mp_schema::Camera2D::centered_on(200, 100), 42);
        assert!(r.snap_to_bounds([0.; 2], [0.; 2], [0.; 2], [4096.; 2]));
        assert_eq!(r.zoom, MAX_REASONABLE_ZOOM);
    }
    #[test]
    fn set_zoom_limits_accepts_0_01_floor() {
        let mut r = CameraRig::new(&mp_schema::Camera2D::centered_on(200, 100), 42);
        assert!(r.set_zoom_limits(0.01, 4.));
    }
    #[test]
    fn transient_invalid_viewport_preserves_framing_and_recovers() {
        let mut rig = CameraRig::new(&mp_schema::Camera2D::centered_on(200, 100), 42);
        assert!(rig.fit_bounds([10., 20.], [110., 70.], [0.; 2], [200., 100.]));
        let before = (rig.position, rig.zoom);
        rig.step_framing([0., 0.]);
        assert_eq!((rig.position, rig.zoom), before);
        assert!(rig.framing.is_some());
        rig.step_framing([200., 100.]);
        assert_eq!((rig.position, rig.zoom), ([60., 45.], 2.));
    }
    #[test]
    fn smoothed_fit_converges_exactly_instead_of_stalling() {
        let mut rig = CameraRig::new(&mp_schema::Camera2D::centered_on(200, 100), 42);
        rig.set_smoothing(0.05);
        assert!(rig.fit_bounds([10., 20.], [110., 70.], [0.; 2], [200., 100.]));
        for _ in 0..1000 {
            rig.step_framing([200., 100.]);
        }
        assert_eq!((rig.position, rig.zoom), ([60., 45.], 2.));
        assert_eq!(converge(1., 1.00001, 0.), 1.00001);
    }
}
