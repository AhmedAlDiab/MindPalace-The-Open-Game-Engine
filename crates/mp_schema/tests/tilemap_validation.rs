//! Validation and round-trip tests for the compact ASCII + legend Tilemap schema.

use mp_schema::validate_scene;

fn codes(json: &str) -> Vec<String> {
    validate_scene("test.scene.json", json)
        .unwrap_err()
        .errors
        .into_iter()
        .map(|e| e.code)
        .collect()
}

fn wrap(tilemap_json: &str) -> String {
    format!(
        r#"{{
  "version": 1,
  "name": "tm",
  "canvas": {{ "width": 320, "height": 240 }},
  "root_entities": [{{
    "id": 1,
    "components": {{
      "Transform": {{ "x": 0, "y": 0 }},
      "Tilemap": {tilemap_json}
    }}
  }}]
}}"#
    )
}

#[test]
fn valid_solid_and_atlas_tilemaps_round_trip() {
    let solid = wrap(
        r#"{
  "tile_size": [16, 16],
  "z_layer": 2.0,
  "legend": { "W": { "color": [0.2, 0.4, 0.8, 1.0], "solid": true, "tag": 7 } },
  "rows": ["WWW", "W.W", "W W"]
}"#,
    );
    let scene = validate_scene("ok.scene.json", &solid).expect("valid solid tilemap");
    let tm = scene.root_entities[0].components.tilemap.as_ref().unwrap();
    assert_eq!(tm.rows.len(), 3);
    let encoded = serde_json::to_string(&scene).unwrap();
    assert_eq!(validate_scene("ok.scene.json", &encoded).unwrap(), scene);

    let atlas = wrap(
        r#"{
  "atlas": "tiles.atlas.json",
  "tile_size": [32, 32],
  "legend": {
    "W": { "frame": "wall", "solid": true },
    ".": { "frame": "floor", "solid": false }
  },
  "rows": ["WWW", "W.W"]
}"#,
    );
    assert!(validate_scene("atlas.scene.json", &atlas).is_ok());
}

#[test]
fn rejects_bad_keys_missing_atlas_unmapped_chars_and_bounds() {
    assert!(
        codes(&wrap(r#"{"tile_size":[0,16],"legend":{},"rows":["."]}"#))
            .contains(&"INVALID_TILE_SIZE".to_owned())
    );

    assert!(
        codes(&wrap(
            r#"{"tile_size":[16,16],"z_layer":1,"legend":{"ab":{"solid":true}},"rows":["."]}"#
        ))
        .contains(&"INVALID_TILE_KEY".to_owned())
    );

    assert!(
        codes(&wrap(
            r#"{"tile_size":[16,16],"legend":{"W":{"frame":"wall"}},"rows":["W"]}"#
        ))
        .contains(&"MISSING_TILEMAP_ATLAS".to_owned())
    );

    assert!(
        codes(&wrap(r#"{"tile_size":[16,16],"legend":{},"rows":["X"]}"#))
            .contains(&"UNKNOWN_TILE_CHAR".to_owned())
    );

    assert!(
        codes(&wrap(r#"{"tile_size":[16,16],"legend":{},"rows":[]}"#))
            .contains(&"INVALID_TILEMAP".to_owned())
    );

    let long_row = ".".repeat(513);
    assert!(
        codes(&wrap(&format!(
            r#"{{"tile_size":[16,16],"legend":{{}},"rows":["{long_row}"]}}"#
        )))
        .contains(&"INVALID_TILEMAP".to_owned())
    );

    // 130 rows x 512 cols = 66,560 > 65,536
    let rows: Vec<String> = (0..130)
        .map(|_| format!("\"{}\"", ".".repeat(512)))
        .collect();
    assert!(
        codes(&wrap(&format!(
            r#"{{"tile_size":[16,16],"legend":{{}},"rows":[{}]}}"#,
            rows.join(",")
        )))
        .contains(&"INVALID_TILEMAP".to_owned())
    );
}
