//! Integration tests for `mp validate` handling `Material2d` shaders.

use std::fs;
use std::process::Command;

fn mp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-mat-val-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_scene(dir: &std::path::Path, shader_ref: &str) -> std::path::PathBuf {
    let scene = format!(
        r#"{{
            "version": 1,
            "name": "mat_test",
            "canvas": {{ "width": 320, "height": 240 }},
            "root_entities": [{{
                "id": 1,
                "components": {{
                    "Transform": {{ "x": 160.0, "y": 120.0 }},
                    "Material2d": {{ "shader": "{shader_ref}" }}
                }}
            }}]
        }}"#
    );
    let path = dir.join("scene.json");
    fs::write(&path, scene).unwrap();
    path
}

#[test]
fn valid_material_shader_passes_mp_validate() {
    let dir = make_temp_dir("ok");
    fs::write(
        dir.join("tint.wgsl"),
        "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return in.color * u.p0; }\n",
    )
    .unwrap();
    let scene = write_scene(&dir, "tint.wgsl");
    let out = Command::new(mp_bin())
        .args(["validate", scene.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn bad_entry_point_and_traversal_fail_closed() {
    let dir = make_temp_dir("bad");
    fs::write(
        dir.join("broken.wgsl"),
        "fn nope() -> f32 { return 1.0; }\n",
    )
    .unwrap();
    let bad_scene = write_scene(&dir, "broken.wgsl");
    let out = Command::new(mp_bin())
        .args(["validate", bad_scene.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("INVALID_SHADER"), "{text}");

    let esc_scene = write_scene(&dir, "../../escape.wgsl");
    let out2 = Command::new(mp_bin())
        .args(["validate", esc_scene.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(!out2.status.success());
    let text2 = String::from_utf8_lossy(&out2.stdout);
    assert!(text2.contains("ASSET_OUTSIDE_PROJECT"), "{text2}");

    fs::write(
        dir.join("syntax.wgsl"),
        "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return undeclared_var; }\n",
    )
    .unwrap();
    let syntax_scene = write_scene(&dir, "syntax.wgsl");
    let out3 = Command::new(mp_bin())
        .args(["validate", syntax_scene.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(!out3.status.success(), "expected WGSL compile failure");
    let text3 = String::from_utf8_lossy(&out3.stdout);
    assert!(text3.contains("INVALID_SHADER"), "{text3}");
}
