//! Camera, CSM moonlight, 12-light rig, and twilight sky shader.

use mp_render_3d::{Camera3D, CsmConfig, DirectionalLight3D, LightRig3D, PointLight3D};

use super::props::brazier_positions;

pub const SKY_WGSL: &str = r#"
fn h21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    return fract(q.x * q.y + dot(q, q + 45.32));
}
fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> {
    let uv = in.uv;
    let zenith = vec3<f32>(0.0016, 0.0032, 0.011);
    let mid = vec3<f32>(0.0052, 0.010, 0.030);
    let horizon = vec3<f32>(0.016, 0.026, 0.058);
    var col = mix(zenith, mid, smoothstep(0.0, 0.45, uv.y));
    col = mix(col, horizon, smoothstep(0.32, 0.90, uv.y));
    // Crater-shaded luminous moon framed through the pointed Gothic arch.
    let mpos = u.p0.xy;
    let aspect = u.p0.z;
    let d = vec2<f32>((uv.x - mpos.x) * aspect, uv.y - mpos.y);
    let dist = length(d);
    let r = 0.052;
    let halo = exp(-dist * 3.4) * 0.16 + exp(-dist * 9.5) * 0.34;
    let disc = smoothstep(r + 0.005, r - 0.003, dist);
    let n = d / r;
    let nz = sqrt(max(0.0, 1.0 - dot(n, n)));
    let maria1 = smoothstep(0.55, 0.10, length(n - vec2<f32>(-0.24, -0.18)));
    let maria2 = smoothstep(0.45, 0.05, length(n - vec2<f32>(0.26, 0.12)));
    let maria3 = smoothstep(0.32, 0.04, length(n - vec2<f32>(-0.08, 0.36)));
    let crat_a = sin(n.x * 16.0 + n.y * 9.0) * cos(n.y * 14.0 - n.x * 7.0);
    let crat_b = sin(n.x * 31.0 - n.y * 23.0) * 0.5;
    let shade = (0.76 + 0.24 * nz)
        * (1.0 - maria1 * 0.24 - maria2 * 0.19 - maria3 * 0.16)
        * (0.93 + 0.07 * (crat_a * 0.6 + crat_b * 0.4));
    let terminator = smoothstep(-0.92, 0.25, n.x * -0.35 + n.y * -0.25 + nz * 0.65);
    let moon_col = mix(vec3<f32>(0.42, 0.52, 0.72), vec3<f32>(0.82, 0.89, 0.98), terminator) * shade;
    col = col + vec3<f32>(0.18, 0.32, 0.68) * halo;
    col = mix(col, moon_col, disc);
    // Crisp tiny pinpoint starfield.
    let grid = uv * vec2<f32>(280.0, 158.0);
    let cell = floor(grid);
    let f = fract(grid) - vec2<f32>(0.5);
    let rnd = h21(cell);
    let dot_mask = smoothstep(0.34, 0.08, length(f));
    let star = step(0.9935, rnd) * dot_mask * (1.0 - smoothstep(0.32, 0.72, uv.y));
    col = col + vec3<f32>(0.55, 0.70, 0.95) * star * (0.45 + 0.55 * fract(rnd * 13.7));
    // Wispy midnight clouds catching moonlight.
    let c1 = sin(uv.x * 11.0 + uv.y * 3.5) * cos(uv.x * 5.2 - uv.y * 7.8);
    let c2 = sin(uv.x * 19.0 - uv.y * 6.0);
    let cloud = smoothstep(0.22, 0.85, c1 * 0.7 + c2 * 0.3);
    col = col + vec3<f32>(0.015, 0.028, 0.055) * cloud * (1.0 - smoothstep(0.42, 0.88, uv.y));
    return vec4<f32>(col, 1.0);
}
"#;

pub fn camera() -> Camera3D {
    Camera3D::new(
        [-2.85, 3.95, 10.7],
        [0.10, 1.65, -1.5],
        [0.0, 1.0, 0.0],
        46.0_f32.to_radians(),
        0.2,
        65.0,
    )
}

pub fn moonlight() -> DirectionalLight3D {
    DirectionalLight3D {
        direction: [-0.62, -0.58, -0.52],
        color: [0.42, 0.58, 1.0],
        intensity: 0.56,
        ambient: [0.020, 0.028, 0.058],
        csm: CsmConfig {
            enabled: true,
            cascade_count: 3,
            cascade_resolution: 1024,
            shadow_distance: 38.0,
            split_lambda: 0.65,
            custom_splits: Some([10.0, 20.0, 38.0]),
            normal_bias: 0.025,
            depth_bias: 0.0012,
            shadow_strength: 0.94,
        },
    }
}

pub fn light_rig() -> LightRig3D {
    let mut rig = LightRig3D::new();
    // 8 warm flickering amber brazier point lights (#FF8C32).
    for (idx, p) in brazier_positions().iter().enumerate() {
        let flicker = if idx % 2 == 0 { 2.9 } else { 2.4 };
        rig.push_point(PointLight3D {
            position: [p[0], p[1] + 1.80, p[2]],
            range: 6.4,
            color: [1.0, 0.34, 0.04],
            intensity: flicker,
        });
    }
    // 2 vivid cyan Arcane Obelisk core + crown lights (#2EE6FF).
    rig.push_point(PointLight3D {
        position: [0.0, 2.1, -1.6],
        range: 9.2,
        color: [0.04, 0.78, 1.0],
        intensity: 3.6,
    });
    rig.push_point(PointLight3D {
        position: [0.0, 4.9, -1.6],
        range: 8.0,
        color: [0.10, 0.84, 1.0],
        intensity: 2.8,
    });
    // 1 cyan rim light off the Hero Knight's left-angled runeblade.
    rig.push_point(PointLight3D {
        position: [-2.45, 2.0, 3.65],
        range: 4.6,
        color: [0.08, 0.86, 1.0],
        intensity: 2.1,
    });
    // 1 warm amber-crimson rim highlight behind the Sanctum Sentinels.
    rig.push_point(PointLight3D {
        position: [2.8, 2.1, 0.6],
        range: 5.5,
        color: [1.0, 0.22, 0.08],
        intensity: 2.1,
    });
    assert_eq!(rig.len(), 12);
    rig
}

/// World positions & linear tints for projected 2D additive glow halos.
pub fn glow_anchors() -> Vec<([f32; 3], f32, [f32; 4])> {
    let mut out = Vec::with_capacity(22);
    for p in brazier_positions() {
        out.push(([p[0], p[1] + 1.44, p[2]], 190.0, [1.0, 0.32, 0.04, 0.50]));
        out.push(([p[0], p[1] + 1.48, p[2]], 84.0, [1.0, 0.72, 0.22, 0.68]));
    }
    // Obelisk core & crown cyan bloom.
    out.push(([0.0, 3.2, -1.6], 420.0, [0.04, 0.78, 1.0, 0.42]));
    out.push(([0.0, 4.9, -1.6], 230.0, [0.22, 0.90, 1.0, 0.34]));
    // Hero left-angled runeblade glow against dark stone.
    out.push(([-2.42, 2.05, 3.72], 145.0, [0.08, 0.90, 1.0, 0.54]));
    // Sentinel glowing eyes.
    out.push(([2.45, 2.52, 0.85], 76.0, [1.0, 0.24, 0.08, 0.48]));
    out.push(([-2.75, 2.52, -0.35], 76.0, [1.0, 0.24, 0.08, 0.48]));
    out
}
