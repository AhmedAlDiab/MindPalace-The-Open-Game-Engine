//! Orthographic camera, warm dusk CSM sunlight, 8 point lights & canyon sky.

use mp_render_3d::{Camera3D, CsmConfig, DirectionalLight3D, LightRig3D, PointLight3D};

pub const SKY_WGSL: &str = r#"
fn h21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> {
    let uv = in.uv;
    let top = vec3<f32>(0.012, 0.010, 0.034);
    let mid = vec3<f32>(0.088, 0.034, 0.072);
    let horizon = vec3<f32>(0.46, 0.135, 0.068);
    var col = mix(top, mid, smoothstep(0.0, 0.50, uv.y));
    col = mix(col, horizon, smoothstep(0.38, 0.94, uv.y));
    // Soft low dusk sun haze behind the left horizon.
    let sd = length(vec2<f32>((uv.x - u.p0.x) * u.p0.z, uv.y - u.p0.y));
    col = col + vec3<f32>(0.72, 0.30, 0.09) * exp(-sd * 3.2) * 0.65;
    col = col + vec3<f32>(1.0, 0.66, 0.28) * exp(-sd * 13.0) * 0.52;
    // Far hazy industrial skyline towers & factory stacks.
    let bx1 = floor(uv.x * 26.0);
    let h1 = 0.67 + 0.12 * h21(vec2<f32>(bx1, 3.0)) - 0.05 * step(0.75, h21(vec2<f32>(bx1, 7.0)));
    let mask1 = smoothstep(h1 - 0.005, h1 + 0.005, uv.y);
    col = mix(col, vec3<f32>(0.068, 0.034, 0.058), mask1);
    // Mid-ground industrial crane & tower silhouettes.
    let bx2 = floor(uv.x * 16.0);
    let h2 = 0.77 + 0.10 * h21(vec2<f32>(bx2, 11.0));
    let mask2 = smoothstep(h2 - 0.005, h2 + 0.005, uv.y);
    col = mix(col, vec3<f32>(0.032, 0.020, 0.040), mask2);
    // Faint distant city & warning lights on skyline towers.
    let lg = uv * vec2<f32>(160.0, 90.0);
    let lcell = floor(lg);
    let lf = fract(lg) - vec2<f32>(0.5);
    let lr = h21(lcell + vec2<f32>(17.0, 5.0));
    let lmask = mask1 * step(0.986, lr) * smoothstep(0.32, 0.06, length(lf)) * (1.0 - smoothstep(0.90, 0.99, uv.y));
    let lcol = mix(vec3<f32>(1.0, 0.62, 0.24), vec3<f32>(0.36, 0.82, 1.0), step(0.5, fract(lr * 11.3)));
    col = col + lcol * lmask * 0.65;
    return vec4<f32>(col, 1.0);
}
"#;

pub fn camera() -> Camera3D {
    Camera3D::orthographic(
        [16.5, 13.4, 16.5],
        [0.4, 0.35, 0.0],
        [0.0, 1.0, 0.0],
        7.45,
        2.0,
        70.0,
    )
}

pub fn dusk_sun() -> DirectionalLight3D {
    DirectionalLight3D {
        direction: [-0.62, -0.70, -0.35],
        color: [1.0, 0.82, 0.58],
        intensity: 1.25,
        ambient: [0.14, 0.17, 0.28],
        csm: CsmConfig {
            enabled: true,
            cascade_count: 3,
            cascade_resolution: 1024,
            shadow_distance: 56.0,
            split_lambda: 0.5,
            custom_splits: Some([28.0, 42.0, 56.0]),
            normal_bias: 0.03,
            depth_bias: 0.0012,
            shadow_strength: 0.86,
        },
    }
}

pub fn light_rig() -> LightRig3D {
    let mut rig = LightRig3D::new();
    // Vanguard cyan rail-cannon muzzle & rear thruster glow.
    rig.push_point(PointLight3D {
        position: [-1.25, 1.65, 0.45],
        range: 5.5,
        color: [0.10, 0.84, 1.0],
        intensity: 3.4,
    });
    rig.push_point(PointLight3D {
        position: [-3.1, 1.55, 2.1],
        range: 4.0,
        color: [0.14, 0.78, 1.0],
        intensity: 2.2,
    });
    // Deck cyan power conduit lights.
    rig.push_point(PointLight3D {
        position: [0.0, 0.45, 0.0],
        range: 5.8,
        color: [0.08, 0.82, 1.0],
        intensity: 2.0,
    });
    rig.push_point(PointLight3D {
        position: [-4.2, 0.45, -1.8],
        range: 4.5,
        color: [0.08, 0.82, 1.0],
        intensity: 1.8,
    });
    // Raider-01 crimson optics/weapon glow.
    rig.push_point(PointLight3D {
        position: [0.2, 1.65, -3.2],
        range: 5.0,
        color: [1.0, 0.18, 0.12],
        intensity: 3.0,
    });
    rig.push_point(PointLight3D {
        position: [0.8, 1.25, -3.8],
        range: 3.8,
        color: [1.0, 0.34, 0.08],
        intensity: 2.0,
    });
    // Raider-02 elevated sniper glow.
    rig.push_point(PointLight3D {
        position: [4.4, 2.75, -1.6],
        range: 4.8,
        color: [1.0, 0.18, 0.12],
        intensity: 2.8,
    });
    // Communications radar tower amber beacon.
    rig.push_point(PointLight3D {
        position: [-4.4, 4.1, -3.2],
        range: 6.0,
        color: [1.0, 0.56, 0.16],
        intensity: 2.8,
    });
    assert_eq!(rig.len(), 8);
    rig
}
