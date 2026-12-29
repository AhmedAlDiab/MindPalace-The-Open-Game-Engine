//! World-to-canvas projection and canvas-to-ray unprojection for [`Camera3D`].

use crate::camera::{Camera3D, Mat4, Projection3D, look_at_basis, mat_mul};

fn mul_vec4(m: &Mat4, v: [f32; 4]) -> [f32; 4] {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2] + m[3][0] * v[3],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2] + m[3][1] * v[3],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2] + m[3][2] * v[3],
        m[0][3] * v[0] + m[1][3] * v[1] + m[2][3] * v[2] + m[3][3] * v[3],
    ]
}

fn normalize3(v: [f32; 3]) -> Option<[f32; 3]> {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !len_sq.is_finite() || len_sq <= 1.0e-12 {
        return None;
    }
    let inv = len_sq.sqrt().recip();
    Some([v[0] * inv, v[1] * inv, v[2] * inv])
}

fn valid_viewport(viewport: [f32; 2]) -> Option<f32> {
    if !viewport[0].is_finite()
        || !viewport[1].is_finite()
        || viewport[0] <= 0.0
        || viewport[1] <= 0.0
    {
        return None;
    }
    Some(viewport[0] / viewport[1])
}

impl Camera3D {
    fn validated_basis_and_frustum(&self, aspect: f32) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
        if !aspect.is_finite() || aspect <= 0.0 {
            return None;
        }
        if !self.near.is_finite()
            || !self.far.is_finite()
            || self.far <= self.near
            || (self.far - self.near) <= 1.0e-6
        {
            return None;
        }
        match self.projection {
            Projection3D::Perspective { fov_y_radians } => {
                if self.near <= 0.0
                    || !fov_y_radians.is_finite()
                    || fov_y_radians <= 0.0
                    || fov_y_radians >= core::f32::consts::PI
                {
                    return None;
                }
                let half_h = (fov_y_radians * 0.5).tan();
                if !half_h.is_finite() || half_h <= 1.0e-6 {
                    return None;
                }
            }
            Projection3D::Orthographic { half_height } => {
                if !half_height.is_finite() || half_height <= 0.0 {
                    return None;
                }
            }
        }
        look_at_basis(self.eye, self.target, self.up)
    }

    /// Project a world-space 3D point into top-left canvas pixel coordinates.
    ///
    /// Returns `None` if `viewport` is zero/non-finite, the camera basis or
    /// frustum is degenerate, `world_point` is non-finite, or the point lies
    /// outside the camera `[near, far]` depth range.
    pub fn project_to_canvas(&self, viewport: [f32; 2], world_point: [f32; 3]) -> Option<[f32; 2]> {
        let aspect = valid_viewport(viewport)?;
        let _ = self.validated_basis_and_frustum(aspect)?;
        if !world_point.iter().all(|v| v.is_finite()) {
            return None;
        }
        let vp = mat_mul(&self.projection_matrix(aspect), &self.view_matrix());
        let clip = mul_vec4(&vp, [world_point[0], world_point[1], world_point[2], 1.0]);
        if !clip.iter().all(|v| v.is_finite()) || clip[3] <= 0.0 {
            return None;
        }
        let ndc_x = clip[0] / clip[3];
        let ndc_y = clip[1] / clip[3];
        let ndc_z = clip[2] / clip[3];
        // Reverse-Z clips valid depth to [0, 1]; reject points behind near or beyond far.
        if !ndc_x.is_finite()
            || !ndc_y.is_finite()
            || !ndc_z.is_finite()
            || !(0.0..=1.0).contains(&ndc_z)
        {
            return None;
        }
        let cx = (ndc_x * 0.5 + 0.5) * viewport[0];
        let cy = (0.5 - ndc_y * 0.5) * viewport[1];
        (cx.is_finite() && cy.is_finite()).then_some([cx, cy])
    }

    /// Unproject a top-left canvas pixel coordinate into a world-space ray
    /// `(origin, normalized_direction)`.
    ///
    /// Works for both perspective and orthographic cameras, including top-down
    /// cameras where `up` is parallel to the view direction. Returns `None` on
    /// degenerate cameras, frustums, or viewports.
    pub fn unproject_ray(
        &self,
        viewport: [f32; 2],
        canvas_pos: [f32; 2],
    ) -> Option<([f32; 3], [f32; 3])> {
        let aspect = valid_viewport(viewport)?;
        if !canvas_pos[0].is_finite() || !canvas_pos[1].is_finite() {
            return None;
        }
        let (right, up, forward) = self.validated_basis_and_frustum(aspect)?;
        let ndc_x = (canvas_pos[0] / viewport[0]) * 2.0 - 1.0;
        let ndc_y = 1.0 - (canvas_pos[1] / viewport[1]) * 2.0;

        match self.projection {
            Projection3D::Perspective { fov_y_radians } => {
                let half_h = (fov_y_radians * 0.5).tan();
                let half_w = half_h * aspect;
                let dir = normalize3([
                    forward[0] + right[0] * ndc_x * half_w + up[0] * ndc_y * half_h,
                    forward[1] + right[1] * ndc_x * half_w + up[1] * ndc_y * half_h,
                    forward[2] + right[2] * ndc_x * half_w + up[2] * ndc_y * half_h,
                ])?;
                Some((self.eye, dir))
            }
            Projection3D::Orthographic { half_height } => {
                let half_w = half_height * aspect;
                let origin = [
                    self.eye[0] + right[0] * ndc_x * half_w + up[0] * ndc_y * half_height,
                    self.eye[1] + right[1] * ndc_x * half_w + up[1] * ndc_y * half_height,
                    self.eye[2] + right[2] * ndc_x * half_w + up[2] * ndc_y * half_height,
                ];
                Some((origin, forward))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn approx(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn perspective_project_and_unproject_round_trip() {
        let cam = Camera3D::new(
            [0.0, 2.0, 6.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            core::f32::consts::FRAC_PI_3,
            0.1,
            100.0,
        );
        let vp = [800.0, 600.0];
        let pt = [1.25, -0.5, 0.5];
        let px = cam.project_to_canvas(vp, pt).expect("projected");
        let (origin, dir) = cam.unproject_ray(vp, px).expect("ray");
        // Intersect ray with distance from origin to pt.
        let dist = sub3(pt, origin);
        let t = dist[0] * dir[0] + dist[1] * dir[1] + dist[2] * dir[2];
        let hit = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        assert!(approx(hit[0], pt[0], 1e-3));
        assert!(approx(hit[1], pt[1], 1e-3));
        assert!(approx(hit[2], pt[2], 1e-3));
    }

    #[test]
    fn orthographic_project_and_unproject_round_trip() {
        let cam = Camera3D::orthographic(
            [0.0, 0.0, 10.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            5.0,
            0.1,
            100.0,
        );
        let vp = [1000.0, 500.0];
        let pt = [2.0, -1.5, 0.0];
        let px = cam.project_to_canvas(vp, pt).expect("projected");
        let (origin, dir) = cam.unproject_ray(vp, px).expect("ray");
        assert!(approx(dir[2], -1.0, 1e-4));
        assert!(approx(origin[0], pt[0], 1e-3));
        assert!(approx(origin[1], pt[1], 1e-3));
    }

    #[test]
    fn top_down_parallel_up_round_trips() {
        let cam = Camera3D::new(
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            core::f32::consts::FRAC_PI_3,
            0.1,
            100.0,
        );
        let vp = [640.0, 480.0];
        let pt = [1.5, 0.0, -2.0];
        let px = cam.project_to_canvas(vp, pt).expect("projected");
        let (origin, dir) = cam.unproject_ray(vp, px).expect("ray");
        let dist = sub3(pt, origin);
        let t = dist[0] * dir[0] + dist[1] * dir[1] + dist[2] * dir[2];
        let hit = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        assert!(approx(hit[0], pt[0], 1e-3));
        assert!(approx(hit[1], pt[1], 1e-3));
        assert!(approx(hit[2], pt[2], 1e-3));
    }

    #[test]
    fn rejects_behind_camera_beyond_far_degenerate_and_zero_viewport() {
        let cam = Camera3D::new(
            [0.0, 0.0, 5.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            core::f32::consts::FRAC_PI_3,
            0.1,
            10.0,
        );
        assert_eq!(cam.project_to_canvas([0.0, 600.0], [0.0, 0.0, 0.0]), None);
        assert_eq!(
            cam.project_to_canvas([800.0, 600.0], [0.0, 0.0, 10.0]),
            None
        );
        // Beyond far plane (camera at z=5 looking down -Z with far=10 -> min z=-5).
        assert_eq!(
            cam.project_to_canvas([800.0, 600.0], [0.0, 0.0, -20.0]),
            None
        );
        assert_eq!(cam.unproject_ray([800.0, 0.0], [400.0, 300.0]), None);

        let degenerate = [
            Camera3D::new([0.0; 3], [0.0; 3], [0.0, 1.0, 0.0], 1.0, 0.1, 10.0),
            Camera3D::new([0.0, 0.0, 5.0], [0.0; 3], [0.0, 1.0, 0.0], 1.0, 10.0, 5.0),
            Camera3D::new([0.0, 0.0, 5.0], [0.0; 3], [0.0, 1.0, 0.0], 1.0, 0.0, 10.0),
            Camera3D::new(
                [0.0, 0.0, 5.0],
                [0.0; 3],
                [0.0, 1.0, 0.0],
                f32::NAN,
                0.1,
                10.0,
            ),
            Camera3D::orthographic([0.0, 0.0, 5.0], [0.0; 3], [0.0, 1.0, 0.0], 0.0, 0.1, 10.0),
        ];
        for bad in degenerate {
            assert_eq!(bad.project_to_canvas([800.0, 600.0], [0.0; 3]), None);
            assert_eq!(bad.unproject_ray([800.0, 600.0], [400.0, 300.0]), None);
        }
    }
}
