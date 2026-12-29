//! Custom GLES3/WebGPU-safe WGSL Material2d shaders for Lantern Harbor.

pub const SKY_WGSL: &str = r#"
fn h21(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> {
    let uv = in.uv;
    let zenith = vec3<f32>(0.0025, 0.006, 0.022);
    let mid = vec3<f32>(0.011, 0.024, 0.068);
    let dusk = vec3<f32>(0.062, 0.036, 0.088);
    let horizon = vec3<f32>(0.24, 0.088, 0.056);
    var col = mix(zenith, mid, smoothstep(0.0, 0.44, uv.y));
    col = mix(col, dusk, smoothstep(0.32, 0.74, uv.y));
    col = mix(col, horizon, smoothstep(0.62, 0.99, uv.y));

    // Warm sunset band radiating from behind the distant headland.
    let sun_d = length(vec2<f32>((uv.x - 0.68) * 1.6, (uv.y - 0.98) * 1.2));
    col = col + vec3<f32>(0.36, 0.14, 0.04) * exp(-sun_d * 2.8) * 0.55;

    // Luminous moon & soft atmospheric scatter.
    let mpos = u.p0.xy;
    let aspect = u.p0.z;
    let md = vec2<f32>((uv.x - mpos.x) * aspect, uv.y - mpos.y);
    let mdist = length(md);
    let halo = exp(-mdist * 4.0) * 0.16 + exp(-mdist * 12.0) * 0.36;
    let disc = smoothstep(0.054, 0.048, mdist);
    let bite = smoothstep(0.046, 0.052, length(md - vec2<f32>(0.022, -0.012)));
    col = col + vec3<f32>(0.32, 0.48, 0.78) * halo;
    col = mix(col, vec3<f32>(0.92, 0.95, 1.0), disc * (0.20 + 0.80 * bite));

    // Delicate twilight clouds rim-lit from below.
    let cw = sin(uv.x * 13.0 + uv.y * 4.0) * cos(uv.x * 6.0 - uv.y * 8.0);
    let cloud = smoothstep(0.18, 0.82, cw + 0.25 * sin(uv.x * 23.0));
    let rim = smoothstep(0.45, 0.92, uv.y) * (1.0 - smoothstep(0.92, 1.0, uv.y));
    col = col + mix(vec3<f32>(0.02, 0.03, 0.07), vec3<f32>(0.22, 0.09, 0.07), rim) * cloud * 0.55;

    // Pinpoint twinkling stars above the dusk haze.
    let g = uv * vec2<f32>(260.0, 120.0);
    let cell = floor(g);
    let f = fract(g) - vec2<f32>(0.5);
    let rnd = h21(cell);
    let star = step(0.992, rnd) * smoothstep(0.35, 0.06, length(f)) * (1.0 - smoothstep(0.38, 0.78, uv.y));
    col = col + vec3<f32>(0.68, 0.82, 1.0) * star * (0.45 + 0.55 * fract(rnd * 9.3));

    // Misty layered twilight harbor headlands behind the town for depth.
    let ridge_far = 0.72 + 0.065 * sin(uv.x * 4.4 + 0.3) + 0.03 * cos(uv.x * 11.2);
    let ridge_a = 0.78 + 0.08 * sin(uv.x * 5.2 + 0.7) + 0.04 * sin(uv.x * 12.8);
    let ridge_b = 0.87 + 0.055 * sin(uv.x * 6.8 + 2.4) + 0.025 * cos(uv.x * 18.0);
    col = mix(col, vec3<f32>(0.028, 0.032, 0.068), smoothstep(ridge_far - 0.012, ridge_far + 0.012, uv.y));
    col = mix(col, vec3<f32>(0.014, 0.018, 0.042), smoothstep(ridge_a - 0.008, ridge_a + 0.008, uv.y));
    col = mix(col, vec3<f32>(0.006, 0.010, 0.024), smoothstep(ridge_b - 0.006, ridge_b + 0.006, uv.y));
    return vec4<f32>(col, 1.0);
}
"#;

pub const WATER_WGSL: &str = r#"
fn wave_h(p: vec2<f32>, t: f32) -> f32 {
    let a = sin(p.x * 26.0 + p.y * 18.0 + t * 1.4);
    let b = sin(p.x * 48.0 - p.y * 36.0 - t * 1.9) * 0.5;
    let c = sin(p.y * 92.0 + sin(p.x * 18.0) * 2.0 + t * 2.2) * 0.35;
    return (a + b + c) / 1.85;
}
fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> {
    let uv = in.uv;
    let t = u.p0.x;
    // Deep harbor indigo (#081826) -> teal slate (#12324A) in linear RGB.
    let shallow = vec3<f32>(0.014, 0.044, 0.088);
    let deep = vec3<f32>(0.003, 0.012, 0.028);
    var col = mix(shallow, deep, smoothstep(0.0, 0.92, uv.y));

    let ripple = wave_h(vec2<f32>(uv.x, uv.y * 1.8), t);
    let fine = sin(uv.y * 155.0 + ripple * 4.5 + uv.x * 22.0);
    let band = smoothstep(-0.2, 0.85, fine);
    let dx = ripple * (0.008 + 0.022 * uv.y);

    // Subtle moonlight path shimmering down the right-center water.
    let moon_x = u.p0.y + dx * 1.4;
    let m_w = 0.032 + 0.068 * uv.y;
    let moon_col = exp(-pow((uv.x - moon_x) / m_w, 2.0));
    col = col + vec3<f32>(0.18, 0.32, 0.52) * moon_col * (0.28 + 0.72 * band) * (0.45 + 0.55 * (1.0 - uv.y));

    // Six shimmering amber, coral & lighthouse beacon reflection columns from u.p1/p2.
    var lxs = array<f32, 6>(u.p1.x, u.p1.y, u.p1.z, u.p1.w, u.p2.x, u.p2.y);
    var lcols = array<vec3<f32>, 6>(
        vec3<f32>(1.0, 0.48, 0.12),
        vec3<f32>(1.0, 0.56, 0.14),
        vec3<f32>(1.0, 0.28, 0.14),
        vec3<f32>(1.0, 0.42, 0.10),
        vec3<f32>(1.0, 0.26, 0.14),
        vec3<f32>(1.0, 0.72, 0.24),
    );
    for (var i = 0; i < 6; i = i + 1) {
        let sway = dx * (1.2 + f32(i) * 0.12) + sin(uv.y * 58.0 + f32(i) * 2.1) * (0.004 + 0.009 * uv.y);
        let spread = 0.018 + 0.044 * uv.y;
        let streak = exp(-pow((uv.x - lxs[i] + sway) / spread, 2.0));
        let fade = (1.0 - smoothstep(0.0, 0.92, uv.y));
        let shimmer = 0.30 + 0.70 * smoothstep(-0.35, 0.88, sin(uv.y * 128.0 + ripple * 5.2 + f32(i) * 1.7));
        col = col + lcols[i] * streak * fade * shimmer * 0.78;
    }

    // Cool caustics + crisp shoreline foam edge against the stone quay.
    let caust = smoothstep(0.58, 0.96, sin(uv.x * 62.0 + ripple * 3.0) * cos(uv.y * 44.0 - ripple * 2.2));
    col = col + vec3<f32>(0.04, 0.13, 0.18) * caust * (1.0 - uv.y) * 0.65;
    let foam_w = 0.022 + 0.012 * sin(uv.x * 46.0 + t);
    let foam = smoothstep(foam_w, 0.0, uv.y) * (0.55 + 0.45 * sin(uv.x * 115.0 + ripple * 4.0));
    col = col + vec3<f32>(0.22, 0.36, 0.48) * foam * 0.60;

    return vec4<f32>(col, 1.0);
}
"#;

pub const GLOW_WGSL: &str = r#"
fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> {
    let p = (in.uv - vec2<f32>(0.5, 0.5)) * 2.0;
    let r = length(p);
    let fall = exp(-r * r * u.p0.x) * smoothstep(1.0, 0.08, r);
    let core = exp(-r * r * 14.0) * u.p0.y;
    let col = in.color.rgb * (fall + core);
    return vec4<f32>(col, clamp(fall * in.color.a, 0.0, 1.0));
}
"#;
