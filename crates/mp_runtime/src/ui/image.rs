//! Snapshot construction and shared `Image` resolution for live hosts and
//! headless rendering, using the app's baked atlases.

use mp_render_2d::{QuadBatch, QuadInstance};
use mp_ui::{UINode, UIRect};

use super::tree::UiTree;
use super::widgets::WidgetKind;
use crate::GameApp;

/// Read-only snapshot of the authored UI and live badges, including pending
/// writes. Interactive hosts should use [`GameApp::present_ui`] instead.
pub fn ui_tree_for(app: &GameApp) -> Option<UiTree> {
    let mut tree = None;
    app.sync_ui(&mut tree);
    tree.as_mut()?.apply_pending(app);
    tree
}

/// Emit one resolved image as a sprite quad. Unresolved images draw nothing,
/// so a typo degrades to an empty box.
pub(super) fn emit_image(
    rect: UIRect,
    image: &super::widgets::ImageState,
    z_layer: f32,
    out: &mut QuadBatch,
) {
    if image.resolved && image.uv[2] > image.uv[0] && rect.width > 0.0 && rect.height > 0.0 {
        out.push(QuadInstance::sprite(
            rect.center(),
            [rect.width, rect.height],
            0.0,
            image.uv,
            crate::linear_rgba(image.tint),
            image.slot,
            z_layer,
        ));
    }
}

/// Resolve every `Image` slot against the app's atlases, then auto-size any
/// image whose authored width or height was left at `0`.
pub(super) fn resolve_images(tree: &mut UiTree, app: &GameApp) {
    for id in 0..tree.widgets().len() as u16 {
        let Some(slot) = tree.widgets_mut().slot_mut(id) else {
            continue;
        };
        let is_button_icon = slot.kind == WidgetKind::Button && !slot.image.sprite.is_empty();
        if slot.kind != WidgetKind::Image && !is_button_icon {
            continue;
        }
        // Replace only metadata. A removed frame must not draw its old slot,
        // and neither an authored nor a live tint belongs to the atlas.
        let image = &mut slot.image;
        let frame = find_frame(app, image.atlas.as_str(), image.sprite.as_str());
        image.resolved = frame.is_some();
        (image.uv, image.slot, image.size) = frame.unwrap_or_default();
    }

    // Taking the root via root_mut also invalidates the cached layout.
    let mut root = std::mem::take(tree.root_mut());
    apply_auto_size(&mut root, &mut 0, &mut 0, tree);
    *tree.root_mut() = root;
}

/// Find `sprite` in `atlas_name`, or in every loaded atlas in `BTreeMap` order
/// when `atlas_name` is empty.
fn find_frame(app: &GameApp, atlas_name: &str, sprite: &str) -> Option<([f32; 4], u32, [f32; 2])> {
    if sprite.is_empty() {
        return None;
    }
    for asset in app.atlas_assets() {
        if !atlas_name.is_empty() && asset.reference != atlas_name {
            continue;
        }
        // A miss in one atlas must keep scanning: omitting `atlas` means "any
        // atlas", not "the first atlas only".
        let Some(frame) = asset.meta.frames.get(sprite) else {
            continue;
        };
        if frame.w == 0 || frame.h == 0 {
            continue;
        }
        let Some(uv) = mp_render_2d::frame_uv(&asset.meta, sprite) else {
            continue;
        };
        return Some((uv, asset.texture_slot_id, [frame.w as f32, frame.h as f32]));
    }
    None
}

