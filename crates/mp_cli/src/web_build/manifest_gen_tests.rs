use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "mp_mgen_{tag}_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn auto_generates_for_scriptless_and_scripted_and_honors_existing() {
    let dir = tmp_dir("scriptless");
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("scenes/main.scene.json"), "{}").unwrap();
    fs::write(dir.join("assets/a.txt"), "hello").unwrap();
    let generated = resolve_or_generate(
        &dir,
        "demo",
        "com.example.demo".into(),
        "scenes/main.scene.json",
        2,
        42,
        false,
        None,
        Vec::new(),
        &crate::manifest::WebSection::default(),
    )
    .unwrap();
    assert!(generated.auto_generated);
    assert_eq!(
        generated.assets,
        vec!["assets/a.txt", "scenes/main.scene.json"]
    );

    let sdir = tmp_dir("scripted");
    fs::create_dir_all(sdir.join("scenes")).unwrap();
    fs::create_dir_all(sdir.join("scripts")).unwrap();
    fs::write(sdir.join("scenes/main.scene.json"), "{}").unwrap();
    fs::write(sdir.join("scripts/main.luau"), "--!strict\nreturn {}\n").unwrap();
    let sgen = resolve_or_generate(
        &sdir,
        "demo",
        "com.example.demo".into(),
        "scenes/main.scene.json",
        2,
        99,
        true,
        Some("scripts/main.luau".into()),
        vec![("scripts/main.luau".into(), 19)],
        &crate::manifest::WebSection::default(),
    )
    .unwrap();
    assert!(sgen.auto_generated);
    assert!(sgen.manifest.scripting);
    assert_eq!(sgen.manifest.seed, 99);
    assert!(sgen.assets.contains(&"scripts/main.luau".to_owned()));

    let custom = r#"{"format":1,"project_id":"com.custom.app","scene":"scenes/main.scene.json","seed":7,"scripting":false,"ads":false,"billing":false,"play_games":false,"backend":"webgl2","assets":["assets/a.txt","scenes/main.scene.json"]}"#;
    fs::write(dir.join("mp_web.json"), custom).unwrap();
    let honored = resolve_or_generate(
        &dir,
        "demo",
        "com.example.demo".into(),
        "scenes/main.scene.json",
        2,
        42,
        false,
        None,
        Vec::new(),
        &crate::manifest::WebSection::default(),
    )
    .unwrap();
    assert!(!honored.auto_generated);
    assert_eq!(honored.manifest.project_id, "com.custom.app");
    assert_eq!(honored.manifest.seed, 7);
    assert_eq!(honored.manifest.backend, mp_web::WebBackend::WebGl2);

    let custom_web = crate::manifest::WebSection {
        max_ticks_per_frame: Some(6),
        catch_up: true,
        ..Default::default()
    };
    let _ = fs::remove_file(dir.join("mp_web.json"));
    let with_ticks = resolve_or_generate(
        &dir,
        "demo",
        "com.example.demo".into(),
        "scenes/main.scene.json",
        2,
        42,
        false,
        None,
        Vec::new(),
        &custom_web,
    )
    .unwrap();
    assert_eq!(with_ticks.manifest.max_ticks_per_frame, Some(6));
    assert!(with_ticks.manifest.catch_up);
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&sdir);
}
