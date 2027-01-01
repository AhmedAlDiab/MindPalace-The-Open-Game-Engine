//! Scene replacement and paused additive overlays share systems, audio and storage.
use crate::transition::{TransitionEvent, TransitionState};
use crate::{AtlasAsset, CameraRig, FontAsset, GameApp, fx::FxState};
use mp_core::StableId;
use mp_ecs::MpWorld;
use mp_render_2d::QuadInstance;
use mp_schema::{Camera2D, Scene};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Maximum scene depth constant.
pub const MAX_SCENE_DEPTH: usize = 8;

struct SceneState {
    scene: Scene,
    scene_path: PathBuf,
    world: MpWorld,
    names: BTreeMap<StableId, Option<String>>,
    scene_owned: BTreeSet<StableId>,
    custom_data: BTreeMap<StableId, mp_schema::CustomData>,
    camera: Camera2D,
    camera_rig: CameraRig,
    motion: Box<crate::motion_app::MotionState>,
    ui_badges: Vec<crate::ui::Badge>,
    ui_widget_names: Vec<Option<String>>,
    fx: FxState,
    atlases: BTreeMap<String, AtlasAsset>,
    fonts: BTreeMap<String, FontAsset>,
    font_scene_dir: String,
}

impl SceneState {
    fn exchange(&mut self, app: &mut GameApp) {
        macro_rules! exchange { ($($field:ident),*) => { $(std::mem::swap(&mut self.$field, &mut app.$field);)* }; }
        exchange!(
            scene,
            scene_path,
            world,
            names,
            scene_owned,
            custom_data,
            camera,
            camera_rig,
            motion,
            ui_badges,
            ui_widget_names,
            fx,
            atlases,
            fonts,
            font_scene_dir
        );
    }
    fn from_app(app: GameApp) -> Self {
        Self {
            scene: app.scene,
            scene_path: app.scene_path,
            world: app.world,
            names: app.names,
            scene_owned: app.scene_owned,
            custom_data: app.custom_data,
            camera: app.camera,
            camera_rig: app.camera_rig,
            motion: app.motion,
            ui_badges: app.ui_badges,
            ui_widget_names: app.ui_widget_names,
            fx: app.fx,
            atlases: app.atlases,
            fonts: app.fonts,
            font_scene_dir: app.font_scene_dir,
        }
    }
}

enum StackRequest {
    Push(PathBuf),
    Pop,
}

pub(crate) struct SceneManager {
    pending_swap: Option<PathBuf>,
    pending_stack: Option<StackRequest>,
    stack: Vec<(SceneState, Vec<QuadInstance>)>,
    error: Option<String>,
    scene_revision: u64,
    asset_revision: u64,
}

impl SceneManager {
    pub(crate) fn reloaded(&mut self) {
        self.pending_swap = None;
        self.scene_revision = self.scene_revision.wrapping_add(1);
        self.assets_changed();
    }
    pub(crate) fn assets_changed(&mut self) {
        self.asset_revision = self.asset_revision.wrapping_add(1);
    }
    pub(crate) fn new() -> Self {
        Self {
            pending_swap: None,
            pending_stack: None,
            stack: Vec::new(),
            error: None,
            scene_revision: 0,
            asset_revision: 0,
        }
    }
    pub(crate) fn emit_backgrounds(&self, out: &mut Vec<QuadInstance>) {
        for (_, quads) in &self.stack {
            out.extend_from_slice(quads);
        }
    }
    pub(super) fn stacked_slots(&self) -> impl Iterator<Item = u32> + '_ {
        self.stack
            .iter()
            .flat_map(|(state, _)| crate::runtime_assets::asset_slots(&state.atlases, &state.fonts))
    }
}

impl GameApp {
    /// Start an outgoing transition; the new scene loads only on `Swapped`.
    pub fn request_scene_swap(&mut self, path: impl Into<PathBuf>) {
        self.scene_manager.pending_stack = None;
        self.scene_manager.pending_swap = Some(path.into());
        self.fx.begin_transition();
    }
    /// Pause the current scene beneath an additive overlay on the next tick.
    pub fn push_scene(&mut self, path: impl Into<PathBuf>) -> bool {
        if self.scene_manager.pending_swap.is_some()
            || self.scene_manager.pending_stack.is_some()
            || self.scene_depth() >= MAX_SCENE_DEPTH
        {
            return false;
        }
        self.scene_manager.pending_stack = Some(StackRequest::Push(path.into()));
        true
    }
    /// Pop scene.
    pub fn pop_scene(&mut self) -> bool {
        if self.scene_manager.pending_swap.is_some()
            || self.scene_manager.pending_stack.is_some()
            || self.scene_manager.stack.is_empty()
        {
            return false;
        }
        self.scene_manager.pending_stack = Some(StackRequest::Pop);
        true
    }
    /// Scene depth.
    pub fn scene_depth(&self) -> usize {
        self.scene_manager.stack.len() + 1
    }
    /// Scene revision.
    pub fn scene_revision(&self) -> u64 {
        self.scene_manager.scene_revision
    }
    /// Texture metadata changes independently of authored scene/UI changes.
    pub fn asset_revision(&self) -> u64 {
        self.scene_manager.asset_revision
    }
    /// Take scene error.
    pub fn take_scene_error(&mut self) -> Option<String> {
        self.scene_manager.error.take()
    }

