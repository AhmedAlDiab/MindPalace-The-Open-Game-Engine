//! Cross-platform tests for `mp build web --portal <none|itch|poki|crazygames>`.

use std::fs;

use super::fake_tools::{FAKE_BINDGEN_OK, FAKE_CARGO_OK, path_with, run_mp, write_tool};
use super::helpers::{TempDir, base_project, stdout_json};

#[test]
fn build_web_portal_none_and_itch_stay_offline_and_deterministic() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    for portal in ["none", "itch"] {
        let out_a = temp.join(&format!("{portal}_a"));
        let out_b = temp.join(&format!("{portal}_b"));
        let ra = run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--out",
                out_a.to_str().unwrap(),
                "--portal",
                portal,
                "--json",
            ],
            &envs,
        );
        let rb = run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--out",
                out_b.to_str().unwrap(),
                "--portal",
                portal,
                "--json",
            ],
            &envs,
        );
        assert_eq!(ra.status.code(), Some(0), "portal={portal}");
        assert_eq!(rb.status.code(), Some(0), "portal={portal}");
        let ja = stdout_json(&ra);
        assert_eq!(ja["portal"], portal);
        assert_eq!(ja["external_sdk_scripts"], serde_json::json!([]));

        let html_a = fs::read_to_string(out_a.join("index.html")).unwrap();
        let html_b = fs::read_to_string(out_b.join("index.html")).unwrap();
        assert_eq!(html_a, html_b, "deterministic html for {portal}");
        assert!(!html_a.contains("http://") && !html_a.contains("https://"));
        if portal == "itch" {
            let p_a = fs::read_to_string(out_a.join("portal.js")).unwrap();
            let p_b = fs::read_to_string(out_b.join("portal.js")).unwrap();
            assert_eq!(p_a, p_b);
            assert!(p_a.contains("window.MPPortal"));
            assert!(!p_a.contains("http://") && !p_a.contains("https://"));
        } else {
            assert!(!out_a.join("portal.js").exists());
        }
    }
}

#[test]
fn build_web_portal_poki_and_crazygames_emit_bridge_and_reject_playable() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    for (portal, expected_url, global_marker) in [
        (
            "poki",
            "https://game-cdn.poki.com/scripts/v2/poki-sdk.js",
            "window.PokiSDK",
        ),
        (
            "crazygames",
            "https://sdk.crazygames.com/crazygames-sdk-v3.js",
            "window.CrazyGames",
        ),
    ] {
        let out_dir = temp.join(&format!("out_{portal}"));
        let res = run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--out",
                out_dir.to_str().unwrap(),
                "--portal",
                portal,
                "--json",
            ],
            &envs,
        );
        assert_eq!(
            res.status.code(),
            Some(0),
            "portal={portal} stdout={} stderr={}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
        let json = stdout_json(&res);
        assert_eq!(json["portal"], portal);
        assert_eq!(
            json["external_sdk_scripts"],
            serde_json::json!([expected_url])
        );
        let html = fs::read_to_string(out_dir.join("index.html")).unwrap();
        assert!(html.contains(expected_url));
        let bridge = fs::read_to_string(out_dir.join("portal.js")).unwrap();
        assert!(bridge.contains("window.MPPortal"));
        assert!(bridge.contains(global_marker));
        assert!(bridge.contains("Promise.resolve()"));

        let bad_out = temp.join(&format!("bad_playable_{portal}"));
        let bad = run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--out",
                bad_out.to_str().unwrap(),
                "--playable",
                "--portal",
                portal,
                "--json",
            ],
            &envs,
        );
        assert_eq!(
            bad.status.code(),
            Some(1),
            "expected exit 1 for --playable --portal {portal}, got {:?}",
            bad.status.code()
        );
    }

    let itch_out = temp.join("playable_itch");
    let itch = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            itch_out.to_str().unwrap(),
            "--playable",
            "--portal",
            "itch",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        itch.status.code(),
        Some(0),
        "playable itch failed: {}",
        String::from_utf8_lossy(&itch.stderr)
    );
    let j_itch = stdout_json(&itch);
    assert_eq!(j_itch["portal"], "itch");
    let itch_html = fs::read_to_string(itch_out.join("index.html")).unwrap();
    assert!(itch_html.contains("window.MPPortal"));
    assert!(!itch_html.contains("http://") && !itch_html.contains("https://"));
}
