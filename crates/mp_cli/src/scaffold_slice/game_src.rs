//! Template source strings for the playable `--template slice` starter.

pub(crate) fn core_lib_rs(ident: &str) -> String {
    format!(
        r#"//! Playable vertical-slice starter game (`{ident}`).
//! Title -> Playing -> GameOver, touch steering, versioned save, rewarded ad hook.
use std::cell::RefCell;
use mp_runtime::prelude::*;

thread_local! {{
    static SLICE_STATE: RefCell<SliceState> = RefCell::new(SliceState::new());
}}

pub const SAVE_KEY_BEST: &str = "slice_best_score";
pub const SAVE_VERSION: u32 = 1;
pub const AD_PLACEMENT_REVIVE: &str = "slice_revive";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlicePhase {{
    #[default]
    Title,
    Playing,
    GameOver,
}}

#[derive(Clone, Debug, Default)]
pub struct SliceState {{
    pub phase: SlicePhase,
    pub score: u32,
    pub best_score: u32,
    pub revive_used: bool,
    pub invuln_ticks: u32,
    pub player_x: f32,
    pub star_x: f32,
    pub star_y: f32,
    pub hazard_x: f32,
    pub hazard_y: f32,
}}

impl SliceState {{
    pub fn new() -> Self {{
        Self {{
            phase: SlicePhase::Title,
            score: 0,
            best_score: 0,
            revive_used: false,
            invuln_ticks: 0,
            player_x: 540.0,
            star_x: 340.0,
            star_y: 420.0,
            hazard_x: 740.0,
            hazard_y: 260.0,
        }}
    }}

    pub fn load_best(app: &GameApp) -> u32 {{
        app.storage()
            .load_versioned::<u32>(SAVE_KEY_BEST, SAVE_VERSION)
            .unwrap_or(0)
    }}

    pub fn save_best(&self, app: &mut GameApp) -> Result<(), SaveError> {{
        let save = VersionedSave::new(SAVE_VERSION, self.best_score);
        let bytes = save.to_bytes()?;
        app.storage_mut()
            .save_versioned(SAVE_KEY_BEST, SAVE_VERSION, &self.best_score)?;
        let _ = app.request_storage(StorageRequest::Save {{
            key: SAVE_KEY_BEST.to_owned(),
            value: bytes,
        }});
        Ok(())
    }}

    pub fn request_revive(app: &mut GameApp) -> bool {{
        app.request_ad(AdRequest::Show {{
            kind: AdKind::Rewarded,
            placement: AD_PLACEMENT_REVIVE.to_owned(),
        }})
    }}

    pub fn handle_ad_event(&mut self, event: &AdEventReply) -> bool {{
        if self.phase == SlicePhase::GameOver
            && !self.revive_used
            && event.kind == AdKind::Rewarded
            && event.event == AdEventKind::Rewarded
        {{
            self.phase = SlicePhase::Playing;
            self.revive_used = true;
            self.invuln_ticks = 90;
            self.hazard_y = 180.0;
            return true;
        }}
        false
    }}

    pub fn add_score(&mut self, points: u32, app: &mut GameApp) {{
        self.score = self.score.saturating_add(points);
        if self.score > self.best_score {{
            self.best_score = self.score;
            let _ = self.save_best(app);
        }}
    }}
}}

#[derive(Default)]
pub struct {ident};

impl GamePlugin for {ident} {{
    fn register(&self, app: &mut GameApp) {{
        let initial_best = SliceState::load_best(app);
        let _ = app.request_storage(StorageRequest::Read {{
            key: SAVE_KEY_BEST.to_owned(),
        }});
        SLICE_STATE.with(|cell| {{
            let mut state = SliceState::new();
            state.best_score = initial_best;
            *cell.borrow_mut() = state;
        }});
        let _ = app.entity(StableId::new(1));
        app.add_fixed_system(FixedStage::Update, slice_update);
    }}
}}

fn slice_update(app: &mut GameApp) {{
    SLICE_STATE.with(|cell| {{
        let mut state = cell.borrow_mut();
        // Consume host storage replies so persisted best score updates across restarts.
        while app.take_storage_reply().is_some() {{
            let loaded = SliceState::load_best(app);
            if loaded > state.best_score {{
                state.best_score = loaded;
            }}
        }}

        // Consume rewarded ad callbacks without blocking simulation.
        while let Some(event) = app.take_ad_event() {{
            state.handle_ad_event(&event);
        }}

        // Steer player horizontally from active touch/pointer events.
        let mut next_x = None;
        for touch in app.touch_events() {{
            if matches!(touch.phase, TouchPhase::Down | TouchPhase::Move) {{
                next_x = Some(touch.x.clamp(120.0, 960.0));
            }}
        }}
        if let Some(x) = next_x {{
            state.player_x = x;
            if state.phase == SlicePhase::Title {{
                state.phase = SlicePhase::Playing;
            }}
        }}

        if state.phase != SlicePhase::Playing {{
            return;
        }}

        if state.invuln_ticks > 0 {{
            state.invuln_ticks -= 1;
        }}

        // Deterministic vertical fall for collectible star and hazard.
        state.star_y += 6.0;
        state.hazard_y += 8.0;

        let dx_star = (state.player_x - state.star_x).abs();
        let dy_star = (1760.0 - state.star_y).abs();
        if dx_star < 120.0 && dy_star < 120.0 {{
            state.add_score(10, app);
            state.star_y = 220.0;
            state.star_x = 180.0 + (app.rng_mut().next_u64() % 720) as f32;
        }} else if state.star_y > 2100.0 {{
            state.star_y = 220.0;
            state.star_x = 180.0 + (app.rng_mut().next_u64() % 720) as f32;
        }}

        let dx_haz = (state.player_x - state.hazard_x).abs();
        let dy_haz = (1760.0 - state.hazard_y).abs();
        if state.invuln_ticks == 0 && dx_haz < 110.0 && dy_haz < 110.0 {{
            state.phase = SlicePhase::GameOver;
            let _ = SliceState::request_revive(app);
        }} else if state.hazard_y > 2100.0 {{
            state.hazard_y = 180.0;
            state.hazard_x = 180.0 + (app.rng_mut().next_u64() % 720) as f32;
        }}
        sync_scene(app, &state);
    }});
}}

fn sync_scene(app: &mut GameApp, state: &SliceState) {{
    for (id, x, y) in [
        (2u64, state.player_x, 1760.0),
        (3u64, state.star_x, state.star_y),
        (4u64, state.hazard_x, state.hazard_y),
    ] {{
        if let Ok(mut tf) = app.world_mut().get::<&mut mp_schema::Transform>(StableId::new(id)) {{
            tf.x = x;
            tf.y = y;
        }}
    }}
    let _ = app.ui_set_label("score_label", &format!("Score: {{}}", state.score));
    let _ = app.ui_set_label("best_label", &format!("Best: {{}}", state.best_score));
    if state.phase == SlicePhase::GameOver {{
        let _ = app.storage_mut().set("mp_outcome", b"lost");
    }}
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn best_score_persists_and_reward_revives() {{
        let scene: mp_schema::Scene =
            serde_json::from_str(include_str!("../../scenes/main.scene.json")).expect("valid scene");
        let mut app = GameApp::from_scene(scene.clone(), 42).expect("build app");
        let mut state = SliceState::new();
        state.phase = SlicePhase::Playing;
        state.add_score(30, &mut app);
        assert_eq!(SliceState::load_best(&app), 30);

        // Simulate restart with host storage round-trip.
        let mut disk = std::collections::BTreeMap::<String, Vec<u8>>::new();
        for req in app.take_storage_requests() {{
            if let StorageRequest::Save {{ key, value }} = req {{
                disk.insert(key, value);
            }}
        }}
        let mut app2 = GameApp::from_scene(scene, 42).expect("build app2");
        let saved = disk.get(SAVE_KEY_BEST).expect("persisted best score");
        app2.storage_mut().set(SAVE_KEY_BEST, saved).expect("host restore");
        assert_eq!(SliceState::load_best(&app2), 30);

        state.phase = SlicePhase::GameOver;
        assert!(SliceState::request_revive(&mut app));
        let req = app.drain_ad_requests().next().expect("ad request queued");
        assert_eq!(
            req,
            AdRequest::Show {{
                kind: AdKind::Rewarded,
                placement: AD_PLACEMENT_REVIVE.to_owned(),
            }}
        );
        let revived = state.handle_ad_event(&AdEventReply {{
            kind: AdKind::Rewarded,
            event: AdEventKind::Rewarded,
            ..AdEventReply::default()
        }});
        assert!(revived);
        assert_eq!(state.phase, SlicePhase::Playing);
        assert!(state.revive_used);
    }}
}}
"#
    )
}