    fn load_next_scene(&mut self, path: &Path, push: bool) -> Result<SceneState, String> {
        let source = self
            .asset_source
            .clone()
            .ok_or("scene loading requires an asset source")?;
        let relative = mp_platform::assets::resolve_within(
            &self.asset_root,
            &self.asset_root,
            &path.to_string_lossy(),
        )
        .map_err(|error| error.to_string())?;
        let text = source
            .read_string(&relative)
            .map_err(|error| error.to_string())?;
        let scene = mp_schema::validate_scene(&relative.display().to_string(), &text)
            .map_err(|report| format!("scene validation failed: {:?}", report.errors))?;
        let scene_path = if source.root().is_some() {
            self.asset_root.join(relative)
        } else {
            relative
        };
        let mut next = GameApp::from_scene_with_source(scene, self.seed, source, scene_path)
            .map_err(|error| error.to_string())?;
        let mut next_slots = self.texture_slots.clone();
        for asset in next.atlases.values_mut() {
            asset.texture_slot_id = next_slots.allocate().map_err(|error| error.to_string())?;
        }
        for asset in next.fonts.values_mut() {
            asset.texture_slot_id = next_slots.allocate().map_err(|error| error.to_string())?;
        }
        if push {
            // Frozen backgrounds retain their texture identities.
            for asset in self.atlases.values() {
                next.atlases.insert(
                    format!("@background/{}", asset.texture_slot_id),
                    asset.clone(),
                );
            }
            for asset in self.fonts.values() {
                next.fonts.insert(
                    format!("@background/{}", asset.texture_slot_id),
                    asset.clone(),
                );
            }
        }
        // Distinguish reused slots in different scenes, including popped overlays.
        let epoch = self
            .scene_revision()
            .checked_add(1)
            .ok_or("scene revision exhausted")?;
        next.motion.animations.scene = epoch;
        next.motion.timelines.scene = epoch;
        self.texture_slots = next_slots;
        Ok(SceneState::from_app(next))
    }

    pub(crate) fn apply_scene_requests(&mut self, event: TransitionEvent) {
        // Only this step's event can authorize a swap. A reset can strand the
        // request in Idle, but an ordinary pause leaves the Out phase intact.
        if event == TransitionEvent::Swapped {
            if let Some(path) = self.scene_manager.pending_swap.take() {
                match self.load_next_scene(&path, false) {
                    Ok(mut next) => {
                        self.scene_manager.stack.clear();
                        let transition = self.fx.transition();
                        next.exchange(self);
                        self.fx.set_transition(transition);
                        self.sync_live_texture_slots();
                        self.scene_changed();
                    }
                    Err(error) => self.scene_manager.error = Some(error),
                }
                return;
            }
        } else if self.scene_manager.pending_swap.is_some()
            && self.fx.transition().state() == TransitionState::Idle
        {
            self.scene_manager.pending_swap = None;
        }
        let request = self.scene_manager.pending_stack.take();
        let result = match request {
            Some(StackRequest::Push(path)) => self.load_next_scene(&path, true).map(|mut next| {
                let mut quads = Vec::new();
                self.render_quads_into(&mut quads);
                next.exchange(self);
                self.scene_manager.stack.push((next, quads));
                self.scene_changed();
            }),
            Some(StackRequest::Pop) => {
                if let Some((mut previous, _)) = self.scene_manager.stack.pop() {
                    previous.exchange(self);
                    self.sync_live_texture_slots();
                    self.scene_changed();
                }
                Ok(())
            }
            None => Ok(()),
        };
        if let Err(error) = result {
            self.scene_manager.error = Some(error);
        }
    }

    fn scene_changed(&mut self) {
        self.scene_manager.scene_revision = self.scene_manager.scene_revision.wrapping_add(1);
        self.clear_scene_input();
    }
    pub(super) fn clear_scene_input(&mut self) {
        self.pending_touches.clear();
        self.tick_touches.clear();
        self.buffered_touches.clear();
        self.gestures.clear();
        self.strokes.clear();
        self.keyboard.clear();
        self.gamepad.clear();
        self.pointer_look.clear_scene_input();
        self.pointer_ownership.release_all_pointers();
        self.playtest_hint = crate::PlaytestHint::Playing;
        self.playtest_progress = None;
        self.playtest_metric = None;
        self.overlay.clear();
        self.ui_events.clear();
        self.ui_events_unscaled_seen = 0;
        self.ui_mutations.clear();
        self.reset_dropped_labels();
        self.reset_ui_visibility();
        self.host_requests.back = false;
    }
}

#[cfg(test)]
#[test]
fn idle_reset_cancels_orphan_but_fresh_midpoint_wins() {
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":200,"height":400},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.request_scene_swap("orphan.json");
    app.transition_event = TransitionEvent::Swapped;
    app.fx.set_transition(Default::default());
    app.step();
    assert!(app.take_scene_error().is_none());
    assert_eq!(app.take_transition_event(), TransitionEvent::Swapped);
    assert!(app.push_scene("overlay.json"));

    app.request_scene_swap("fresh.json");
    app.fx.set_transition(Default::default());
    app.apply_scene_requests(TransitionEvent::Swapped);
    // No source: one attempted load is observable, never a second one.
    assert!(app.take_scene_error().is_some());
    app.apply_scene_requests(TransitionEvent::Swapped);
    assert!(app.take_scene_error().is_none());
    assert_eq!(app.take_transition_event(), TransitionEvent::None);

    app.on_key_down("Space");
    app.on_mouse_delta(3.5, -2.0);
    app.set_pointer_lock_requested(true);
    app.show_banner("ALERT", 5);
    app.clear_scene_input();
    assert!(!app.is_key_down("Space"));
    assert_eq!(app.mouse_delta(), [0.0, 0.0]);
    assert!(!app.pointer_lock_requested());
    assert_eq!(app.overlay_text(), None);
}