/// Remember auto-sized axes before replacing the build step's zero sentinels.
/// An explicit dimension can equal the old frame size and must stay fixed.
///
/// `cursor` walks the widget slots, which are pushed in the same pre-order and
/// therefore ascending by node. That makes the whole pass O(nodes + widgets)
/// instead of one linear scan per node, and it allocates nothing.
fn apply_auto_size(node: &mut UINode, index: &mut usize, cursor: &mut usize, tree: &mut UiTree) {
    let node_index = *index as u16;
    *index += 1;
    let widgets = tree.widgets();
    while widgets
        .slot(*cursor as u16)
        .is_some_and(|slot| slot.node < node_index)
    {
        *cursor += 1;
    }
    if let Some(size) = widgets
        .slot(*cursor as u16)
        .filter(|slot| slot.node == node_index && slot.kind == WidgetKind::Image)
        .map(|slot| slot.image.size)
    {
        let auto = &mut tree.image_auto_size[*cursor];
        if tree.asset_revision.is_none() {
            *auto = [
                node.style.width.is_some_and(|w| w <= 0.0),
                node.style.height.is_some_and(|h| h <= 0.0),
            ];
        }
        if auto[0] {
            node.style.width = Some(size[0]);
        }
        if auto[1] {
            node.style.height = Some(size[1]);
        }
    }
    for child in &mut node.children {
        apply_auto_size(child, index, cursor, tree);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GameApp;
    use mp_platform::{AssetSource, SafeAreaInsets};
    use mp_schema::{Canvas, Components, EntityDef, Scene, SpriteRenderer, UiDoc};
    use std::path::Path;
    use std::sync::Arc;

    struct MemoryAssets;

    impl AssetSource for MemoryAssets {
        fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            let text = path.to_string_lossy();
            if text.ends_with("ui.atlas.json") {
                Ok(br#"{"version":1,"image":"ui.rgba","width":64,"height":64,
                       "frames":{"icon":{"x":0,"y":0,"w":48,"h":32}}}"#
                    .to_vec())
            } else if text.ends_with("zz.atlas.json") {
                // Loads after `ui.atlas.json`, so it takes the second slot.
                Ok(br#"{"version":1,"image":"zz.rgba","width":64,"height":64,
                       "frames":{"badge":{"x":32,"y":32,"w":16,"h":16}}}"#
                    .to_vec())
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    text.into_owned(),
                ))
            }
        }
    }

    fn app_with_ui(ui: &str) -> GameApp {
        app_with_sprites(ui, &[("ui.atlas.json", "icon")])
    }

    /// Build an app whose scene loads one atlas per `(atlas, frame)` pair, in
    /// the order given; atlases load in `BTreeSet` order, so slot ids follow
    /// the alphabetically sorted references.
    fn app_with_sprites(ui: &str, sprites: &[(&str, &str)]) -> GameApp {
        let root_entities = sprites
            .iter()
            .enumerate()
            .map(|(index, (atlas, frame))| EntityDef {
                id: Some(index as u64 + 1),
                name: None,
                components: Components {
                    sprite_renderer: Some(SpriteRenderer {
                        atlas: (*atlas).into(),
                        frame: (*frame).into(),
                        color: [1.0; 4],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            })
            .collect();
        let scene = Scene {
            version: 1,
            name: "img".into(),
            demo_motion: false,
            canvas: Canvas {
                width: 200,
                height: 200,
                background: [0.0; 4],
            },
            root_entities,
            ui: Some(serde_json::from_str::<UiDoc>(ui).expect("ui parses")),
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        };
        GameApp::from_scene_with_source(scene, 1, Arc::new(MemoryAssets), "scenes/img.scene.json")
            .expect("app builds")
    }

    #[test]
    fn image_resolves_uv_slot_and_auto_sizes_from_the_frame() {
        let app = app_with_ui(
            r#"{"root":{"type":"stack","width":200,"height":200,"children":[
                {"type":"image","sprite":"icon","atlas":"ui.atlas.json"}]}}"#,
        );
        let mut tree = ui_tree_for(&app).expect("tree");
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);

        let slot = tree.widgets().slot(0).expect("image widget");
        assert_eq!(slot.kind, WidgetKind::Image);
        assert!(slot.image.resolved);
        assert_eq!(slot.image.slot, 1, "first non-white texture slot");
        assert_eq!(slot.image.size, [48.0, 32.0]);
        assert!(slot.image.uv[2] > slot.image.uv[0]);
        assert!(slot.image.uv[3] > slot.image.uv[1]);
        // Width/height were omitted, so the node takes the frame size.
        let rect = tree.rect(1).expect("image node rect");
        assert!((rect.width - 48.0).abs() < 0.01);
        assert!((rect.height - 32.0).abs() < 0.01);
    }

    #[test]
    fn an_unknown_sprite_stays_unresolved_and_keeps_its_authored_size() {
        let app = app_with_ui(
            r#"{"root":{"type":"stack","width":200,"height":200,"children":[
                {"type":"image","sprite":"missing","atlas":"ui.atlas.json",
                 "width":24,"height":24}]}}"#,
        );
        let mut tree = ui_tree_for(&app).expect("tree");
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let slot = tree.widgets().slot(0).expect("image widget");
        assert!(!slot.image.resolved);
        let rect = tree.rect(1).expect("image node rect");
        assert!((rect.width - 24.0).abs() < 0.01);
    }

    #[test]
    fn an_image_without_an_atlas_scans_every_atlas_in_order() {
        // `badge` lives only in the alphabetically later atlas, so an omitted
        // `atlas` must keep scanning past the first miss.
        let app = app_with_sprites(
            r#"{"root":{"type":"stack","width":200,"height":200,"children":[
                {"type":"image","sprite":"badge"},
                {"type":"image","sprite":"nowhere"}]}}"#,
            &[("ui.atlas.json", "icon"), ("zz.atlas.json", "badge")],
        );
        let mut tree = ui_tree_for(&app).expect("tree");
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);

        let badge = tree.widgets().slot(0).expect("badge widget");
        assert!(badge.image.resolved, "the second atlas must be searched");
        assert_eq!(badge.image.slot, 2, "zz.atlas.json loads second");
        assert_eq!(badge.image.size, [16.0, 16.0]);

        let missing = tree.widgets().slot(1).expect("missing widget");
        assert!(!missing.image.resolved, "absent from every atlas");
    }

    #[test]
    fn a_resolved_image_emits_one_sprite_quad() {
        use crate::ui::{UiPass, UiTheme, emit_ui_pass};
        use mp_render_2d::{QUAD_MODE_SPRITE, QuadBatch};

        let app = app_with_ui(
            r#"{"root":{"type":"stack","width":200,"height":200,"children":[
                {"type":"image","sprite":"icon","atlas":"ui.atlas.json","tint":[1,0,0,1]}]}}"#,
        );
        let mut tree = ui_tree_for(&app).expect("tree");
        tree.update([200.0, 200.0], SafeAreaInsets::ZERO);
        let mut batch = QuadBatch::with_capacity(8);
        emit_ui_pass(
            &tree,
            &UiTheme::default(),
            None,
            [200.0, 200.0],
            SafeAreaInsets::ZERO,
            UiPass::Base,
            &mut batch,
        );
        assert_eq!(batch.len(), 1, "only the image should draw");
        let quad = &batch.instances()[0];
        assert_eq!(quad.mode(), QUAD_MODE_SPRITE);
        assert_eq!(quad.atlas_id(), 1);
        assert_eq!(quad.color_rgba, [1.0, 0.0, 0.0, 1.0]);
    }
}