pub(crate) fn main_scene_json(name: &str) -> String {
    format!(
        r#"{{
  "version": 1,
  "name": "{name}",
  "demo_motion": false,
  "canvas": {{
    "width": 1080,
    "height": 2400,
    "background": [0.04, 0.06, 0.12, 1.0]
  }},
  "ui": {{
    "theme": {{
      "bg": [0.04, 0.06, 0.12, 1.0],
      "surface": [0.12, 0.18, 0.30, 1.0],
      "accent": [0.98, 0.72, 0.22, 1.0],
      "text": [0.96, 0.97, 1.0, 1.0],
      "font_size": 36.0,
      "font_scale": 1.0
    }},
    "root": {{
      "type": "stack",
      "direction": "column",
      "padding": [64, 96, 64, 240],
      "gap": 32,
      "children": [
        {{ "type": "text", "name": "score_label", "text": "Score: 0", "size": 44, "width": 480, "height": 64 }},
        {{ "type": "text", "name": "best_label", "text": "Best: 0", "size": 36, "width": 480, "height": 56 }},
        {{ "type": "button", "name": "play_btn", "label": "Play", "width": 360, "height": 180 }},
        {{ "type": "button", "name": "reward_btn", "label": "Revive (Ad)", "width": 360, "height": 180 }}
      ]
    }}
  }},
  "root_entities": [
    {{
      "id": 1,
      "name": "camera",
      "components": {{
        "Transform": {{ "x": 540.0, "y": 1200.0 }},
        "Camera2D": {{ "x": 540.0, "y": 1200.0, "zoom": 1.0 }}
      }}
    }},
    {{
      "id": 2,
      "name": "player",
      "components": {{
        "Transform": {{ "x": 540.0, "y": 1760.0 }},
        "ShapeSdf": {{
          "shape": "circle",
          "size": [150.0, 150.0],
          "corner_radius": 75.0,
          "fill": [0.30, 0.82, 0.98, 1.0],
          "border": [1.0, 1.0, 1.0, 1.0],
          "border_width": 6.0
        }}
      }}
    }},
    {{
      "id": 3,
      "name": "star",
      "components": {{
        "Transform": {{ "x": 340.0, "y": 960.0 }},
        "ShapeSdf": {{
          "shape": "rounded_rect",
          "size": [110.0, 110.0],
          "corner_radius": 24.0,
          "fill": [0.99, 0.76, 0.24, 1.0]
        }}
      }}
    }},
    {{
      "id": 4,
      "name": "hazard",
      "components": {{
        "Transform": {{ "x": 740.0, "y": 1120.0 }},
        "ShapeSdf": {{
          "shape": "rounded_rect",
          "size": [120.0, 120.0],
          "corner_radius": 18.0,
          "fill": [0.96, 0.30, 0.38, 1.0]
        }}
      }}
    }}
  ]
}}
"#
    )
}
