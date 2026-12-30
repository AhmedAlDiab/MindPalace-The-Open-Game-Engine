use mp_platform::AssetSource;
use mp_runtime::prelude::*;
use mp_schema::assets::{AtlasFilter, AtlasFrame, AtlasMeta};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

struct MemSource {
    atlas_json: Vec<u8>,
}

impl AssetSource for MemSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        if path.to_string_lossy().ends_with("a.atlas.json") {
            return Ok(self.atlas_json.clone());
        }
        Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
    }
}

#[test]
fn sprite_options_routes_additive_blend_and_depth_hint() {
    let scene: mp_schema::Scene = serde_json::from_str(
        r#"{
            "version": 1,
            "name": "sprite_opts",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                {
                    "id": 1,
                    "name": "fx",
                    "components": {
                        "Transform": { "x": 100, "y": 100 },
                        "SpriteRenderer": { "atlas": "a.atlas.json", "frame": "dot" },
                        "SpriteOptions": { "additive": true, "depth_hint": -5 }
                    }
                }
            ]
        }"#,
    )
    .expect("scene parses");

    let mut frames = BTreeMap::new();
    frames.insert("dot".to_owned(), AtlasFrame::new(0, 0, 16, 16));
    let meta = AtlasMeta {
        version: 1,
        image: "a.rgba".to_owned(),
        width: 16,
        height: 16,
        filter: AtlasFilter::Nearest,
        frames,
    };
    let source = Arc::new(MemSource {
        atlas_json: serde_json::to_vec(&meta).unwrap(),
    });
    let app = GameApp::from_scene_with_source(scene, 1, source, "scenes/main.scene.json")
        .expect("app builds");
    let quads = app.quads();
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].blend_mode(), mp_render_2d::BlendMode2D::Additive);
    assert_eq!(quads[0].depth_hint(), -5);
}
